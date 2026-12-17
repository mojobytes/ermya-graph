//! Extension contract for indexes owned by external crates.

use std::collections::HashMap;

use crate::{Edge, EdgeId, Error, Node, NodeId, Result};

/// A graph entity identifier. The kind prevents node and edge IDs colliding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IndexEntityId {
    Node(NodeId),
    Edge(EdgeId),
}

/// A borrowed entity supplied to a secondary index.
#[derive(Clone, Copy)]
pub enum IndexEntity<'a> {
    Node(&'a Node),
    Edge(&'a Edge),
}

impl IndexEntity<'_> {
    #[must_use]
    pub const fn id(self) -> IndexEntityId {
        match self {
            Self::Node(node) => IndexEntityId::Node(node.id()),
            Self::Edge(edge) => IndexEntityId::Edge(edge.id()),
        }
    }
}

/// A named index over graph entities. Implementations own their key format.
///
/// `keys(entity)` must use the same key encoding as `apply` and `lookup`. It
/// evaluates the supplied entity even when that is an older transaction
/// snapshot. Transaction lookups scan their visible snapshot, so their cost is
/// O(visible entities).
///
/// `apply` may fail after modifying its own state. The graph then marks that
/// index unavailable and rejects lookups, while the graph mutation remains
/// committed. Registration rebuilds the supplied instance before publishing
/// it; on failure the instance is dropped. A fresh instance must be registered
/// on every reopen, which prevents queries from seeing an index left stale by
/// a crash.
pub trait SecondaryIndex: Send + Sync {
    fn name(&self) -> &str;
    /// Clears state before a rebuild.
    ///
    /// # Errors
    ///
    /// Returns an implementation error if clearing fails.
    fn clear(&mut self) -> Result<()>;
    /// Applies a committed entity change. Either argument may be absent.
    ///
    /// # Errors
    ///
    /// Returns an implementation error; the engine then disables this index.
    fn apply(
        &mut self,
        before: Option<IndexEntity<'_>>,
        after: Option<IndexEntity<'_>>,
    ) -> Result<()>;
    /// Finds entities under an opaque key owned by this implementation.
    ///
    /// # Errors
    ///
    /// Returns an implementation error if lookup fails.
    fn lookup(&self, key: &[u8]) -> Result<Vec<IndexEntityId>>;
    /// Returns the keys this entity contributes. Transaction lookups use this
    /// over their snapshot, including their own uncommitted writes.
    ///
    /// # Errors
    ///
    /// Returns an implementation error if key extraction fails.
    fn keys(&self, entity: IndexEntity<'_>) -> Result<Vec<Vec<u8>>>;
}

struct RegisteredIndex {
    index: Box<dyn SecondaryIndex>,
    /// An apply failure may have modified an index partially. Queries fail
    /// closed until a successful rebuild or a new registration after reopen.
    invalid_reason: Option<String>,
}

/// Owns index instances and their validity state for one graph.
#[derive(Default)]
pub struct SecondaryIndexes {
    entries: HashMap<String, RegisteredIndex>,
}

impl SecondaryIndexes {
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert(&mut self, name: String, index: Box<dyn SecondaryIndex>) {
        self.entries.insert(
            name,
            RegisteredIndex {
                index,
                invalid_reason: None,
            },
        );
    }

    pub fn get(&self, name: &str) -> Result<&dyn SecondaryIndex> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| Error::SecondaryIndex(format!("index not registered: {name}")))?;
        if let Some(reason) = &entry.invalid_reason {
            return Err(Error::SecondaryIndex(format!(
                "index {name} unavailable: {reason}"
            )));
        }
        Ok(entry.index.as_ref())
    }

    pub fn lookup(&self, name: &str, key: &[u8]) -> Result<Vec<IndexEntityId>> {
        self.get(name)?.lookup(key)
    }

    pub fn apply(&mut self, before: Option<IndexEntity<'_>>, after: Option<IndexEntity<'_>>) {
        for entry in self.entries.values_mut() {
            if entry.invalid_reason.is_none()
                && let Err(error) = entry.index.apply(before, after)
            {
                entry.invalid_reason = Some(error.to_string());
            }
        }
    }

    pub fn invalidate_all(&mut self, reason: &str) {
        for entry in self.entries.values_mut() {
            entry.invalid_reason = Some(reason.to_owned());
        }
    }
}
