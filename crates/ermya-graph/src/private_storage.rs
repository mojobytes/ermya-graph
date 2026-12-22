//! Private, per-graph key/value state for trusted extension code.
//!
//! Keys and values never enter the node or edge stores. Protocol clients only
//! receive `GraphAccess`, which has no private-storage methods.

use std::collections::{BTreeMap, BTreeSet, HashMap, btree_map::Entry};
use std::sync::Arc;

use crate::{Error, Result};

const MAX_KEY_BYTES: usize = 1024;
const MAX_VALUE_BYTES: usize = 1024 * 1024;
const MAGIC: &[u8; 5] = b"EPKV1";

type PrivateKey = (String, Vec<u8>);
type Pending = BTreeMap<PrivateKey, Option<Vec<u8>>>;

/// A capability issued to one trusted extension for one graph instance.
/// Reopening a graph requires registering its namespace again.
#[derive(Clone)]
pub struct PrivateNamespace {
    name: String,
    seal: Arc<()>,
}

impl PrivateNamespace {
    /// Stable name stored with each private record.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

#[derive(Clone)]
struct Version {
    ts: u64,
    value: Option<Vec<u8>>,
}

/// A graph's committed and pending private records. The oldest version still
/// visible to an active snapshot is retained until that snapshot ends.
#[derive(Default)]
pub struct PrivateStore {
    owners: HashMap<String, Arc<()>>,
    committed: BTreeMap<PrivateKey, Vec<Version>>,
    pending: HashMap<u64, Pending>,
    used: bool,
    gc_candidates: BTreeSet<PrivateKey>,
    // The minimum timestamp of the second version among the candidates.
    first_prunable_successor: Option<u64>,
    #[cfg(test)]
    gc_visited_keys: usize,
}

impl PrivateStore {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < MAGIC.len() + 8 || &bytes[..MAGIC.len()] != MAGIC {
            return Err(Error::PrivateStorage(
                "invalid private storage header".into(),
            ));
        }
        let payload_len = bytes.len() - 4;
        let actual = crc32fast::hash(&bytes[..payload_len]);
        let expected = u32::from_le_bytes(bytes[payload_len..].try_into().unwrap());
        if actual != expected {
            return Err(Error::PrivateStorage(
                "private storage checksum mismatch".into(),
            ));
        }
        let mut cursor = MAGIC.len();
        let count = read_u32(bytes, &mut cursor, payload_len)?;
        let mut store = Self::default();
        for _ in 0..count {
            let name_len = usize::from(read_u16(bytes, &mut cursor, payload_len)?);
            let key_len = usize::from(read_u16(bytes, &mut cursor, payload_len)?);
            let value_len = usize::try_from(read_u32(bytes, &mut cursor, payload_len)?).unwrap();
            if name_len == 0
                || name_len > 63
                || key_len == 0
                || key_len > MAX_KEY_BYTES
                || value_len > MAX_VALUE_BYTES
            {
                return Err(Error::PrivateStorage(
                    "invalid private record length".into(),
                ));
            }
            let name = std::str::from_utf8(take(bytes, &mut cursor, name_len, payload_len)?)
                .map_err(|_| Error::PrivateStorage("invalid private namespace encoding".into()))?
                .to_owned();
            if !valid_namespace(&name) {
                return Err(Error::PrivateStorage("invalid private namespace".into()));
            }
            let key = take(bytes, &mut cursor, key_len, payload_len)?.to_vec();
            let value = take(bytes, &mut cursor, value_len, payload_len)?.to_vec();
            if store
                .committed
                .insert(
                    (name, key),
                    vec![Version {
                        ts: 0,
                        value: Some(value),
                    }],
                )
                .is_some()
            {
                return Err(Error::PrivateStorage("duplicate private record".into()));
            }
        }
        if cursor != payload_len {
            return Err(Error::PrivateStorage(
                "trailing private storage bytes".into(),
            ));
        }
        store.used = true;
        Ok(store)
    }

