namespace Ermya.Graph;

public sealed class WalWriter : IDisposable
{
    private readonly WalWriterHandle handle;

    private WalWriter(WalWriterHandle handle) => this.handle = handle;

    public static WalWriter Open(string path)
    {
        ArgumentException.ThrowIfNullOrEmpty(path);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ErmyaErrorCode status = NativeMethods.OpenWalWriter(inputs.Pin(NativeUtf8.Encode(path)), out WalWriterHandle writer);
        if (status != ErmyaErrorCode.Ok)
        {
            writer.Dispose();
            NativeMethods.CheckStatus(status);
        }
        return new WalWriter(writer);
    }

    public ulong Append(WalRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        using var inputs = new PinnedInputs();
        WalRecordView view = WalRecordView.Encode(inputs, record);
        NativeMethods.CheckStatus(NativeMethods.AppendWal(handle, in view, out ulong lsn));
        return lsn;
    }

    public void Sync() => Flush(0);

    public void Truncate() => Flush(1);

    public ulong NextLsn => Counter(0);

    public ulong BytesWritten => Counter(1);

    private void Flush(byte truncate)
    {
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        NativeMethods.CheckStatus(NativeMethods.FlushWal(handle, truncate));
    }

    private ulong Counter(byte bytes)
    {
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        NativeMethods.CheckStatus(NativeMethods.WalCounter(handle, bytes, out ulong value));
        return value;
    }

    public void Dispose() => handle.Dispose();
}
