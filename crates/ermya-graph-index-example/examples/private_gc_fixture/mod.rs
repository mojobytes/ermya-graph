use ermya_graph::{Graph, PrivateNamespace};

pub(super) const ROUNDS: usize = 7;

pub(super) fn seed(graph: &mut Graph, key_count: u64) -> PrivateNamespace {
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("bench.private").unwrap();
    let txn = graph.begin_txn().unwrap();
    for key in 0..key_count {
        graph
            .private_put_in_txn(txn, &owner, &key.to_be_bytes(), b"value")
            .unwrap();
    }
    graph.commit_txn(txn).unwrap();
    owner
}
