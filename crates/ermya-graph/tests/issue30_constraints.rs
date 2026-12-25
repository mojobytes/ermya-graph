use ermya_graph::{Error, Graph, GraphConfig, Properties, props};

const REL: &str = "ELIGIBLE_FOR";
const ROLE: &str = "OrganizationRole";

fn role(org: &str, code: &str) -> Properties {
    props! { "org" => org, "code" => code }
}

#[test]
fn retries_keep_original_edge_and_directed_pairs_are_independent() {
    let mut g = Graph::new();
    let src = g.add_node("Person", Properties::new()).unwrap();
    let first = g.add_node(ROLE, role("A", "site")).unwrap();
    let second = g.add_node(ROLE, role("B", "site")).unwrap();
    g.declare_unique_edge_type(REL).unwrap();

    let original = props! { "author" => "first writer", "created_at" => 10_i64 };
    let incoming = props! { "author" => "retry", "created_at" => 20_i64, "extra" => true };
    let edge = g.add_edge(REL, src, first, original.clone()).unwrap();
    assert_eq!(g.add_edge(REL, src, first, incoming).unwrap(), edge);
    assert_eq!(g.edge(edge).unwrap().properties(), &original);

    let sibling = g.add_edge(REL, src, second, Properties::new()).unwrap();
    let reverse = g.add_edge(REL, first, src, Properties::new()).unwrap();
    assert_ne!(sibling, edge);
    assert_ne!(reverse, edge);
    g.remove_edge(edge).unwrap();
    assert!(g.edges_between(src, first, REL).unwrap().is_empty());
    assert_eq!(g.edges_between(src, second, REL).unwrap()[0].id(), sibling);
    assert_eq!(g.edges_between(first, src, REL).unwrap()[0].id(), reverse);
}

#[test]
fn overlapping_edge_creates_conflict_and_retry_returns_winner_in_both_orders() {
    for reverse in [false, true] {
        let mut g = Graph::new();
        g.enable_mvcc();
        g.declare_unique_edge_type(REL).unwrap();
        let src = g.add_node("Person", Properties::new()).unwrap();
        let dst = g.add_node(ROLE, role("A", "site")).unwrap();
        let a = g.begin_txn().unwrap();
        let b = g.begin_txn().unwrap();
        let first = props! { "author" => "first", "created_at" => 10_i64 };
        let second = props! { "author" => "second", "created_at" => 20_i64 };
        let ea = g.add_edge_in_txn(a, REL, src, dst, first.clone()).unwrap();
        assert_eq!(
            g.add_edge_in_txn(a, REL, src, dst, second.clone()).unwrap(),
            ea
        );
        let eb = g.add_edge_in_txn(b, REL, src, dst, second.clone()).unwrap();
        let (win, lose, id, expected) = if reverse {
            (b, a, eb, second)
        } else {
            (a, b, ea, first)
        };
        let discarded = g
            .add_node_in_txn(lose, "Discarded", Properties::new())
            .unwrap();
        g.commit_txn(win).unwrap();
        assert!(matches!(g.commit_txn(lose), Err(Error::WriteConflict)));
        assert!(matches!(g.node(discarded), Err(Error::NodeNotFound(_))));
        g.rollback_txn(lose).unwrap();

        let retry = g.begin_txn().unwrap();
        assert_eq!(
            g.add_edge_in_txn(retry, REL, src, dst, Properties::new())
                .unwrap(),
            id
        );
        g.commit_txn(retry).unwrap();
        let edges = g.edges_between(src, dst, REL).unwrap();
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].id(), id);
        assert_eq!(edges[0].properties(), &expected);
    }
}

