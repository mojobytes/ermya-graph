//! External example of an index over ordinary graph properties.

use std::collections::{BTreeMap, BTreeSet};

use ermya_graph::{IndexEntity, IndexEntityId, Result, SecondaryIndex};

#[derive(Default)]
pub struct NameIndex {
    entries: BTreeMap<Vec<u8>, BTreeSet<IndexEntityId>>,
}

impl NameIndex {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(entity: IndexEntity<'_>) -> Option<Vec<u8>> {
        let properties = match entity {
            IndexEntity::Node(node) => node.properties(),
            IndexEntity::Edge(edge) => edge.properties(),
        };
        properties
            .get("name")
            .and_then(|value| value.as_str())
            .map(|value| value.as_bytes().to_vec())
    }
}

impl SecondaryIndex for NameIndex {
    fn name(&self) -> &str {
        "example.name"
    }

    fn clear(&mut self) -> Result<()> {
        self.entries.clear();
        Ok(())
    }

    fn apply(
        &mut self,
        before: Option<IndexEntity<'_>>,
        after: Option<IndexEntity<'_>>,
    ) -> Result<()> {
        if let Some(entity) = before
            && let Some(key) = Self::key(entity)
            && let Some(ids) = self.entries.get_mut(&key)
        {
            ids.remove(&entity.id());
            if ids.is_empty() {
                self.entries.remove(&key);
            }
        }
        if let Some(entity) = after
            && let Some(key) = Self::key(entity)
        {
            self.entries.entry(key).or_default().insert(entity.id());
        }
        Ok(())
    }

    fn lookup(&self, key: &[u8]) -> Result<Vec<IndexEntityId>> {
        Ok(self
            .entries
            .get(key)
            .map(|ids| ids.iter().copied().collect())
            .unwrap_or_default())
    }

    fn keys(&self, entity: IndexEntity<'_>) -> Result<Vec<Vec<u8>>> {
        Ok(Self::key(entity).into_iter().collect())
    }
}
