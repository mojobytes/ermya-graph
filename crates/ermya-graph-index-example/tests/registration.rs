use ermya_graph::{
    Error, Graph, GraphConfig, IndexEntity, IndexEntityId, Property, Result, SecondaryIndex,
    WalRecord, WalWriter, backup, props,
};
use ermya_graph_index_example::NameIndex;

#[test]
fn external_index_registers_and_rebuilds_on_file_graph() {
    let dir = tempfile::tempdir().unwrap();
    let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}

#[test]
fn external_index_registers_on_memory_graph() {
    let mut graph = Graph::new();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}

#[test]
fn rebuild_skips_committed_deletions_before_vacuum() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    let txn = graph.begin_txn().unwrap();
    graph.remove_node_in_txn(txn, id).unwrap();
    graph.commit_txn(txn).unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn committed_node_mutations_update_registered_index() {
    let mut graph = Graph::new();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    let mut node = graph.node(id).unwrap();
    node.properties_mut()
        .insert("name".into(), Property::String("Bob".into()));
    graph.update_node(id, &node).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Bob")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.remove_node(id).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Bob")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn transaction_lookup_sees_own_writes_and_rollback() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let txn = graph.begin_txn().unwrap();
    let id = graph
        .add_node_in_txn(txn, "Person", props! { "name" => "Alice" })
        .unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(txn, "example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.rollback_txn(txn).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn committed_transaction_updates_index_and_old_snapshot_reads_old_value() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let old = graph.begin_txn().unwrap();
    let writer = graph.begin_txn().unwrap();
    let mut node = graph.node_in_txn(writer, id).unwrap();
    node.properties_mut()
        .insert("name".into(), Property::String("Bob".into()));
    graph.update_node_in_txn(writer, id, &node).unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(writer, "example.name", b"Bob")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.commit_txn(writer).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Bob")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(old, "example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.rollback_txn(old).unwrap();
}

#[test]
fn conflicting_writes_leave_index_at_visible_value() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let first = graph.begin_txn().unwrap();
    let second = graph.begin_txn().unwrap();
    for (txn, name) in [(first, "Bob"), (second, "Carol")] {
        let mut node = graph.node_in_txn(txn, id).unwrap();
        node.properties_mut()
            .insert("name".into(), Property::String(name.into()));
        graph.update_node_in_txn(txn, id, &node).unwrap();
    }
    graph.commit_txn(first).unwrap();
    assert!(matches!(
        graph.commit_txn(second),
        Err(Error::WriteConflict)
    ));
    graph.rollback_txn(second).unwrap();
    let visible = graph.node(id).unwrap();
    assert_eq!(
        visible.properties().get("name").unwrap().as_str(),
        Some("Bob")
    );
    let key = visible
        .properties()
        .get("name")
        .unwrap()
        .as_str()
        .unwrap()
        .as_bytes();
    assert_eq!(
        graph.lookup_secondary_index("example.name", key).unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    for stale in [b"Alice".as_slice(), b"Bob".as_slice(), b"Carol".as_slice()] {
        if stale != key {
            assert!(
                graph
                    .lookup_secondary_index("example.name", stale)
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

struct FailingIndex;

impl SecondaryIndex for FailingIndex {
    fn name(&self) -> &str {
        "failing"
    }
    fn clear(&mut self) -> Result<()> {
        Ok(())
    }
    fn apply(&mut self, _: Option<IndexEntity<'_>>, _: Option<IndexEntity<'_>>) -> Result<()> {
        Err(ermya_graph::Error::SecondaryIndex(
            "injected failure".into(),
        ))
    }
    fn lookup(&self, _: &[u8]) -> Result<Vec<IndexEntityId>> {
        Ok(vec![])
    }
    fn keys(&self, _: IndexEntity<'_>) -> Result<Vec<Vec<u8>>> {
        Ok(Vec::new())
    }
}

#[test]
fn index_failure_invalidates_lookup_after_committed_mutation() {
    let mut graph = Graph::new();
    graph
        .register_secondary_index(Box::new(FailingIndex))
        .unwrap();
    graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    assert!(graph.lookup_secondary_index("failing", b"Alice").is_err());
}

#[test]
fn edge_mutations_and_node_cascade_update_index() {
    let mut graph = Graph::new();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let a = graph.add_node("Person", props! {}).unwrap();
    let b = graph.add_node("Person", props! {}).unwrap();
    let edge = graph
        .add_edge("KNOWS", a, b, props! { "name" => "friend" })
        .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"friend")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
    let mut updated = graph.edge(edge).unwrap();
    updated
        .properties_mut()
        .insert("name".into(), Property::String("colleague".into()));
    graph.update_edge(edge, &updated).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"friend")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"colleague")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
    graph.remove_node(a).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"colleague")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn transactional_edge_update_changes_key_on_commit() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let a = graph.add_node("Person", props! {}).unwrap();
    let b = graph.add_node("Person", props! {}).unwrap();
    let edge = graph
        .add_edge("KNOWS", a, b, props! { "name" => "friend" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let txn = graph.begin_txn().unwrap();
    let mut updated = graph.edge_in_txn(txn, edge).unwrap();
    updated
        .properties_mut()
        .insert("name".into(), Property::String("colleague".into()));
    graph.update_edge_in_txn(txn, edge, &updated).unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(txn, "example.name", b"colleague")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"friend")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
    graph.commit_txn(txn).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"friend")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"colleague")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
}

