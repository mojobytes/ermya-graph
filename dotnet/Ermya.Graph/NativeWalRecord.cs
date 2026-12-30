using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal enum WalRecordKind : byte
{
    WriteNode = 1, WriteEdge, TombstoneNode, TombstoneEdge, WriteAdjPage, Checkpoint,
    WriteStringPage, WriteOverflowPage, Begin, Commit, Rollback, FreeListState, PrivateWrite,
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct WalRecordView(WalRecordKind kind, ulong lsn, ulong? txnId = null, ulong entityId = 0,
    uint page = 0, byte slotOrFile = 0, ByteView data = default, uint spare = 0, uint freeCount = 0,
    ByteView key = default, ByteView ns = default, bool hasData = false)
{
    private readonly ulong lsn = lsn;
    private readonly ulong transaction = txnId.GetValueOrDefault();
    private readonly ulong entityId = entityId;
    private readonly uint page = page;
    private readonly uint spare = spare;
    private readonly uint freeCount = freeCount;
    private readonly ByteView data = data;
    private readonly ByteView key = key;
    private readonly ByteView ns = ns;
    private readonly WalRecordKind kind = kind;
    private readonly byte slotOrFile = slotOrFile;
    private readonly byte hasTransaction = txnId.HasValue ? (byte)1 : (byte)0;
    private readonly byte hasData = hasData ? (byte)1 : (byte)0;

    internal static WalRecordView Encode(PinnedInputs inputs, WalRecord record) => record switch
    {
        WalRecord.WriteNode r => new(WalRecordKind.WriteNode, r.Lsn, r.TxnId, page: r.PageId,
            slotOrFile: r.SlotIdx, data: inputs.Pin(r.Slot.ToArray())),
        WalRecord.WriteEdge r => new(WalRecordKind.WriteEdge, r.Lsn, r.TxnId, page: r.PageId,
            slotOrFile: r.SlotIdx, data: inputs.Pin(r.Slot.ToArray())),
        WalRecord.TombstoneNode r => new(WalRecordKind.TombstoneNode, r.Lsn, r.TxnId, entityId: r.NodeId),
        WalRecord.TombstoneEdge r => new(WalRecordKind.TombstoneEdge, r.Lsn, r.TxnId, entityId: r.EdgeId),
        WalRecord.WriteAdjPage r => new(WalRecordKind.WriteAdjPage, r.Lsn, r.TxnId,
            page: r.PageId, data: inputs.Pin(r.Data.ToArray())),
        WalRecord.WriteStringPage r => new(WalRecordKind.WriteStringPage, r.Lsn, r.TxnId,
            page: r.PageId, data: inputs.Pin(r.Data.ToArray())),
        WalRecord.WriteOverflowPage r => new(WalRecordKind.WriteOverflowPage, r.Lsn, r.TxnId,
            page: r.PageId, data: inputs.Pin(r.Data.ToArray())),
        WalRecord.Checkpoint r => new(WalRecordKind.Checkpoint, r.Lsn),
        WalRecord.Begin r => new(WalRecordKind.Begin, r.Lsn, r.TxnId),
        WalRecord.Commit r => new(WalRecordKind.Commit, r.Lsn, r.TxnId),
        WalRecord.Rollback r => new(WalRecordKind.Rollback, r.Lsn, r.TxnId),
        WalRecord.FreeListState r => new(WalRecordKind.FreeListState, r.Lsn, page: r.DirectoryHead,
            slotOrFile: r.FileIndex, spare: r.SparePage, freeCount: r.FreeCount),
        WalRecord.PrivateWrite r => new(WalRecordKind.PrivateWrite, r.Lsn, r.TxnId,
            data: r.Value is { } value ? inputs.Pin(value.ToArray()) : default,
            key: inputs.Pin(r.Key.ToArray()), ns: inputs.Pin(NativeUtf8.Encode(r.Namespace)), hasData: r.Value.HasValue),
        _ => throw new ArgumentException("Expected a supported WAL record.", nameof(record)),
    };

    internal WalRecord Copy()
    {
        ulong? txnId = hasTransaction == 0 ? null : transaction;
        return kind switch
        {
            WalRecordKind.WriteNode => new WalRecord.WriteNode(lsn, page, slotOrFile, data.Copy(), txnId),
            WalRecordKind.WriteEdge => new WalRecord.WriteEdge(lsn, page, slotOrFile, data.Copy(), txnId),
            WalRecordKind.TombstoneNode => new WalRecord.TombstoneNode(lsn, entityId, txnId),
            WalRecordKind.TombstoneEdge => new WalRecord.TombstoneEdge(lsn, entityId, txnId),
            WalRecordKind.WriteAdjPage => new WalRecord.WriteAdjPage(lsn, page, data.Copy(), txnId),
            WalRecordKind.WriteStringPage => new WalRecord.WriteStringPage(lsn, page, data.Copy(), txnId),
            WalRecordKind.WriteOverflowPage => new WalRecord.WriteOverflowPage(lsn, page, data.Copy(), txnId),
            WalRecordKind.Checkpoint => new WalRecord.Checkpoint(lsn),
            WalRecordKind.Begin => new WalRecord.Begin(lsn, RequireTransaction(txnId)),
            WalRecordKind.Commit => new WalRecord.Commit(lsn, RequireTransaction(txnId)),
            WalRecordKind.Rollback => new WalRecord.Rollback(lsn, RequireTransaction(txnId)),
            WalRecordKind.FreeListState => new WalRecord.FreeListState(lsn, slotOrFile, page, spare, freeCount),
            WalRecordKind.PrivateWrite => new WalRecord.PrivateWrite(lsn, NativeUtf8.Decode(ns), key.Copy(),
                hasData == 0 ? (ReadOnlyMemory<byte>?)null : data.Copy(), RequireTransaction(txnId)),
            _ => throw new ErmyaException($"The embedded engine returned an unknown WAL record kind ({kind})."),
        };
    }

    private static ulong RequireTransaction(ulong? id) =>
        id ?? throw new ErmyaException("The embedded engine omitted a WAL transaction ID.");
}
