mod common;

use std::sync::Arc;

use ermya_graph::Graph;
use ermya_graph_protocol::bolt_message::BoltResponse;
use ermya_graph_server::auth::{
    SecretString, SystemGraphAuthProvider, SystemGraphAuthStore, UserStore,
};

async fn run(
    writer: &mut ermya_graph_protocol::bolt_frame::BoltChunkedWriter<
        tokio::io::WriteHalf<tokio::io::DuplexStream>,
    >,
    reader: &mut ermya_graph_protocol::bolt_frame::BoltChunkedReader<
        tokio::io::ReadHalf<tokio::io::DuplexStream>,
    >,
    query: &str,
) -> Vec<BoltResponse> {
    common::bolt_send(
        writer,
        &common::run_message_with_db(query, common::DEFAULT_TEST_DB),
    )
    .await;
    let response = common::bolt_recv(reader).await;
    assert!(
        matches!(response, BoltResponse::Success { .. }),
        "{query}: {response:?}"
    );
    common::bolt_send(writer, &common::pull()).await;
    let mut responses = Vec::new();
    loop {
        let response = common::bolt_recv(reader).await;
        let done = matches!(response, BoltResponse::Success { .. });
        assert!(
            done || matches!(response, BoltResponse::Record { .. }),
            "{query}: {response:?}"
        );
        responses.push(response);
        if done {
            return responses;
        }
    }
}

#[tokio::test]
async fn bolt_cannot_list_or_mutate_private_records() {
    let (registry, _dir) = common::single_db_registry().await;
    let identity = Arc::new(
        SystemGraphAuthStore::new(Arc::new(std::sync::RwLock::new(Graph::new()))).unwrap(),
    );
    identity
        .create_user("reader", &SecretString::new("passw0rd12".into()), false)
        .await
        .unwrap();
    let auth = Arc::new(SystemGraphAuthProvider::from_store(identity));
    let db = registry
        .acquire(common::DEFAULT_TEST_DB, "test")
        .await
        .unwrap();
    let graph = db.graph();
    let owner = {
        let mut graph = graph.write().unwrap();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        let txn = graph.begin_txn().unwrap();
        graph
            .private_put_in_txn(txn, &owner, b"asset-1", b"private-token-491")
            .unwrap();
        graph.commit_txn(txn).unwrap();
        owner
    };

    let (mut writer, mut reader, _shutdown) = common::spawn_single_db_handler(auth, registry).await;
    common::bolt_send(
        &mut writer,
        &common::hello_with_extras(&[("principal", "reader"), ("credentials", "passw0rd12")]),
    )
    .await;
    assert!(matches!(
        common::bolt_recv(&mut reader).await,
        BoltResponse::Success { .. }
    ));

    let listed = run(&mut writer, &mut reader, "MATCH (n) RETURN n").await;
    assert!(
        listed
            .iter()
            .all(|response| !matches!(response, BoltResponse::Record { .. }))
    );
    assert!(!format!("{listed:?}").contains("private-token-491"));

    run(
        &mut writer,
        &mut reader,
        "CREATE (n:PrivateStorage {key:'asset-1'})",
    )
    .await;
    run(
        &mut writer,
        &mut reader,
        "MATCH (n:PrivateStorage) DETACH DELETE n",
    )
    .await;
    assert_eq!(
        graph
            .read()
            .unwrap()
            .private_get(&owner, b"asset-1")
            .unwrap(),
        Some(b"private-token-491".to_vec())
    );
}