#[test]
fn transactional_delete_is_visible_to_writer_then_committed() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let txn = graph.begin_txn().unwrap();
    graph.remove_node_in_txn(txn, id).unwrap();
    assert!(
        graph
            .lookup_secondary_index_in_txn(txn, "example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.commit_txn(txn).unwrap();
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn old_snapshot_finds_entity_deleted_by_newer_transaction() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let id = graph
        .add_node("Person", props! { "name" => "Alice" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let old = graph.begin_txn().unwrap();
    let writer = graph.begin_txn().unwrap();
    graph.remove_node_in_txn(writer, id).unwrap();
    graph.commit_txn(writer).unwrap();
    graph.vacuum_once().unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(old, "example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
    graph.rollback_txn(old).unwrap();
}

#[test]
fn old_snapshot_finds_edge_deleted_by_newer_transaction() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let a = graph.add_node("Person", props! {}).unwrap();
    let b = graph.add_node("Person", props! {}).unwrap();
    let edge = graph
        .add_edge("KNOWS", a, b, props! { "name" => "friend" })
        .unwrap();
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    let old = graph.begin_txn().unwrap();
    let writer = graph.begin_txn().unwrap();
    graph.remove_edge_in_txn(writer, edge).unwrap();
    graph.commit_txn(writer).unwrap();
    graph.vacuum_once().unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index_in_txn(old, "example.name", b"friend")
            .unwrap(),
        vec![IndexEntityId::Edge(edge)]
    );
    graph.rollback_txn(old).unwrap();
}

#[test]
fn reopen_rebuilds_committed_index_before_returning_graph() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        graph.enable_mvcc();
        let txn = graph.begin_txn().unwrap();
        let id = graph
            .add_node_in_txn(txn, "Person", props! { "name" => "Alice" })
            .unwrap();
        graph.commit_txn(txn).unwrap();
        id
    };
    let graph = Graph::open_with_secondary_indexes(
        dir.path(),
        &GraphConfig::default(),
        vec![Box::new(NameIndex::new())],
    )
    .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}

#[test]
fn backup_restore_rebuilds_index_before_lookup() {
    let source = tempfile::tempdir().unwrap();
    let snapshot = tempfile::tempdir().unwrap();
    let restored = tempfile::tempdir().unwrap();
    let id = {
        let mut graph = Graph::open(source.path(), &GraphConfig::default()).unwrap();
        graph
            .register_secondary_index(Box::new(NameIndex::new()))
            .unwrap();
        let id = graph
            .add_node("Person", props! { "name" => "Alice" })
            .unwrap();
        assert_eq!(
            graph
                .lookup_secondary_index("example.name", b"Alice")
                .unwrap(),
            vec![IndexEntityId::Node(id)]
        );
        graph.flush().unwrap();
        id
    };
    let snapshot_dir = snapshot.path().join("snapshot");
    backup::copy_db_files_atomic(source.path(), &snapshot_dir).unwrap();
    let restored_dir = restored.path().join("database");
    backup::restore_db_files_atomic(&snapshot_dir, &restored_dir).unwrap();
    let graph = Graph::open_with_secondary_indexes(
        &restored_dir,
        &GraphConfig::default(),
        vec![Box::new(NameIndex::new())],
    )
    .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}