#[test]
fn relabel_checks_uniqueness_and_transaction_can_replace_deleted_edge() {
    let mut g = Graph::new();
    let src = g.add_node("Person", Properties::new()).unwrap();
    let dst = g.add_node(ROLE, role("A", "site")).unwrap();
    g.declare_unique_edge_type(REL).unwrap();
    let edge = g.add_edge(REL, src, dst, Properties::new()).unwrap();
    let other = g.add_edge("OTHER", src, dst, Properties::new()).unwrap();
    let mut relabeled = g.edge(other).unwrap();
    relabeled.set_label(REL);
    assert!(matches!(
        g.update_edge(other, &relabeled),
        Err(Error::ConstraintViolation { .. })
    ));

    g.enable_mvcc();
    let txn = g.begin_txn().unwrap();
    assert!(matches!(
        g.update_edge_in_txn(txn, other, &relabeled),
        Err(Error::ConstraintViolation { .. })
    ));
    g.remove_edge_in_txn(txn, edge).unwrap();
    g.update_edge_in_txn(txn, other, &relabeled).unwrap();
    assert_eq!(
        g.add_edge_in_txn(txn, REL, src, dst, Properties::new())
            .unwrap(),
        other
    );
    g.commit_txn(txn).unwrap();
    assert_eq!(g.edges_between(src, dst, REL).unwrap()[0].id(), other);
}

#[test]
fn composite_keys_apply_to_inserts_updates_and_pending_writes() {
    let mut g = Graph::new();
    g.declare_composite_node_key(ROLE, &["org", "code"])
        .unwrap();
    g.add_node(ROLE, role("A", "site")).unwrap();
    let same_org = g.add_node(ROLE, role("A", "global")).unwrap();
    g.add_node(ROLE, role("B", "site")).unwrap();
    g.add_node(ROLE, props! { "org" => "A" }).unwrap();
    g.add_node(ROLE, props! { "org" => "A" }).unwrap();
    assert!(matches!(
        g.add_node(ROLE, role("A", "site")),
        Err(Error::ConstraintViolation { .. })
    ));
    let mut update = g.node(same_org).unwrap();
    *update.properties_mut() = role("A", "site");
    assert!(matches!(
        g.update_node(same_org, &update),
        Err(Error::ConstraintViolation { .. })
    ));

    g.enable_mvcc();
    let txn = g.begin_txn().unwrap();
    assert!(matches!(
        g.update_node_in_txn(txn, same_org, &update),
        Err(Error::ConstraintViolation { .. })
    ));
    g.add_node_in_txn(txn, ROLE, role("Z", "site")).unwrap();
    assert!(matches!(
        g.add_node_in_txn(txn, ROLE, role("Z", "site")),
        Err(Error::ConstraintViolation { .. })
    ));
    g.remove_node_in_txn(txn, same_org).unwrap();
    g.add_node_in_txn(txn, ROLE, role("A", "global")).unwrap();
    g.commit_txn(txn).unwrap();
}

#[test]
fn overlapping_composite_keys_reject_loser_atomically_in_both_orders() {
    for reverse in [false, true] {
        let mut g = Graph::new();
        g.enable_mvcc();
        g.declare_composite_node_key(ROLE, &["org", "code"])
            .unwrap();
        let a = g.begin_txn().unwrap();
        let b = g.begin_txn().unwrap();
        let ia = g.add_node_in_txn(a, ROLE, role("A", "site")).unwrap();
        let ib = g.add_node_in_txn(b, ROLE, role("A", "site")).unwrap();
        let (win, lose, winner) = if reverse { (b, a, ib) } else { (a, b, ia) };
        let discarded = g
            .add_node_in_txn(lose, "Discarded", Properties::new())
            .unwrap();
        g.commit_txn(win).unwrap();
        assert!(matches!(
            g.commit_txn(lose),
            Err(Error::ConstraintViolation { .. })
        ));
        g.rollback_txn(lose).unwrap();
        assert_eq!(g.node_ids(), vec![winner]);
        assert!(matches!(g.node(discarded), Err(Error::NodeNotFound(_))));
    }
}

#[test]
fn existing_duplicates_prevent_activation() {
    let mut g = Graph::new();
    let src = g.add_node("Person", Properties::new()).unwrap();
    let dst = g.add_node(ROLE, role("A", "site")).unwrap();
    g.add_node(ROLE, role("A", "site")).unwrap();
    g.add_edge(REL, src, dst, Properties::new()).unwrap();
    g.add_edge(REL, src, dst, Properties::new()).unwrap();
    assert!(matches!(
        g.declare_unique_edge_type(REL),
        Err(Error::ConstraintViolation { .. })
    ));
    assert!(matches!(
        g.declare_composite_node_key(ROLE, &["org", "code"]),
        Err(Error::ConstraintViolation { .. })
    ));
    assert!(matches!(
        g.declare_composite_node_key(ROLE, &["org", "org"]),
        Err(Error::InvalidCompositeKey)
    ));
}

