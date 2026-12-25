mod common;

use ermya_graph::{Properties, Property};
use ermya_graph_protocol::PackStreamValue;
use ermya_graph_protocol::bolt_frame::{BoltChunkedReader, BoltChunkedWriter};
use ermya_graph_protocol::bolt_message::{BoltDict, BoltRequest, BoltResponse};
use ermya_graph_protocol::packstream::markers::TAG_RELATIONSHIP;
use ermya_graph_server::auth::NoAuthProvider;
use std::sync::Arc;
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

struct Client {
    writer: BoltChunkedWriter<WriteHalf<DuplexStream>>,
    reader: BoltChunkedReader<ReadHalf<DuplexStream>>,
}

impl Client {
    async fn expect_success(&mut self, request: BoltRequest) {
        let response = self.send(request).await;
        assert!(
            matches!(response, BoltResponse::Success { .. }),
            "{response:?}"
        );
    }

    async fn send(&mut self, request: BoltRequest) -> BoltResponse {
        common::bolt_send(&mut self.writer, &request).await;
        common::bolt_recv(&mut self.reader).await
    }

    async fn run(&mut self, query: &str) -> (Vec<Vec<PackStreamValue>>, BoltDict) {
        let response = self
            .send(BoltRequest::Run {
                query: query.into(),
                params: vec![],
                extra: vec![(
                    "db".into(),
                    PackStreamValue::String(common::DEFAULT_TEST_DB.into()),
                )],
            })
            .await;
        assert!(
            matches!(response, BoltResponse::Success { .. }),
            "{response:?}"
        );
        let mut response = self.send(BoltRequest::Pull { extra: vec![] }).await;
        let mut rows = Vec::new();
        while let BoltResponse::Record { fields } = response {
            rows.push(fields);
            response = common::bolt_recv(&mut self.reader).await;
        }
        let BoltResponse::Success { metadata } = response else {
            panic!("expected query completion: {response:?}");
        };
        (rows, metadata)
    }
}

fn property(value: &str) -> Properties {
    let mut p = Properties::new();
    p.insert("key".into(), Property::String(value.into()));
    p
}

async fn rejected_commit(unique: bool, check_code: bool) {
    let (registry, _dir) = common::single_db_registry().await;
    let db = registry
        .acquire(common::DEFAULT_TEST_DB, "test")
        .await
        .unwrap();
    let graph = db.graph();
    let id = {
        let mut g = graph.write().unwrap();
        g.schema_catalog_mut().add_unique_constraint("Item", "key");
        g.add_node("Version", property("original")).unwrap()
    };
    let (writer, reader, _shutdown) =
        common::spawn_single_db_handler(Arc::new(NoAuthProvider), registry).await;
    let mut client = Client { writer, reader };
    assert!(matches!(
        client.send(BoltRequest::Hello { extra: vec![] }).await,
        BoltResponse::Success { .. }
    ));
    client.run("RETURN 1 AS selected").await;
    assert!(matches!(
        client.send(BoltRequest::Begin { extra: vec![] }).await,
        BoltResponse::Success { .. }
    ));
    client
        .run(if unique {
            "CREATE (n:Item {key:'same'})"
        } else {
            "MATCH (n:Version) SET n.key = 'loser'"
        })
        .await;
    client.run("CREATE (n:LoserOnly)").await;
    {
        let mut g = graph.write().unwrap();
        if unique {
            g.add_node("Item", property("same")).unwrap();
        } else {
            let mut node = g.node(id).unwrap();
            *node.properties_mut() = property("winner");
            g.update_node(id, &node).unwrap();
        }
    }
    let response = client.send(BoltRequest::Commit).await;
    let BoltResponse::Failure { metadata } = response else {
        panic!("expected failure: {response:?}")
    };
    if check_code {
        let expected = if unique {
            "Neo.ClientError.Schema.ConstraintValidationFailed"
        } else {
            "Neo.TransientError.Transaction.Outdated"
        };
        assert!(
            metadata.contains(&("code".into(), PackStreamValue::String(expected.into()))),
            "{metadata:?}"
        );
        assert!(!format!("{metadata:?}").contains("__TG_"));
    }
    assert!(matches!(
        client.send(BoltRequest::Reset).await,
        BoltResponse::Success { .. }
    ));
    {
        let mut g = graph.write().unwrap();
        g.vacuum_once().unwrap();
        assert_eq!(
            g.pending_version_chains(),
            0,
            "failed transaction leaked deltas or held the vacuum watermark"
        );
        assert!(g.nodes_by_label("LoserOnly").is_empty());
    }
    assert!(matches!(
        client.send(BoltRequest::Begin { extra: vec![] }).await,
        BoltResponse::Success { .. }
    ));
    client.run("CREATE (n:AfterFailure)").await;
    assert!(matches!(
        client.send(BoltRequest::Commit).await,
        BoltResponse::Success { .. }
    ));
    assert_eq!(
        graph.read().unwrap().nodes_by_label("AfterFailure").len(),
        1
    );
}

#[tokio::test]
async fn unique_commit_has_schema_code() {
    rejected_commit(true, true).await;
}

#[tokio::test]
async fn conflict_commit_has_transient_code() {
    rejected_commit(false, true).await;
}

#[tokio::test]
async fn rejected_commit_reset_releases_engine_transaction() {
    rejected_commit(true, false).await;
}

#[tokio::test]
async fn overlapping_transactions_keep_parallel_edges_for_unconstrained_type() {
    overlapping_relationship_creates(false).await;
}

