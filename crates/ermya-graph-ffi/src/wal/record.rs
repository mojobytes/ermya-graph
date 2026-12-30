// SPDX-License-Identifier: MIT

use ermya_graph::WalRecord;

use crate::{
    Status,
    property::{ByteView, utf8},
};

#[repr(C)]
pub struct RecordView {
    lsn: u64,
    transaction: u64,
    entity_id: u64,
    page: u32,
    spare: u32,
    free_count: u32,
    data: ByteView,
    key: ByteView,
    namespace: ByteView,
    kind: u8,
    slot_or_file: u8,
    has_transaction: u8,
    has_data: u8,
}

const WRITE_NODE: u8 = 1;
const WRITE_EDGE: u8 = 2;
const TOMBSTONE_NODE: u8 = 3;
const TOMBSTONE_EDGE: u8 = 4;
const WRITE_ADJ_PAGE: u8 = 5;
const CHECKPOINT: u8 = 6;
const WRITE_STRING_PAGE: u8 = 7;
const WRITE_OVERFLOW_PAGE: u8 = 8;
const BEGIN: u8 = 9;
const COMMIT: u8 = 10;
const ROLLBACK: u8 = 11;
const FREE_LIST: u8 = 12;
const PRIVATE_WRITE: u8 = 13;

impl RecordView {
    fn new(kind: u8, lsn: u64, transaction: Option<u64>) -> Self {
        Self {
            lsn,
            transaction: transaction.unwrap_or_default(),
            entity_id: 0,
            page: 0,
            spare: 0,
            free_count: 0,
            data: ByteView::from_bytes(&[]),
            key: ByteView::from_bytes(&[]),
            namespace: ByteView::from_bytes(&[]),
            kind,
            slot_or_file: 0,
            has_transaction: u8::from(transaction.is_some()),
            has_data: 0,
        }
    }

    pub(super) fn borrow(record: &WalRecord) -> Self {
        let lsn = record.lsn();
        match record {
            WalRecord::WriteNode {
                page_id,
                slot_idx,
                slot,
                txn_id,
                ..
            } => Self::page(WRITE_NODE, lsn, *txn_id, *page_id, *slot_idx, slot.as_ref()),
            WalRecord::WriteEdge {
                page_id,
                slot_idx,
                slot,
                txn_id,
                ..
            } => Self::page(WRITE_EDGE, lsn, *txn_id, *page_id, *slot_idx, slot.as_ref()),
            WalRecord::TombstoneNode {
                node_id, txn_id, ..
            } => Self {
                entity_id: *node_id,
                ..Self::new(TOMBSTONE_NODE, lsn, *txn_id)
            },
            WalRecord::TombstoneEdge {
                edge_id, txn_id, ..
            } => Self {
                entity_id: *edge_id,
                ..Self::new(TOMBSTONE_EDGE, lsn, *txn_id)
            },
            WalRecord::WriteAdjPage {
                page_id,
                data,
                txn_id,
                ..
            } => Self::page(WRITE_ADJ_PAGE, lsn, *txn_id, *page_id, 0, data.as_ref()),
            WalRecord::WriteStringPage {
                page_id,
                data,
                txn_id,
                ..
            } => Self::page(WRITE_STRING_PAGE, lsn, *txn_id, *page_id, 0, data.as_ref()),
            WalRecord::WriteOverflowPage {
                page_id,
                data,
                txn_id,
                ..
            } => Self::page(
                WRITE_OVERFLOW_PAGE,
                lsn,
                *txn_id,
                *page_id,
                0,
                data.as_ref(),
            ),
            WalRecord::Checkpoint { .. } => Self::new(CHECKPOINT, lsn, None),
            WalRecord::Begin { txn_id, .. } => Self::new(BEGIN, lsn, Some(*txn_id)),
            WalRecord::Commit { txn_id, .. } => Self::new(COMMIT, lsn, Some(*txn_id)),
            WalRecord::Rollback { txn_id, .. } => Self::new(ROLLBACK, lsn, Some(*txn_id)),
            WalRecord::FreeListState {
                file_index,
                directory_head,
                spare_page,
                free_count,
                ..
            } => Self {
                slot_or_file: *file_index,
                page: *directory_head,
                spare: *spare_page,
                free_count: *free_count,
                ..Self::new(FREE_LIST, lsn, None)
            },
            WalRecord::PrivateWrite {
                namespace,
                key,
                value,
                txn_id,
                ..
            } => Self {
                namespace: ByteView::from_bytes(namespace.as_bytes()),
                key: ByteView::from_bytes(key),
                data: ByteView::from_bytes(value.as_deref().unwrap_or_default()),
                has_data: u8::from(value.is_some()),
                ..Self::new(PRIVATE_WRITE, lsn, Some(*txn_id))
            },
        }
    }

