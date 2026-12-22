use ermya_graph::{Graph, GraphConfig, backup, props};

#[test]
fn private_record_commits_atomically_with_public_fact() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("example.catalog").unwrap();

    let txn = graph.begin_txn().unwrap();
    let id = graph
        .add_node_in_txn(txn, "Asset", props! { "name" => "pump" })
        .unwrap();
    graph
        .private_put_in_txn(txn, &owner, b"asset-1", b"verified")
        .unwrap();

    assert_eq!(
        graph.private_get_in_txn(txn, &owner, b"asset-1").unwrap(),
        Some(b"verified".to_vec())
    );
    assert_eq!(graph.private_get(&owner, b"asset-1").unwrap(), None);
    assert_eq!(graph.node_count(), 0);

    graph.commit_txn(txn).unwrap();
    assert_eq!(graph.node_count(), 1);
    assert_eq!(graph.node(id).unwrap().label(), "Asset");
    assert_eq!(
        graph.private_get(&owner, b"asset-1").unwrap(),
        Some(b"verified".to_vec())
    );
}

#[test]
fn private_record_survives_reopen_and_backup_restore() {
    let root = tempfile::tempdir().unwrap();
    let live = root.path().join("live");
    let snapshot = root.path().join("snapshot");
    {
        let mut graph = Graph::open(&live, &GraphConfig::default()).unwrap();
        graph.enable_mvcc();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        let txn = graph.begin_txn().unwrap();
        graph
            .add_node_in_txn(txn, "Asset", props! { "name" => "pump" })
            .unwrap();
        graph
            .private_put_in_txn(txn, &owner, b"asset-1", b"verified")
            .unwrap();
        graph.commit_txn(txn).unwrap();
        graph.flush().unwrap();
        backup::copy_db_files_atomic(&live, &snapshot).unwrap();
    }
    {
        let mut graph = Graph::open(&live, &GraphConfig::default()).unwrap();
        graph.enable_mvcc();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        let txn = graph.begin_txn().unwrap();
        graph
            .add_node_in_txn(txn, "Asset", props! { "name" => "later" })
            .unwrap();
        graph
            .private_put_in_txn(txn, &owner, b"asset-1", b"replaced")
            .unwrap();
        graph.commit_txn(txn).unwrap();
        graph.flush().unwrap();
    }
    backup::restore_db_files_atomic(&snapshot, &live).unwrap();
    for path in [&live, &snapshot] {
        let mut graph = Graph::open(path, &GraphConfig::default()).unwrap();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        assert_eq!(graph.node_count(), 1);
        assert_eq!(
            graph.private_get(&owner, b"asset-1").unwrap(),
            Some(b"verified".to_vec())
        );
    }
}

#[test]
fn private_crash_child() {
    let Ok(path) = std::env::var("ERMYA_PRIVATE_CRASH_DB") else {
        return;
    };
    let stage = std::env::var("ERMYA_PRIVATE_CRASH_STAGE").unwrap();
    let mut graph = Graph::open(path, &GraphConfig::default()).unwrap();
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("example.catalog").unwrap();
    let txn = graph.begin_txn().unwrap();
    if std::env::var_os("ERMYA_PRIVATE_CRASH_DELETE").is_some() {
        assert_eq!(
            graph.private_get(&owner, b"asset-1").unwrap(),
            Some(b"verified".to_vec())
        );
        graph
            .private_delete_in_txn(txn, &owner, b"asset-1")
            .unwrap();
    } else {
        graph
            .add_node_in_txn(txn, "Asset", props! { "name" => "pump" })
            .unwrap();
        graph
            .private_put_in_txn(txn, &owner, b"asset-1", b"verified")
            .unwrap();
    }
    if stage == "after_commit" {
        graph.commit_txn(txn).unwrap();
    }
    std::process::exit(0);
}

#[test]
fn crash_recovery_keeps_private_and_public_writes_atomic() {
    let executable = std::env::current_exe().unwrap();
    for (stage, expected) in [("before_commit", false), ("after_commit", true)] {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(&executable)
            .arg("--exact")
            .arg("private_crash_child")
            .env("ERMYA_PRIVATE_CRASH_DB", dir.path())
            .env("ERMYA_PRIVATE_CRASH_STAGE", stage)
            .env_remove("ERMYA_PRIVATE_CRASH_DELETE")
            .status()
            .unwrap();
        assert!(status.success(), "child failed at {stage}");
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        assert_eq!(graph.node_count() == 1, expected, "public state at {stage}");
        assert_eq!(
            graph.private_get(&owner, b"asset-1").unwrap().is_some(),
            expected,
            "private state at {stage}"
        );
    }
}

