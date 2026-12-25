// SPDX-License-Identifier: MIT

use super::Graph;
use crate::error::{EdgeId, Error, NodeId, Result};
use crate::index::PropertyValueKey;
use crate::mvcc::{Delta, EntityKey, EntitySnapshot};
use crate::property::{Properties, Property};
use crate::schema::{ConstraintKey, ExtendedConstraints};
use crate::storage::codec::node_codec;
use std::collections::HashSet;

#[cfg(test)]
thread_local! {
    pub(super) static VISIBILITY_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn key_values<'a>(key: &[String], properties: &'a Properties) -> Option<Vec<&'a Property>> {
    key.iter().map(|name| properties.get(name)).collect()
}

fn composite_violation(label: &str, key: &[String], values: &[&Property]) -> Error {
    Error::ConstraintViolation {
        label: label.to_owned(),
        prop: key.join(", "),
        value: format!("{values:?}"),
    }
}

fn node_claim(label: &str, key: &[String], values: &[&Property]) -> ConstraintKey {
    ConstraintKey::Node {
        label: label.to_owned(),
        properties: key.to_vec(),
        values: values
            .iter()
            .map(|&value| PropertyValueKey::from(value))
            .collect(),
    }
}

fn edge_claim(label: &str, source: NodeId, target: NodeId) -> ConstraintKey {
    ConstraintKey::Edge {
        label: label.to_owned(),
        source,
        target,
    }
}

impl Graph {
    pub(super) fn edge_constraint_violation(label: &str, source: NodeId, target: NodeId) -> Error {
        Error::ConstraintViolation {
            label: label.to_owned(),
            prop: "source, target".into(),
            value: format!("({source}, {target})"),
        }
    }

    pub(super) fn validate_edge_update(current: &crate::Edge, edge: &crate::Edge) -> Result<()> {
        if current.id() != edge.id()
            || current.source() != edge.source()
            || current.target() != edge.target()
        {
            return Err(Error::InvalidEntityUpdate(
                "edge ID and endpoints must match the update target",
            ));
        }
        Ok(())
    }