#[test]
fn declarations_also_check_transactions_that_started_before_activation() {
    let mut g = Graph::new();
    g.enable_mvcc();
    let src = g.add_node("Person", Properties::new()).unwrap();
    let dst = g.add_node(ROLE, role("A", "site")).unwrap();
    let edges = g.begin_txn().unwrap();
    g.add_edge_in_txn(edges, REL, src, dst, Properties::new())
        .unwrap();
    g.add_edge_in_txn(edges, REL, src, dst, Properties::new())
        .unwrap();
    let roles = g.begin_txn().unwrap();
    g.add_node_in_txn(roles, ROLE, role("B", "site")).unwrap();
    g.add_node_in_txn(roles, ROLE, role("B", "site")).unwrap();

    g.declare_unique_edge_type(REL).unwrap();
    g.declare_composite_node_key(ROLE, &["org", "code"])
        .unwrap();
    assert!(matches!(g.commit_txn(edges), Err(Error::WriteConflict)));
    assert!(matches!(
        g.commit_txn(roles),
        Err(Error::ConstraintViolation { .. })
    ));
    g.rollback_txn(edges).unwrap();
    g.rollback_txn(roles).unwrap();
}

#[test]
fn updates_reject_snapshots_for_a_different_entity() {
    let mut g = Graph::new();
    let first = g.add_node(ROLE, role("A", "site")).unwrap();
    let second = g.add_node(ROLE, role("B", "site")).unwrap();
    let incoming = g.node(second).unwrap();
    let first_edge = g.add_edge(REL, first, second, Properties::new()).unwrap();
    let second_edge = g.add_edge(REL, second, first, Properties::new()).unwrap();
    let incoming_edge = g.edge(second_edge).unwrap();

    assert!(matches!(
        g.update_node(first, &incoming),
        Err(Error::InvalidEntityUpdate(_))
    ));
    assert!(matches!(
        g.update_edge(first_edge, &incoming_edge),
        Err(Error::InvalidEntityUpdate(_))
    ));
    g.enable_mvcc();
    let txn = g.begin_txn().unwrap();
    assert!(matches!(
        g.update_node_in_txn(txn, first, &incoming),
        Err(Error::InvalidEntityUpdate(_))
    ));
    assert!(matches!(
        g.update_edge_in_txn(txn, first_edge, &incoming_edge),
        Err(Error::InvalidEntityUpdate(_))
    ));
    g.commit_txn(txn).unwrap();
    assert_eq!(g.node(first).unwrap().properties(), &role("A", "site"));
    assert_eq!(g.edge(first_edge).unwrap().source(), first);
}

#[test]
fn unconstrained_edge_keeps_quota_error_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let config = GraphConfig::default();
    let node = {
        let mut g = Graph::open(path, &config).unwrap();
        g.add_node(ROLE, role("A", "site")).unwrap()
    };
    let mut g = Graph::open_with_hook(
        path,
        &config,
        Box::new(|| {
            Err(Error::QuotaExceeded {
                path: "test".into(),
                limit_bytes: 1,
                current_bytes: 2,
            })
        }),
    )
    .unwrap();
    g.enable_mvcc();
    assert!(matches!(
        g.add_edge_in_txn(0, REL, node, node, Properties::new()),
        Err(Error::QuotaExceeded { .. })
    ));
}

