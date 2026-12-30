namespace Ermya.Graph;

public abstract record WalRecord(ulong Lsn)
{
    public sealed record WriteNode(ulong Lsn, uint PageId, byte SlotIdx, ReadOnlyMemory<byte> Slot, ulong? TxnId) : WalRecord(Lsn);
    public sealed record WriteEdge(ulong Lsn, uint PageId, byte SlotIdx, ReadOnlyMemory<byte> Slot, ulong? TxnId) : WalRecord(Lsn);
    public sealed record TombstoneNode(ulong Lsn, ulong NodeId, ulong? TxnId) : WalRecord(Lsn);
    public sealed record TombstoneEdge(ulong Lsn, ulong EdgeId, ulong? TxnId) : WalRecord(Lsn);
    public sealed record WriteAdjPage(ulong Lsn, uint PageId, ReadOnlyMemory<byte> Data, ulong? TxnId) : WalRecord(Lsn);
    public sealed record WriteStringPage(ulong Lsn, uint PageId, ReadOnlyMemory<byte> Data, ulong? TxnId) : WalRecord(Lsn);
    public sealed record WriteOverflowPage(ulong Lsn, uint PageId, ReadOnlyMemory<byte> Data, ulong? TxnId) : WalRecord(Lsn);
    public sealed record Checkpoint(ulong Lsn) : WalRecord(Lsn);
    public sealed record Begin(ulong Lsn, ulong TxnId) : WalRecord(Lsn);
    public sealed record Commit(ulong Lsn, ulong TxnId) : WalRecord(Lsn);
    public sealed record Rollback(ulong Lsn, ulong TxnId) : WalRecord(Lsn);
    public sealed record FreeListState(ulong Lsn, byte FileIndex, uint DirectoryHead, uint SparePage, uint FreeCount) : WalRecord(Lsn);
    public sealed record PrivateWrite(ulong Lsn, string Namespace, ReadOnlyMemory<byte> Key, ReadOnlyMemory<byte>? Value,
        ulong TxnId) : WalRecord(Lsn);
}