    fn page(kind: u8, lsn: u64, txn: Option<u64>, page: u32, slot: u8, bytes: &[u8]) -> Self {
        Self {
            page,
            slot_or_file: slot,
            data: ByteView::from_bytes(bytes),
            ..Self::new(kind, lsn, txn)
        }
    }

    /// The caller must guarantee readable nested buffers while decoding.
    pub(super) unsafe fn decode(&self) -> Result<WalRecord, Status> {
        let lsn = self.lsn;
        let txn_id = match self.has_transaction {
            0 => None,
            1 => Some(self.transaction),
            _ => return Err(Status::InvalidArgument),
        };
        let page_id = self.page;
        let slot_idx = self.slot_or_file;
        // SAFETY: The export guarantees readable nested buffers and alignment.
        unsafe {
            Ok(match self.kind {
                WRITE_NODE => WalRecord::WriteNode {
                    lsn,
                    page_id,
                    slot_idx,
                    txn_id,
                    slot: self.fixed_data()?,
                },
                WRITE_EDGE => WalRecord::WriteEdge {
                    lsn,
                    page_id,
                    slot_idx,
                    txn_id,
                    slot: self.fixed_data()?,
                },
                TOMBSTONE_NODE => WalRecord::TombstoneNode {
                    lsn,
                    node_id: self.entity_id,
                    txn_id,
                },
                TOMBSTONE_EDGE => WalRecord::TombstoneEdge {
                    lsn,
                    edge_id: self.entity_id,
                    txn_id,
                },
                WRITE_ADJ_PAGE => WalRecord::WriteAdjPage {
                    lsn,
                    page_id,
                    txn_id,
                    data: self.fixed_data()?,
                },
                WRITE_STRING_PAGE => WalRecord::WriteStringPage {
                    lsn,
                    page_id,
                    txn_id,
                    data: self.fixed_data()?,
                },
                WRITE_OVERFLOW_PAGE => WalRecord::WriteOverflowPage {
                    lsn,
                    page_id,
                    txn_id,
                    data: self.fixed_data()?,
                },
                CHECKPOINT => WalRecord::Checkpoint { lsn },
                BEGIN => WalRecord::Begin {
                    lsn,
                    txn_id: txn_id.ok_or(Status::InvalidArgument)?,
                },
                COMMIT => WalRecord::Commit {
                    lsn,
                    txn_id: txn_id.ok_or(Status::InvalidArgument)?,
                },
                ROLLBACK => WalRecord::Rollback {
                    lsn,
                    txn_id: txn_id.ok_or(Status::InvalidArgument)?,
                },
                FREE_LIST => WalRecord::FreeListState {
                    lsn,
                    file_index: slot_idx,
                    directory_head: page_id,
                    spare_page: self.spare,
                    free_count: self.free_count,
                },
                PRIVATE_WRITE => {
                    let value = match self.has_data {
                        0 => None,
                        1 => Some(self.data.bytes()?.to_vec()),
                        _ => return Err(Status::InvalidArgument),
                    };
                    WalRecord::PrivateWrite {
                        lsn,
                        txn_id: txn_id.ok_or(Status::InvalidArgument)?,
                        namespace: utf8(self.namespace.bytes()?)?.to_owned(),
                        key: self.key.bytes()?.to_vec(),
                        value,
                    }
                }
                _ => return Err(Status::InvalidArgument),
            })
        }
    }

    unsafe fn fixed_data<const N: usize>(&self) -> Result<Box<[u8; N]>, Status> {
        // SAFETY: The export guarantees the input data buffer is readable.
        let bytes = unsafe { self.data.bytes()? };
        let bytes: &[u8; N] = bytes.try_into().map_err(|_| Status::InvalidArgument)?;
        Ok(Box::new(*bytes))
    }
}