#[test]
fn declarations_survive_reopening_legacy_schema_and_wal_data() {
    let dir = tempfile::tempdir().unwrap();
    let config = GraphConfig::default();
    {
        let mut g = Graph::open(dir.path(), &config).unwrap();
        g.schema_catalog_mut()
            .add_unique_constraint("Person", "name");
        g.schema_catalog_mut().mark_label_append_only("Event", 42);
        g.persist_schema().unwrap();
    }
    let (src, dst, edge) = {
        let mut g = Graph::open(dir.path(), &config).unwrap();
        g.declare_unique_edge_type(REL).unwrap();
        g.declare_composite_node_key(ROLE, &["org", "code"])
            .unwrap();
        g.enable_mvcc();
        let txn = g.begin_txn().unwrap();
        let src = g.add_node_in_txn(txn, "Person", Properties::new()).unwrap();
        let dst = g.add_node_in_txn(txn, ROLE, role("A", "site")).unwrap();
        let edge = g
            .add_edge_in_txn(txn, REL, src, dst, Properties::new())
            .unwrap();
        g.commit_txn(txn).unwrap();
        (src, dst, edge)
    };
    let mut g = Graph::open(dir.path(), &config).unwrap();
    assert!(g.schema_catalog().has_unique_constraint("Person", "name"));
    assert_eq!(g.schema_catalog().append_only_since("Event"), Some(42));
    assert_eq!(g.add_edge(REL, src, dst, Properties::new()).unwrap(), edge);
    assert!(matches!(
        g.add_node(ROLE, role("A", "site")),
        Err(Error::ConstraintViolation { .. })
    ));
}

#[test]
fn truncated_extended_schema_prevents_reopening_without_constraints() {
    let dir = tempfile::tempdir().unwrap();
    let config = GraphConfig::default();
    {
        let mut g = Graph::open(dir.path(), &config).unwrap();
        g.declare_composite_node_key(ROLE, &["org", "code"])
            .unwrap();
    }
    let schema = dir.path().join("schema.bin");
    let mut bytes = std::fs::read(&schema).unwrap();
    bytes.pop();
    std::fs::write(schema, bytes).unwrap();
    assert!(matches!(
        Graph::open(dir.path(), &config),
        Err(Error::CorruptIndex(_))
    ));
}

#[test]
fn activated_directory_requires_v5_and_a_complete_schema() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let config = GraphConfig::default();
    let mut g = Graph::open(&store, &config).unwrap();
    let version = || {
        let bytes = std::fs::read(store.join("graph.meta")).unwrap();
        u16::from_le_bytes(bytes[4..6].try_into().unwrap())
    };
    assert_eq!(version(), 4);
    let legacy_copy = dir.path().join("legacy-copy");
    g.flush().unwrap();
    ermya_graph::backup::copy_db_files_atomic(&store, &legacy_copy).unwrap();
    g.declare_unique_edge_type(REL).unwrap();
    assert_eq!(version(), 5);
    g.flush().unwrap();
    drop(g);
    std::fs::copy(store.join("schema.bin"), legacy_copy.join("schema.bin")).unwrap();
    let snapshot = dir.path().join("snapshot");
    assert!(matches!(
        ermya_graph::backup::copy_db_files_atomic(&legacy_copy, &snapshot),
        Err(Error::Backup(_))
    ));
    std::fs::remove_file(store.join("schema.bin")).unwrap();

    assert!(matches!(
        Graph::open(&store, &config),
        Err(Error::CorruptIndex(_))
    ));
    assert!(matches!(
        ermya_graph::backup::copy_db_files_atomic(&store, &snapshot),
        Err(Error::Backup(_))
    ));
    assert!(!snapshot.exists());
    assert!(matches!(
        ermya_graph::backup::restore_db_files_atomic(&store, &snapshot),
        Err(ermya_graph::backup::RestoreError::SourceInvalid(_))
    ));
}

#[test]
fn activation_waits_for_batch_and_persists_cleanup_without_wal() {
    let dir = tempfile::tempdir().unwrap();
    let config = GraphConfig::without_wal();
    let mut g = Graph::open(dir.path(), &config).unwrap();
    g.add_node(ROLE, role("A", "site")).unwrap();
    let duplicate = g.add_node(ROLE, role("A", "site")).unwrap();
    g.flush().unwrap();
    g.begin_batch();
    g.remove_node(duplicate).unwrap();
    assert!(matches!(
        g.declare_composite_node_key(ROLE, &["org", "code"]),
        Err(Error::ConstraintActivationPending(_))
    ));
    g.end_batch().unwrap();
    g.declare_composite_node_key(ROLE, &["org", "code"])
        .unwrap();
    drop(g);

    let mut reopened = Graph::open(dir.path(), &config).unwrap();
    assert_eq!(reopened.nodes_by_label(ROLE).len(), 1);
    assert!(matches!(
        reopened.add_node(ROLE, role("A", "site")),
        Err(Error::ConstraintViolation { .. })
    ));
}