#[test]
fn failed_rebuild_does_not_return_a_queryable_graph() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        graph
            .add_node("Person", props! { "name" => "Alice" })
            .unwrap();
        graph.flush().unwrap();
    }
    let result = Graph::open_with_secondary_indexes(
        dir.path(),
        &GraphConfig::default(),
        vec![Box::new(FailingIndex)],
    );
    assert!(matches!(result, Err(ermya_graph::Error::SecondaryIndex(_))));
}

#[test]
fn database_created_without_extension_remains_compatible() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        let id = graph
            .add_node("Person", props! { "name" => "Alice" })
            .unwrap();
        graph.flush().unwrap();
        id
    };
    let graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
    assert_eq!(
        graph
            .node(id)
            .unwrap()
            .properties()
            .get("name")
            .unwrap()
            .as_str(),
        Some("Alice")
    );
    assert!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .is_err()
    );
    drop(graph);
    let graph = Graph::open_with_secondary_indexes(
        dir.path(),
        &GraphConfig::default(),
        vec![Box::new(NameIndex::new())],
    )
    .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}

#[test]
fn crash_writer_child() {
    let Ok(path) = std::env::var("ERMYA_INDEX_CRASH_DB") else {
        return;
    };
    let stage = std::env::var("ERMYA_INDEX_CRASH_STAGE").unwrap();
    let mut graph = if stage == "after_sync" {
        Graph::open_with_wal_observer(
            path,
            &GraphConfig::default(),
            Box::new(|_, _| std::process::exit(0)),
        )
        .unwrap()
    } else {
        Graph::open(path, &GraphConfig::default()).unwrap()
    };
    graph
        .register_secondary_index(Box::new(NameIndex::new()))
        .unwrap();
    graph.enable_mvcc();
    let txn = graph.begin_txn().unwrap();
    graph
        .add_node_in_txn(txn, "Person", props! { "name" => "Alice" })
        .unwrap();
    if stage != "before_commit" {
        graph.commit_txn(txn).unwrap();
    }
    std::process::exit(0);
}

#[test]
fn crash_before_and_after_commit_rebuilds_only_durable_state() {
    let executable = std::env::current_exe().unwrap();
    for (stage, expected_count) in [("before_commit", 0), ("after_sync", 1), ("after_commit", 1)] {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(&executable)
            .arg("--exact")
            .arg("crash_writer_child")
            .env("ERMYA_INDEX_CRASH_DB", dir.path())
            .env("ERMYA_INDEX_CRASH_STAGE", stage)
            .status()
            .unwrap();
        assert!(status.success(), "child failed at {stage}");
        let graph = Graph::open_with_secondary_indexes(
            dir.path(),
            &GraphConfig::default(),
            vec![Box::new(NameIndex::new())],
        )
        .unwrap();
        assert_eq!(
            graph
                .lookup_secondary_index("example.name", b"Alice")
                .unwrap()
                .len(),
            expected_count,
            "wrong recovery result at {stage}"
        );
    }
}

#[test]
fn recovery_ignores_durable_redo_without_commit_marker() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        let id = graph
            .add_node("Person", props! { "name" => "Alice" })
            .unwrap();
        graph.flush().unwrap();
        id
    };
    let mut wal = WalWriter::open(&dir.path().join("wal.log")).unwrap();
    wal.append(WalRecord::Begin {
        lsn: 0,
        txn_id: 777,
    })
    .unwrap();
    wal.append(WalRecord::TombstoneNode {
        lsn: 0,
        node_id: id.as_u64(),
        txn_id: Some(777),
    })
    .unwrap();
    wal.sync().unwrap();
    drop(wal);
    let graph = Graph::open_with_secondary_indexes(
        dir.path(),
        &GraphConfig::default(),
        vec![Box::new(NameIndex::new())],
    )
    .unwrap();
    assert_eq!(
        graph
            .lookup_secondary_index("example.name", b"Alice")
            .unwrap(),
        vec![IndexEntityId::Node(id)]
    );
}
