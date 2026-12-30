using System.Collections;
using System.Collections.Frozen;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed record WalReadResult(IReadOnlyList<WalRecord> Records, nuint SkippedCorruptRegions,
    IReadOnlySet<ulong> CommittedTxnIds);

public sealed class WalReader : IDisposable
{
    private readonly WalReaderHandle handle;

    private WalReader(WalReaderHandle handle) => this.handle = handle;

    public static WalReader Open(string path)
    {
        ArgumentException.ThrowIfNullOrEmpty(path);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ErmyaErrorCode status = NativeMethods.OpenWalReader(inputs.Pin(NativeUtf8.Encode(path)), out WalReaderHandle reader);
        if (status != ErmyaErrorCode.Ok)
        {
            reader.Dispose();
            NativeMethods.CheckStatus(status);
        }
        return new WalReader(reader);
    }

    public WalRecordIter Records()
    {
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        return new WalRecordIter(handle);
    }

    public static WalReadResult ReadAll(string path)
    {
        ArgumentException.ThrowIfNullOrEmpty(path);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        var records = new List<WalRecord>();
        var rows = new NativeResult<List<WalRecord>>();
        var stats = new NativeResult<WalReadResult>();
        ErmyaErrorCode status = NativeMethods.ReadWal(inputs.Pin(NativeUtf8.Encode(path)),
            record => rows.Capture(() =>
            {
                records.Add(Marshal.PtrToStructure<WalRecordView>(record).Copy());
                return records;
            }),
            (skipped, ids, count) => stats.Capture(() =>
            {
                var values = new long[checked((int)count)];
                if (values.Length != 0)
                    Marshal.Copy(ids, values, 0, values.Length);
                return new WalReadResult(records.AsReadOnly(), skipped, values.Select(value => unchecked((ulong)value)).ToFrozenSet());
            }));
        rows.ThrowIfFailed();
        return stats.Read(status);
    }

    public void Dispose() => handle.Dispose();
}

public sealed class WalRecordIter : IEnumerator<WalRecord>
{
    private readonly WalReaderHandle reader;
    private nuint offset;
    private nuint skipped;
    private bool disposed;
    private WalRecord? current;

    internal WalRecordIter(WalReaderHandle reader) => this.reader = reader;

    public nuint SkippedCount => skipped;
    public WalRecord Current => current ?? throw new InvalidOperationException("The WAL iterator has no current record.");
    object IEnumerator.Current => Current;

    public WalRecordIter GetEnumerator() => this;

    public bool MoveNext()
    {
        ObjectDisposedException.ThrowIf(disposed || reader.IsClosed, this);
        var result = new NativeResult<WalRecord>();
        ErmyaErrorCode status = NativeMethods.NextWalRecord(reader, ref offset, ref skipped, record =>
            result.Capture(() => Marshal.PtrToStructure<WalRecordView>(record).Copy()));
        return result.TryRead(status, out current);
    }

    public void Reset() => throw new NotSupportedException();

    public void Dispose()
    {
        disposed = true;
        current = null;
    }
}
