use crate::{Graph, NodeId, PrivateNamespace, props};

fn seeded_graph() -> (Graph, PrivateNamespace, NodeId) {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("example.catalog").unwrap();
    let seed = graph.begin_txn().unwrap();
    let node = graph.add_node_in_txn(seed, "Isolated", props! {}).unwrap();
    graph
        .private_put_in_txn(seed, &owner, b"key", b"value")
        .unwrap();
    graph.commit_txn(seed).unwrap();
    (graph, owner, node)
}

#[test]
fn private_gc_skips_empty_and_public_commits_with_clean_private_data() {
    for keep_snapshot in [false, true] {
        let (mut graph, owner, node) = seeded_graph();
        let reader = keep_snapshot.then(|| graph.begin_txn().unwrap());
        let visits = graph.private_store.gc_visited_keys();

        let empty = graph.begin_txn().unwrap();
        graph.commit_txn(empty).unwrap();
        assert_eq!(graph.private_store.gc_visited_keys(), visits);

        graph.remove_node(node).unwrap();
        assert!(!graph.node_visible(node));
        assert_eq!(graph.private_store.gc_visited_keys(), visits);
        assert_eq!(
            graph.private_get(&owner, b"key").unwrap(),
            Some(b"value".to_vec())
        );
        if let Some(reader) = reader {
            graph.rollback_txn(reader).unwrap();
        }
    }
}

#[test]
fn private_gc_collects_when_an_empty_or_public_commit_releases_a_snapshot() {
    enum Finish {
        Empty,
        Public,
        RollbackThenPublic,
    }

    for finish in [Finish::Empty, Finish::Public, Finish::RollbackThenPublic] {
        let (mut graph, owner, node) = seeded_graph();
        let older = graph.begin_txn().unwrap();
        let writer = graph.begin_txn().unwrap();
        graph.private_delete_in_txn(writer, &owner, b"key").unwrap();
        graph.commit_txn(writer).unwrap();
        assert_eq!(
            graph.private_get_in_txn(older, &owner, b"key").unwrap(),
            Some(b"value".to_vec())
        );
        let visits = graph.private_store.gc_visited_keys();

        match finish {
            Finish::Empty => graph.commit_txn(older).unwrap(),
            Finish::Public => {
                graph.remove_node_in_txn(older, node).unwrap();
                graph.commit_txn(older).unwrap();
                assert!(!graph.node_visible(node));
            }
            Finish::RollbackThenPublic => {
                graph.rollback_txn(older).unwrap();
                assert_eq!(graph.private_store.gc_visited_keys(), visits);
                graph.remove_node(node).unwrap();
                assert!(!graph.node_visible(node));
            }
        }
        assert_eq!(graph.private_store.gc_visited_keys() - visits, 1);
        assert_eq!(graph.private_get(&owner, b"key").unwrap(), None);
    }
}