#[tokio::test]
async fn overlapping_transactions_retry_to_same_relationship_for_unique_type() {
    overlapping_relationship_creates(true).await;
}

async fn overlapping_relationship_creates(unique: bool) {
    const CREATE: &str = "MATCH (p:Person {id:'x'}), (r:OrganizationRole {org:'A',code:'site'}) CREATE (p)-[:ELIGIBLE_FOR {author:'first',created_at:10}]->(r)";
    const RETRY: &str = "MATCH (p:Person {id:'x'}), (r:OrganizationRole {org:'A',code:'site'}) CREATE (p)-[:ELIGIBLE_FOR {author:'second',created_at:20}]->(r)";
    const READ: &str = "MATCH (p:Person)-[e:ELIGIBLE_FOR]->(r:OrganizationRole) RETURN e";

    let (registry, _dir) = common::single_db_registry().await;
    let graph = registry
        .acquire(common::DEFAULT_TEST_DB, "test")
        .await
        .unwrap()
        .graph();
    if unique {
        let mut graph = graph.write().unwrap();
        graph.declare_unique_edge_type("ELIGIBLE_FOR").unwrap();
        graph
            .declare_composite_node_key("OrganizationRole", &["org", "code"])
            .unwrap();
    }
    let auth = Arc::new(NoAuthProvider);
    let (writer, reader, _first_shutdown) =
        common::spawn_single_db_handler(Arc::clone(&auth), Arc::clone(&registry)).await;
    let mut first = Client { writer, reader };
    let (writer, reader, _second_shutdown) = common::spawn_single_db_handler(auth, registry).await;
    let mut second = Client { writer, reader };

    for client in [&mut first, &mut second] {
        client
            .expect_success(BoltRequest::Hello { extra: vec![] })
            .await;
        client.run("RETURN 1 AS selected").await;
    }
    first.run("MERGE (p:Person {id:'x'})").await;
    first
        .run("MERGE (r:OrganizationRole {org:'A',code:'site'})")
        .await;

    for (client, query) in [(&mut first, CREATE), (&mut second, RETRY)] {
        client
            .expect_success(BoltRequest::Begin { extra: vec![] })
            .await;
        client.run(query).await;
    }
    first.expect_success(BoltRequest::Commit).await;
    let response = second.send(BoltRequest::Commit).await;
    if unique {
        expect_failure(response, "Neo.TransientError.Transaction.Outdated");
        second.expect_success(BoltRequest::Reset).await;
        let (original, _) = first.run(READ).await;
        assert_eq!(original.len(), 1);
        assert!(matches!(
            original[0].as_slice(),
            [PackStreamValue::Struct {
                tag: TAG_RELATIONSHIP,
                ..
            }]
        ));
        second
            .expect_success(BoltRequest::Begin { extra: vec![] })
            .await;
        let (_, metadata) = second.run(RETRY).await;
        assert!(metadata.contains(&(
            "stats".into(),
            PackStreamValue::Dict(vec![(
                "contains-updates".into(),
                PackStreamValue::Bool(false)
            ),])
        )));
        assert_eq!(second.run(READ).await.0, original);
        second.expect_success(BoltRequest::Commit).await;
        overlapping_composite_creates(&mut first, &mut second).await;
    } else {
        assert!(matches!(response, BoltResponse::Success { .. }));
    }

    let graph = graph.read().unwrap();
    let source = graph.nodes_by_label("Person")[0];
    let target =
        graph.nodes_by_label_and_property("OrganizationRole", "org", &Property::String("A".into()))
            [0];
    let edges = graph.edges_between(source, target, "ELIGIBLE_FOR").unwrap();
    assert_eq!(edges.len(), if unique { 1 } else { 2 });
    if unique {
        assert_eq!(graph.nodes_by_label("OrganizationRole").len(), 2);
        assert_eq!(
            edges[0].properties(),
            &ermya_graph::props! { "author" => "first", "created_at" => 10_i64 }
        );
    }
}

async fn overlapping_composite_creates(first: &mut Client, second: &mut Client) {
    for client in [&mut *first, &mut *second] {
        client
            .expect_success(BoltRequest::Begin { extra: vec![] })
            .await;
        client
            .run("MERGE (r:OrganizationRole {org:'B',code:'site'})")
            .await;
    }
    first.expect_success(BoltRequest::Commit).await;
    expect_failure(
        second.send(BoltRequest::Commit).await,
        "Neo.ClientError.Schema.ConstraintValidationFailed",
    );
}

fn expect_failure(response: BoltResponse, code: &str) {
    let BoltResponse::Failure { metadata } = response else {
        panic!("expected failure: {response:?}");
    };
    assert!(
        metadata.contains(&("code".into(), PackStreamValue::String(code.into()))),
        "{metadata:?}"
    );
}

#[tokio::test]
async fn disconnect_releases_open_transaction() {
    let (registry, _dir) = common::single_db_registry().await;
    let graph = registry
        .acquire(common::DEFAULT_TEST_DB, "test")
        .await
        .unwrap()
        .graph();
    let (writer, reader, _shutdown) =
        common::spawn_single_db_handler(Arc::new(NoAuthProvider), registry).await;
    let mut client = Client { writer, reader };
    client.send(BoltRequest::Hello { extra: vec![] }).await;
    client.run("RETURN 1 AS selected").await;
    client.send(BoltRequest::Begin { extra: vec![] }).await;
    client.run("CREATE (n:Abandoned)").await;
    drop(client);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if graph.read().unwrap().pending_version_chains() == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("disconnect must roll back pending deltas");
    assert!(graph.read().unwrap().nodes_by_label("Abandoned").is_empty());
}