#[test]
fn crash_recovery_replays_committed_private_delete() {
    let executable = std::env::current_exe().unwrap();
    for (stage, expected) in [
        ("before_commit", Some(b"verified".to_vec())),
        ("after_commit", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
            graph.enable_mvcc();
            let owner = graph.register_private_namespace("example.catalog").unwrap();
            let seed = graph.begin_txn().unwrap();
            graph
                .private_put_in_txn(seed, &owner, b"asset-1", b"verified")
                .unwrap();
            graph.commit_txn(seed).unwrap();
            graph.flush().unwrap();
        }

        let status = std::process::Command::new(&executable)
            .arg("--exact")
            .arg("private_crash_child")
            .env("ERMYA_PRIVATE_CRASH_DB", dir.path())
            .env("ERMYA_PRIVATE_CRASH_STAGE", stage)
            .env("ERMYA_PRIVATE_CRASH_DELETE", "1")
            .status()
            .unwrap();
        assert!(status.success(), "child failed at {stage}");

        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        assert_eq!(graph.private_get(&owner, b"asset-1").unwrap(), expected);
    }
}

#[test]
fn private_delete_preserves_older_snapshot() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("example.catalog").unwrap();
    let seed = graph.begin_txn().unwrap();
    graph
        .private_put_in_txn(seed, &owner, b"asset-1", b"verified")
        .unwrap();
    graph.commit_txn(seed).unwrap();

    let older = graph.begin_txn().unwrap();
    let writer = graph.begin_txn().unwrap();
    graph
        .private_delete_in_txn(writer, &owner, b"asset-1")
        .unwrap();
    graph.commit_txn(writer).unwrap();
    let newer = graph.begin_txn().unwrap();

    assert_eq!(
        graph.private_get_in_txn(older, &owner, b"asset-1").unwrap(),
        Some(b"verified".to_vec())
    );
    assert_eq!(
        graph.private_get_in_txn(newer, &owner, b"asset-1").unwrap(),
        None
    );
    graph.rollback_txn(newer).unwrap();
    graph.commit_txn(older).unwrap();
    assert_eq!(graph.private_get(&owner, b"asset-1").unwrap(), None);
}

#[test]
fn private_namespace_is_bound_to_one_graph_and_rollback_discards_writes() {
    let mut first = Graph::new();
    first.enable_mvcc();
    let owner = first.register_private_namespace("example.catalog").unwrap();
    let mut second = Graph::new();
    second.enable_mvcc();
    second
        .register_private_namespace("example.catalog")
        .unwrap();
    let txn = second.begin_txn().unwrap();
    assert!(
        second
            .private_put_in_txn(txn, &owner, b"key", b"value")
            .is_err()
    );
    second.rollback_txn(txn).unwrap();

    let txn = first.begin_txn().unwrap();
    first
        .private_put_in_txn(txn, &owner, b"key", b"value")
        .unwrap();
    first.rollback_txn(txn).unwrap();
    assert_eq!(first.private_get(&owner, b"key").unwrap(), None);
}

#[test]
fn missing_private_sidecar_fails_open_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut graph = Graph::open(dir.path(), &GraphConfig::default()).unwrap();
        graph.enable_mvcc();
        let owner = graph.register_private_namespace("example.catalog").unwrap();
        let txn = graph.begin_txn().unwrap();
        graph
            .private_put_in_txn(txn, &owner, b"key", b"value")
            .unwrap();
        graph.commit_txn(txn).unwrap();
        graph.flush().unwrap();
    }
    std::fs::remove_file(dir.path().join("private.bin")).unwrap();
    assert!(Graph::open(dir.path(), &GraphConfig::default()).is_err());
}

#[test]
fn private_write_conflict_preserves_first_committer_and_reader_snapshot() {
    let mut graph = Graph::new();
    graph.enable_mvcc();
    let owner = graph.register_private_namespace("example.catalog").unwrap();
    let seed = graph.begin_txn().unwrap();
    graph
        .private_put_in_txn(seed, &owner, b"key", b"base")
        .unwrap();
    graph.commit_txn(seed).unwrap();

    let first = graph.begin_txn().unwrap();
    let second = graph.begin_txn().unwrap();
    let reader = graph.begin_txn().unwrap();
    graph
        .private_put_in_txn(first, &owner, b"key", b"first")
        .unwrap();
    graph
        .private_put_in_txn(second, &owner, b"key", b"second")
        .unwrap();
    graph.commit_txn(first).unwrap();
    assert_eq!(
        graph.private_get_in_txn(reader, &owner, b"key").unwrap(),
        Some(b"base".to_vec())
    );
    assert_eq!(
        graph.private_get_in_txn(second, &owner, b"key").unwrap(),
        Some(b"second".to_vec())
    );
    assert!(matches!(
        graph.commit_txn(second),
        Err(ermya_graph::Error::WriteConflict)
    ));
    graph.rollback_txn(second).unwrap();
    graph.rollback_txn(reader).unwrap();
    assert_eq!(
        graph.private_get(&owner, b"key").unwrap(),
        Some(b"first".to_vec())
    );
}

#[test]
fn persistent_private_storage_requires_wal() {
    let dir = tempfile::tempdir().unwrap();
    let mut graph = Graph::open(dir.path(), &GraphConfig::without_wal()).unwrap();
    assert!(graph.register_private_namespace("example.catalog").is_err());
}