    /// Makes insertions of an existing directed `(source, label, target)`
    /// return the existing edge ID. File-backed graphs persist the declaration
    /// before returning.
    ///
    /// # Errors
    /// Returns [`Error::ConstraintViolation`] if the type already has parallel edges,
    /// [`Error::ConstraintActivationPending`] if file-backed data cannot be
    /// synchronized yet, or a storage error if the declaration could not be
    /// saved. A publication error can leave the rule active in memory. Calling
    /// this method again retries persistence.
    pub fn declare_unique_edge_type(&mut self, label: &str) -> Result<()> {
        if self.extended_constraints.has_unique_edge_type(label) {
            return self.retry_constraint_persistence();
        }
        let mut pairs = HashSet::new();
        for id in self.edges_by_label(label) {
            match self.edge(id) {
                Ok(edge) if edge.label() == label => {
                    if !pairs.insert((edge.source(), edge.target())) {
                        return Err(Self::edge_constraint_violation(
                            label,
                            edge.source(),
                            edge.target(),
                        ));
                    }
                }
                Ok(_) | Err(Error::EdgeNotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let mut catalog = self.extended_constraints.clone();
        catalog.unique_edge_types.insert(label.to_owned());
        self.install_constraints(catalog)
    }

    /// Declares a unique combination of properties for nodes with `label`.
    /// Only nodes with every listed property participate. Property order is
    /// immaterial. File-backed graphs persist the declaration before returning.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCompositeKey`] for fewer than two distinct
    /// properties or repeated properties, [`Error::ConstraintViolation`] for
    /// existing duplicates, or the activation and storage errors documented for
    /// [`Self::declare_unique_edge_type`]. Calling again retries persistence.
    pub fn declare_composite_node_key(&mut self, label: &str, properties: &[&str]) -> Result<()> {
        let mut key: Vec<String> = properties.iter().map(|name| (*name).to_owned()).collect();
        key.sort_unstable();
        if key.len() < 2 || key.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(Error::InvalidCompositeKey);
        }
        if self
            .extended_constraints
            .composite_keys
            .get(label)
            .is_some_and(|keys| keys.contains(&key))
        {
            return self.retry_constraint_persistence();
        }
        let mut seen = HashSet::new();
        for id in self.nodes_by_label(label) {
            let node = match self.node(id) {
                Ok(node) if node.label() == label => node,
                Ok(_) | Err(Error::NodeNotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            if let Some(values) = key_values(&key, node.properties())
                && !seen.insert(
                    values
                        .iter()
                        .map(|&value| PropertyValueKey::from(value))
                        .collect::<Vec<_>>(),
                )
            {
                return Err(composite_violation(label, &key, &values));
            }
        }
        let mut catalog = self.extended_constraints.clone();
        catalog
            .composite_keys
            .entry(label.to_owned())
            .or_default()
            .insert(key);
        self.install_constraints(catalog)
    }

    fn install_constraints(&mut self, constraints: ExtendedConstraints) -> Result<()> {
        if self.storage.persistent_schema() {
            if self.batch_depth != 0 {
                return Err(Error::ConstraintActivationPending("write batch is open"));
            }
            if self.mvcc_enabled() {
                self.vacuum_once()?;
                if self
                    .delta_table
                    .as_ref()
                    .is_some_and(crate::mvcc::DeltaTable::has_committed_versions)
                {
                    return Err(Error::ConstraintActivationPending(
                        "committed versions are pinned by an active transaction",
                    ));
                }
            }
            self.flush_adj_pending()?;
            self.storage.meta_mut().strings_write_offset = self.string_heap.write_offset();
            self.storage.sync_schema_dependencies()?;
            let labels =
                super::index_codec::serialize(&self.node_label_index, &self.edge_label_index)?;
            self.storage.write_index_bytes(&labels)?;
        }

        let bytes =
            crate::schema::codec::serialize_with_constraints(&self.schema_catalog, &constraints)?;
        // A filesystem error can occur after rename. Keep the candidate active
        // in memory so later writes satisfy every catalog recovery may observe.
        self.extended_constraints = constraints;
        self.seed_constraint_claims();
        self.schema_write_pending = true;
        self.storage.write_extended_schema_bytes(&bytes)?;
        self.schema_write_pending = false;
        Ok(())
    }

    fn seed_constraint_claims(&self) {
        let (Some(registry), Some(table)) = (&self.txn_registry, &self.delta_table) else {
            return;
        };
        for (txn, writes) in registry.tracked_writes() {
            let mut seen = HashSet::new();
            for entity in writes.into_iter().filter(|&entity| seen.insert(entity)) {
                if let Some(delta) = table.newest_delta_of_txn(entity, txn) {
                    registry.update_constraint_claims(
                        txn,
                        entity,
                        Vec::new(),
                        self.constraint_keys(delta.new_state()),
                    );
                }
            }
        }
    }

    pub(super) fn constraint_keys(&self, snapshot: Option<&EntitySnapshot>) -> Vec<ConstraintKey> {
        match snapshot {
            Some(EntitySnapshot::Edge(edge))
                if self.extended_constraints.has_unique_edge_type(edge.label()) =>
            {
                vec![edge_claim(edge.label(), edge.source(), edge.target())]
            }
            Some(EntitySnapshot::Node(node)) => self
                .extended_constraints
                .composite_keys
                .get(node.label())
                .into_iter()
                .flatten()
                .filter_map(|key| {
                    key_values(key, node.properties())
                        .map(|values| node_claim(node.label(), key, &values))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn retry_constraint_persistence(&mut self) -> Result<()> {
        if self.schema_write_pending {
            self.persist_schema()?;
        }
        Ok(())
    }

    pub(super) fn committed_unique_edge(
        &self,
        label: &str,
        source: NodeId,
        target: NodeId,
        skip: impl Fn(EdgeId) -> bool,
    ) -> Result<Option<EdgeId>> {
        self.find_unique_edge(label, source, target, None, skip)
    }

    fn find_unique_edge(
        &self,
        label: &str,
        source: NodeId,
        target: NodeId,
        txn: Option<u64>,
        skip: impl Fn(EdgeId) -> bool,
    ) -> Result<Option<EdgeId>> {
        let hash = node_codec::label_hash(label);
        let committed = self
            .edge_pair_index
            .get(&(source.0, target.0, hash))
            .into_iter()
            .flatten()
            .copied()
            .map(EdgeId);
        let pending = self
            .pending_claims(txn, || edge_claim(label, source, target))?
            .into_iter()
            .filter_map(|entity| match entity {
                EntityKey::Edge(id) => Some(id),
                EntityKey::Node(_) => None,
            });
        for id in committed.chain(pending).filter(|&id| !skip(id)) {
            match txn.map_or_else(|| self.edge(id), |txn| self.edge_in_txn(txn, id)) {
                Ok(edge)
                    if edge.label() == label
                        && edge.source() == source
                        && edge.target() == target =>
                {
                    return Ok(Some(id));
                }
                Ok(_) | Err(Error::EdgeNotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn pending_claims(
        &self,
        txn: Option<u64>,
        key: impl FnOnce() -> ConstraintKey,
    ) -> Result<Vec<EntityKey>> {
        let Some(txn) = txn else {
            return Ok(Vec::new());
        };
        let registry = self.txn_registry.as_ref().ok_or(Error::MvccNotEnabled)?;
        Ok(registry.constraint_claims(txn, &key()))
    }

    pub(super) fn unique_edge_in_txn(
        &self,
        txn: u64,
        label: &str,
        source: NodeId,
        target: NodeId,
        exclude: Option<EdgeId>,
    ) -> Result<Option<EdgeId>> {
        self.find_unique_edge(label, source, target, Some(txn), |id| Some(id) == exclude)
    }

    pub(super) fn check_composite_write(
        &self,
        label: &str,
        properties: &Properties,
        exclude: Option<NodeId>,
        txn: Option<u64>,
    ) -> Result<()> {
        let Some(keys) = self.extended_constraints.composite_keys.get(label) else {
            return Ok(());
        };
        for key in keys {
            let Some(values) = key_values(key, properties) else {
                continue;
            };
            let committed = self.committed_key_candidates(label, key, &values);
            let pending = self
                .pending_claims(txn, || node_claim(label, key, &values))?
                .into_iter()
                .filter_map(|entity| match entity {
                    EntityKey::Node(id) => Some(id),
                    EntityKey::Edge(_) => None,
                });
            for id in committed.chain(pending).filter(|&id| Some(id) != exclude) {
                if self.node_matches_key(id, label, key, &values, txn)? {
                    return Err(composite_violation(label, key, &values));
                }
            }
        }
        Ok(())
    }

    fn committed_key_candidates<'a>(
        &'a self,
        label: &str,
        key: &[String],
        values: &[&Property],
    ) -> impl Iterator<Item = NodeId> + 'a {
        key.iter()
            .zip(values)
            .map(|(property, value)| self.node_property_index.lookup_set(label, property, value))
            .min_by_key(|ids| ids.map_or(0, HashSet::len))
            .flatten()
            .into_iter()
            .flatten()
            .copied()
            .map(NodeId)
    }

    fn node_matches_key(
        &self,
        id: NodeId,
        label: &str,
        key: &[String],
        values: &[&Property],
        txn: Option<u64>,
    ) -> Result<bool> {
        let node = match txn.map_or_else(|| self.node(id), |txn| self.node_in_txn(txn, id)) {
            Ok(node) => node,
            Err(Error::NodeNotFound(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        Ok(node.label() == label
            && key.iter().zip(values).all(|(name, value)| {
                node.properties()
                    .get(name)
                    .is_some_and(|actual| crate::index::property_values_equal(actual, value))
            }))
    }

    pub(super) fn validate_extended_constraints(
        &self,
        writes: &[(EntityKey, Delta)],
    ) -> Result<()> {
        if self.extended_constraints.is_empty() {
            return Ok(());
        }
        let changed: HashSet<_> = writes.iter().map(|(entity, _)| *entity).collect();
        let mut pairs = HashSet::new();
        let mut composite_keys = HashSet::new();
        for (_, delta) in writes {
            match delta.new_state() {
                Some(EntitySnapshot::Edge(edge))
                    if self.extended_constraints.has_unique_edge_type(edge.label()) =>
                {
                    let (label, source, target) = (edge.label(), edge.source(), edge.target());
                    if !pairs.insert((label, source, target))
                        || self
                            .committed_unique_edge(label, source, target, |id| {
                                changed.contains(&EntityKey::Edge(id))
                            })?
                            .is_some()
                    {
                        return Err(Error::WriteConflict);
                    }
                }
                Some(EntitySnapshot::Node(node)) => {
                    let label = node.label();
                    let Some(keys) = self.extended_constraints.composite_keys.get(label) else {
                        continue;
                    };
                    for key in keys {
                        let Some(values) = key_values(key, node.properties()) else {
                            continue;
                        };
                        let proposed = values
                            .iter()
                            .map(|&value| PropertyValueKey::from(value))
                            .collect::<Vec<_>>();
                        if !composite_keys.insert((label, key, proposed)) {
                            return Err(composite_violation(label, key, &values));
                        }
                        for id in self.committed_key_candidates(label, key, &values) {
                            if !changed.contains(&EntityKey::Node(id))
                                && self.node_matches_key(id, label, key, &values, None)?
                            {
                                return Err(composite_violation(label, key, &values));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::file::test_faults::{Point, arm};
    use crate::{GraphConfig, props};

    #[test]
    fn interrupted_activation_preserves_an_enforced_catalog_after_publication() {
        for (stage, published) in [
            (Point::BeforeSchemaMetaRename, false),
            (Point::AfterSchemaMetaRename, true),
            (Point::AfterSchemaRename, true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let config = GraphConfig::default();
            let mut graph = Graph::open(dir.path(), &config).unwrap();
            graph
                .schema_catalog_mut()
                .add_unique_constraint("Person", "id");
            graph.persist_schema().unwrap();
            let properties = props! { "org" => "A", "code" => "site" };
            graph.add_node("Role", properties.clone()).unwrap();
            arm(stage);
            assert!(matches!(
                graph.declare_composite_node_key("Role", &["org", "code"]),
                Err(Error::Io(_))
            ));
            assert!(matches!(
                graph.add_node("Role", properties.clone()),
                Err(Error::ConstraintViolation { .. })
            ));
            drop(graph);

            let mut reopened = Graph::open(dir.path(), &config).unwrap();
            assert!(
                reopened
                    .schema_catalog()
                    .has_unique_constraint("Person", "id")
            );
            assert_eq!(
                reopened.storage.meta().requires_extended_schema(),
                published
            );
            if published {
                assert!(matches!(
                    reopened.add_node("Role", properties),
                    Err(Error::ConstraintViolation { .. })
                ));
                assert!(!dir.path().join("schema.bin.pending").exists());
            } else {
                reopened
                    .declare_composite_node_key("Role", &["org", "code"])
                    .unwrap();
                assert!(matches!(
                    reopened.add_node("Role", properties),
                    Err(Error::ConstraintViolation { .. })
                ));
            }
        }
    }

    #[test]
    fn interrupted_activation_retries_after_open_batch_closes() {
        let dir = tempfile::tempdir().unwrap();
        let config = GraphConfig::default();
        let mut graph = Graph::open(dir.path(), &config).unwrap();
        arm(Point::BeforeSchemaMetaRename);
        assert!(matches!(
            graph.declare_unique_edge_type("REL"),
            Err(Error::Io(_))
        ));
        graph.begin_batch();
        assert!(matches!(
            graph.declare_unique_edge_type("REL"),
            Err(Error::ConstraintActivationPending(_))
        ));
        graph.end_batch().unwrap();
        graph.declare_unique_edge_type("REL").unwrap();
        drop(graph);
        let reopened = Graph::open(dir.path(), &config).unwrap();
        assert!(reopened.extended_constraints.has_unique_edge_type("REL"));
    }

    #[test]
    fn overlay_limits_candidate_lookup_to_the_claimed_pair_or_key() {
        let mut graph = Graph::new();
        graph.enable_mvcc();
        let src = graph.add_node("Source", Properties::new()).unwrap();
        let txn = graph.begin_txn().unwrap();
        for code in 0..128_i64 {
            let node = graph
                .add_node_in_txn(txn, "Role", props! { "org" => "A", "code" => code })
                .unwrap();
            graph
                .add_edge_in_txn(txn, "REL", src, node, Properties::new())
                .unwrap();
        }
        graph.declare_unique_edge_type("REL").unwrap();
        graph
            .declare_composite_node_key("Role", &["org", "code"])
            .unwrap();

        let target = *graph
            .nodes_by_label_in_txn(txn, "Role")
            .unwrap()
            .last()
            .unwrap();
        let initial = graph.node_in_txn(txn, target).unwrap();
        let edge_claims = graph
            .pending_claims(Some(txn), || edge_claim("REL", src, target))
            .unwrap();
        assert_eq!(edge_claims.len(), 1);
        VISIBILITY_READS.set(0);
        let edge = graph
            .add_edge_in_txn(txn, "REL", src, target, Properties::new())
            .unwrap();
        assert_eq!(edge_claims, vec![EntityKey::Edge(edge)]);
        assert_eq!(
            VISIBILITY_READS.get(),
            3,
            "two endpoints and one pair candidate"
        );
        VISIBILITY_READS.set(0);
        assert!(matches!(
            graph.add_node_in_txn(txn, "Role", initial.properties().clone()),
            Err(Error::ConstraintViolation { .. })
        ));
        assert_eq!(VISIBILITY_READS.get(), 1, "one composite key candidate");
        let mut updated = initial.clone();
        *updated.properties_mut() = props! { "org" => "B", "code" => 0_i64 };
        graph.update_node_in_txn(txn, target, &updated).unwrap();
        graph
            .add_node_in_txn(txn, "Role", initial.properties().clone())
            .unwrap();
        graph.remove_edge_in_txn(txn, edge).unwrap();
        assert!(
            graph
                .pending_claims(Some(txn), || edge_claim("REL", src, target))
                .unwrap()
                .is_empty()
        );
        graph.commit_txn(txn).unwrap();
    }
}