    pub(crate) const fn was_used(&self) -> bool {
        self.used
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        let count = u32::try_from(
            self.committed
                .values()
                .filter(|versions| versions.last().is_some_and(|v| v.value.is_some()))
                .count(),
        )
        .map_err(|_| Error::PrivateStorage("too many private records".into()))?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&count.to_le_bytes());
        for ((name, key), versions) in &self.committed {
            let Some(value) = versions.last().and_then(|v| v.value.as_ref()) else {
                continue;
            };
            bytes.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            bytes.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
            bytes.extend_from_slice(&u32::try_from(value.len()).unwrap().to_le_bytes());
            bytes.extend_from_slice(name.as_bytes());
            bytes.extend_from_slice(key);
            bytes.extend_from_slice(value);
        }
        let checksum = crc32fast::hash(&bytes);
        bytes.extend_from_slice(&checksum.to_le_bytes());
        Ok(bytes)
    }

    pub(crate) fn apply_recovered(
        &mut self,
        name: String,
        key: Vec<u8>,
        value: Option<Vec<u8>>,
    ) -> Result<()> {
        if !valid_namespace(&name)
            || key.is_empty()
            || key.len() > MAX_KEY_BYTES
            || value.as_ref().is_some_and(|v| v.len() > MAX_VALUE_BYTES)
        {
            return Err(Error::PrivateStorage("invalid private WAL record".into()));
        }
        let entry = (name, key);
        self.used = true;
        match value {
            Some(value) => {
                self.committed.insert(
                    entry,
                    vec![Version {
                        ts: 0,
                        value: Some(value),
                    }],
                );
            }
            None => {
                self.committed.remove(&entry);
            }
        }
        Ok(())
    }

    pub(crate) fn register(&mut self, name: &str) -> Result<PrivateNamespace> {
        if !valid_namespace(name) {
            return Err(Error::PrivateStorage("invalid namespace name".into()));
        }
        if self.owners.contains_key(name) {
            return Err(Error::PrivateStorage(format!(
                "namespace already registered: {name}"
            )));
        }
        let seal = Arc::new(());
        self.owners.insert(name.to_owned(), Arc::clone(&seal));
        Ok(PrivateNamespace {
            name: name.to_owned(),
            seal,
        })
    }

    fn checked_key(&self, owner: &PrivateNamespace, key: &[u8]) -> Result<PrivateKey> {
        if !self
            .owners
            .get(&owner.name)
            .is_some_and(|seal| Arc::ptr_eq(seal, &owner.seal))
        {
            return Err(Error::PrivateStorage(
                "namespace capability does not belong to this graph".into(),
            ));
        }
        if key.is_empty() || key.len() > MAX_KEY_BYTES {
            return Err(Error::PrivateStorage(
                "private key length must be 1..=1024 bytes".into(),
            ));
        }
        Ok((owner.name.clone(), key.to_vec()))
    }

    pub(crate) fn get(&self, owner: &PrivateNamespace, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let key = self.checked_key(owner, key)?;
        Ok(self
            .committed
            .get(&key)
            .and_then(|versions| versions.last())
            .and_then(|v| v.value.clone()))
    }

    pub(crate) fn get_in_txn(
        &self,
        txn: u64,
        start_ts: u64,
        owner: &PrivateNamespace,
        key: &[u8],
    ) -> Result<Option<Vec<u8>>> {
        let key = self.checked_key(owner, key)?;
        if let Some(value) = self.pending.get(&txn).and_then(|writes| writes.get(&key)) {
            return Ok(value.clone());
        }
        Ok(self
            .committed
            .get(&key)
            .and_then(|versions| versions.iter().rev().find(|v| v.ts < start_ts))
            .and_then(|v| v.value.clone()))
    }

    pub(crate) fn put(
        &mut self,
        txn: u64,
        owner: &PrivateNamespace,
        key: &[u8],
        value: &[u8],
    ) -> Result<()> {
        let key = self.checked_key(owner, key)?;
        if value.len() > MAX_VALUE_BYTES {
            return Err(Error::PrivateStorage("private value exceeds 1 MiB".into()));
        }
        self.pending
            .entry(txn)
            .or_default()
            .insert(key, Some(value.to_vec()));
        Ok(())
    }

    pub(crate) fn delete(&mut self, txn: u64, owner: &PrivateNamespace, key: &[u8]) -> Result<()> {
        let key = self.checked_key(owner, key)?;
        self.pending.entry(txn).or_default().insert(key, None);
        Ok(())
    }

    pub(crate) fn writes(
        &self,
        txn: u64,
        start_ts: u64,
    ) -> Result<Vec<(PrivateKey, Option<Vec<u8>>)>> {
        let Some(pending) = self.pending.get(&txn) else {
            return Ok(Vec::new());
        };
        for key in pending.keys() {
            if self
                .committed
                .get(key)
                .and_then(|versions| versions.last())
                .is_some_and(|v| v.ts > start_ts)
            {
                return Err(Error::WriteConflict);
            }
        }
        Ok(pending
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect())
    }

    pub(crate) fn commit(&mut self, txn: u64, commit_ts: u64) {
        if let Some(pending) = self.pending.remove(&txn) {
            self.used |= !pending.is_empty();
            for (key, value) in pending {
                let entry = self.committed.entry(key);
                let needs_candidate = match &entry {
                    Entry::Vacant(_) => value.is_none(),
                    Entry::Occupied(entry) if entry.get().len() == 1 => {
                        self.first_prunable_successor = Some(
                            self.first_prunable_successor
                                .map_or(commit_ts, |ts| ts.min(commit_ts)),
                        );
                        // A sole tombstone is already in the candidate set.
                        entry.get()[0].value.is_some()
                    }
                    Entry::Occupied(_) => false,
                };
                if needs_candidate {
                    self.gc_candidates.insert(entry.key().clone());
                }
                entry.or_default().push(Version {
                    ts: commit_ts,
                    value,
                });
            }
        }
    }

    pub(crate) fn rollback(&mut self, txn: u64) {
        self.pending.remove(&txn);
    }

    #[cfg(test)]
    pub(crate) const fn gc_visited_keys(&self) -> usize {
        self.gc_visited_keys
    }

    pub(crate) fn gc(&mut self, oldest_snapshot: Option<u64>) {
        let has_work = match oldest_snapshot {
            Some(oldest) => self.first_prunable_successor.is_some_and(|ts| ts < oldest),
            None => !self.gc_candidates.is_empty(),
        };
        if !has_work {
            return;
        }
        #[cfg(test)]
        let visited = &mut self.gc_visited_keys;
        self.first_prunable_successor = None;
        if let Some(oldest) = oldest_snapshot {
            self.gc_candidates.retain(|key| {
                #[cfg(test)]
                {
                    *visited += 1;
                }
                let versions = self
                    .committed
                    .get_mut(key)
                    .expect("GC candidate has committed versions");
                let keep_from = versions
                    .partition_point(|version| version.ts < oldest)
                    .saturating_sub(1);
                versions.drain(..keep_from);
                if let Some(successor) = versions.get(1) {
                    self.first_prunable_successor = Some(
                        self.first_prunable_successor
                            .map_or(successor.ts, |ts| ts.min(successor.ts)),
                    );
                    true
                } else {
                    versions
                        .last()
                        .is_some_and(|version| version.value.is_none())
                }
            });
        } else {
            for key in std::mem::take(&mut self.gc_candidates) {
                #[cfg(test)]
                {
                    *visited += 1;
                }
                let Entry::Occupied(mut entry) = self.committed.entry(key) else {
                    unreachable!("GC candidate has committed versions");
                };
                let versions = entry.get_mut();
                if versions
                    .last()
                    .is_none_or(|version| version.value.is_none())
                {
                    entry.remove();
                } else {
                    let keep_from = versions.len() - 1;
                    versions.drain(..keep_from);
                }
            }
        }
    }
}