#[test]
fn replacing_legacy_ddl_keeps_extended_rules() {
    let mut g = Graph::new();
    let src = g.add_node("Person", Properties::new()).unwrap();
    let dst = g.add_node(ROLE, role("A", "site")).unwrap();
    g.declare_unique_edge_type(REL).unwrap();
    g.declare_composite_node_key(ROLE, &["org", "code"])
        .unwrap();
    let edge = g.add_edge(REL, src, dst, Properties::new()).unwrap();
    *g.schema_catalog_mut() = Graph::new().schema_catalog().clone();
    assert_eq!(g.add_edge(REL, src, dst, Properties::new()).unwrap(), edge);
    assert!(matches!(
        g.add_node(ROLE, role("A", "site")),
        Err(Error::ConstraintViolation { .. })
    ));
}

#[test]
fn pinned_versions_cannot_enter_activation_or_a_wal_free_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let snapshot = dir.path().join("snapshot");
    let config = GraphConfig::default();
    let mut g = Graph::open(&store, &config).unwrap();
    g.add_node(ROLE, role("A", "site")).unwrap();
    let duplicate = g.add_node(ROLE, role("A", "site")).unwrap();
    g.flush().unwrap();
    g.enable_mvcc();
    let reader = g.begin_txn().unwrap();
    g.remove_node(duplicate).unwrap();
    assert!(matches!(
        g.declare_composite_node_key(ROLE, &["org", "code"]),
        Err(Error::ConstraintActivationPending(_))
    ));
    g.rollback_txn(reader).unwrap();
    g.declare_composite_node_key(ROLE, &["org", "code"])
        .unwrap();
    g.flush().unwrap();
    let stale_backup = dir.path().join("store.bak");
    ermya_graph::backup::copy_db_files_atomic(&store, &stale_backup).unwrap();

    let reader = g.begin_txn().unwrap();
    let writer = g.begin_txn().unwrap();
    g.add_node_in_txn(writer, ROLE, role("B", "site")).unwrap();
    g.commit_txn(writer).unwrap();
    g.flush().unwrap();
    assert!(matches!(
        ermya_graph::backup::copy_db_files_atomic(&store, &snapshot),
        Err(Error::Backup(_))
    ));
    assert!(!snapshot.exists());
    g.rollback_txn(reader).unwrap();
    drop(g);
    assert!(matches!(
        Graph::open(&store, &GraphConfig::without_wal()),
        Err(Error::CorruptIndex(_))
    ));
    assert!(matches!(
        ermya_graph::backup::reconcile_restore_artifacts(&store).unwrap(),
        ermya_graph::backup::ReconcileOutcome::RemovedResidual
    ));

    let mut recovered = Graph::open(&store, &config).unwrap();
    assert_eq!(recovered.nodes_by_label(ROLE).len(), 2);
    recovered.flush().unwrap();
    ermya_graph::backup::copy_db_files_atomic(&store, &snapshot).unwrap();
    assert_eq!(
        Graph::open(&snapshot, &GraphConfig::without_wal())
            .unwrap()
            .nodes_by_label(ROLE)
            .len(),
        2
    );
}

#[test]
fn legacy_graph_can_still_recover_from_a_truncated_legacy_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let config = GraphConfig::default();
    let mut g = Graph::open(dir.path(), &config).unwrap();
    g.add_node(ROLE, role("A", "site")).unwrap();
    g.flush().unwrap();
    drop(g);
    std::fs::write(dir.path().join("schema.bin"), b"TG").unwrap();
    let restored = Graph::open(dir.path(), &config).unwrap();
    assert_eq!(restored.nodes_by_label(ROLE).len(), 1);
}