fn valid_namespace(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name.as_bytes()[0].is_ascii_alphabetic()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn take<'a>(bytes: &'a [u8], cursor: &mut usize, len: usize, limit: usize) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .filter(|end| *end <= limit)
        .ok_or_else(|| Error::PrivateStorage("truncated private storage".into()))?;
    let result = &bytes[*cursor..end];
    *cursor = end;
    Ok(result)
}

fn read_u16(bytes: &[u8], cursor: &mut usize, limit: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        take(bytes, cursor, 2, limit)?.try_into().unwrap(),
    ))
}

fn read_u32(bytes: &[u8], cursor: &mut usize, limit: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        take(bytes, cursor, 4, limit)?.try_into().unwrap(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{Error, PrivateNamespace, PrivateStore};

    fn store_with_history() -> (PrivateStore, PrivateNamespace) {
        let mut store = PrivateStore::default();
        let owner = store.register("example.catalog").unwrap();
        store.put(1, &owner, b"live", b"first").unwrap();
        store.put(1, &owner, b"removed", b"original").unwrap();
        store.commit(1, 10);
        store.put(2, &owner, b"live", b"second").unwrap();
        store.commit(2, 20);
        store.put(3, &owner, b"live", b"latest").unwrap();
        store.delete(3, &owner, b"removed").unwrap();
        store.commit(3, 40);
        (store, owner)
    }

    #[test]
    fn gc_without_snapshots_compacts_and_removes_in_one_pass() {
        let (mut store, owner) = store_with_history();
        let live_key = store.checked_key(&owner, b"live").unwrap();
        let removed_key = store.checked_key(&owner, b"removed").unwrap();
        let key_count = store.committed.len();

        store.gc(None);

        assert_eq!(store.committed[&live_key].len(), 1);
        assert_eq!(
            store.get(&owner, b"live").unwrap(),
            Some(b"latest".to_vec())
        );
        assert!(!store.committed.contains_key(&removed_key));
        assert_eq!(store.gc_visited_keys, key_count);
    }

    #[test]
    fn gc_with_snapshot_retains_visible_versions_and_delete_conflict() {
        let (mut store, owner) = store_with_history();
        let live_key = store.checked_key(&owner, b"live").unwrap();
        let removed_key = store.checked_key(&owner, b"removed").unwrap();
        let key_count = store.committed.len();

        store.gc(Some(30));

        assert_eq!(store.committed[&live_key].len(), 2);
        assert_eq!(store.committed[&removed_key].len(), 2);
        assert_eq!(
            store.get_in_txn(4, 30, &owner, b"live").unwrap(),
            Some(b"second".to_vec())
        );
        assert_eq!(
            store.get_in_txn(4, 30, &owner, b"removed").unwrap(),
            Some(b"original".to_vec())
        );
        assert_eq!(
            store.get_in_txn(5, 50, &owner, b"live").unwrap(),
            Some(b"latest".to_vec())
        );
        assert_eq!(store.get_in_txn(5, 50, &owner, b"removed").unwrap(), None);
        assert_eq!(store.gc_visited_keys, key_count);

        store.put(4, &owner, b"removed", b"stale write").unwrap();
        assert!(matches!(store.writes(4, 30), Err(Error::WriteConflict)));
    }

    #[test]
    fn gc_skips_until_a_successor_is_visible_to_the_oldest_snapshot() {
        let (mut store, owner) = store_with_history();
        let live_key = store.checked_key(&owner, b"live").unwrap();

        store.gc(Some(15));
        store.gc(Some(20));
        assert_eq!(store.gc_visited_keys(), 0);
        assert_eq!(store.committed[&live_key].len(), 3);

        store.gc(Some(21));
        assert_eq!(store.committed[&live_key].len(), 2);
        let visits = store.gc_visited_keys();
        store.gc(Some(39));
        store.gc(Some(40));
        assert_eq!(store.gc_visited_keys(), visits);

        store.gc(Some(41));
        assert_eq!(store.committed[&live_key].len(), 1);
        let visits = store.gc_visited_keys();
        store.gc(Some(42));
        assert_eq!(store.gc_visited_keys(), visits);

        store.gc(None);
        let removed_key = store.checked_key(&owner, b"removed").unwrap();
        assert!(!store.committed.contains_key(&removed_key));
    }

    #[test]
    fn gc_skips_clean_private_data_loaded_from_snapshot_and_wal() {
        let mut original = PrivateStore::default();
        let owner = original.register("example.catalog").unwrap();
        original.put(1, &owner, b"live", b"snapshot").unwrap();
        original.put(1, &owner, b"removed", b"snapshot").unwrap();
        original.commit(1, 10);
        let mut store = PrivateStore::decode(&original.encode().unwrap()).unwrap();

        store
            .apply_recovered("example.catalog".into(), b"removed".to_vec(), None)
            .unwrap();
        store
            .apply_recovered(
                "example.catalog".into(),
                b"live".to_vec(),
                Some(b"wal".to_vec()),
            )
            .unwrap();
        let owner = store.register("example.catalog").unwrap();
        store.gc(None);

        assert_eq!(store.gc_visited_keys(), 0);
        assert_eq!(store.get(&owner, b"live").unwrap(), Some(b"wal".to_vec()));
        assert_eq!(store.get(&owner, b"removed").unwrap(), None);
    }

    #[test]
    fn gc_visits_only_the_private_key_deleted_by_an_isolated_commit() {
        for key_count in [1_000_u64, 10_000, 100_000] {
            let mut store = PrivateStore::default();
            let owner = store.register("example.catalog").unwrap();
            for key in 0..key_count {
                store.put(1, &owner, &key.to_be_bytes(), b"value").unwrap();
            }
            store.commit(1, 10);
            store.gc(None);

            let key = (key_count / 2).to_be_bytes();
            let removed_key = store.checked_key(&owner, &key).unwrap();
            let visits = store.gc_visited_keys();
            store.delete(2, &owner, &key).unwrap();
            store.commit(2, 20);
            store.gc(None);

            assert!(!store.committed.contains_key(&removed_key));
            assert_eq!(
                store.get(&owner, &0_u64.to_be_bytes()).unwrap(),
                Some(b"value".to_vec())
            );
            assert_eq!(
                store.gc_visited_keys() - visits,
                1,
                "{key_count} private keys"
            );
        }
    }

    #[test]
    fn gc_deduplicates_a_deleted_and_reinserted_key_across_snapshots() {
        let mut store = PrivateStore::default();
        let owner = store.register("example.catalog").unwrap();
        store.put(1, &owner, b"live", b"original").unwrap();
        store.put(1, &owner, b"other", b"untouched").unwrap();
        store.commit(1, 10);
        store.delete(2, &owner, b"live").unwrap();
        store.commit(2, 20);
        store.put(3, &owner, b"live", b"reinserted").unwrap();
        store.commit(3, 30);
        let live_key = store.checked_key(&owner, b"live").unwrap();

        store.gc(Some(15));
        assert_eq!(store.gc_visited_keys(), 0);
        assert_eq!(
            store.get_in_txn(4, 15, &owner, b"live").unwrap(),
            Some(b"original".to_vec())
        );

        store.gc(Some(25));
        assert_eq!(store.gc_visited_keys(), 1);
        assert_eq!(store.get_in_txn(5, 25, &owner, b"live").unwrap(), None);
        store.put(5, &owner, b"live", b"stale write").unwrap();
        assert!(matches!(store.writes(5, 25), Err(Error::WriteConflict)));
        store.rollback(5);

        store.gc(Some(35));
        assert_eq!(store.gc_visited_keys(), 2);
        assert_eq!(store.committed[&live_key].len(), 1);
        assert_eq!(
            store.get(&owner, b"live").unwrap(),
            Some(b"reinserted".to_vec())
        );
        store.gc(None);
        assert_eq!(store.gc_visited_keys(), 2);
    }

    #[test]
    fn gc_keeps_a_delete_of_an_absent_key_until_the_last_snapshot_ends() {
        let mut store = PrivateStore::default();
        let owner = store.register("example.catalog").unwrap();
        store.put(1, &owner, b"other", b"untouched").unwrap();
        store.commit(1, 10);
        store.delete(2, &owner, b"missing").unwrap();
        store.commit(2, 20);
        let removed_key = store.checked_key(&owner, b"missing").unwrap();

        store.gc(Some(15));
        assert_eq!(store.gc_visited_keys(), 0);
        store.put(3, &owner, b"missing", b"stale write").unwrap();
        assert!(matches!(store.writes(3, 15), Err(Error::WriteConflict)));
        store.rollback(3);

        store.gc(None);
        assert!(!store.committed.contains_key(&removed_key));
        assert_eq!(store.gc_visited_keys(), 1);
    }
}
