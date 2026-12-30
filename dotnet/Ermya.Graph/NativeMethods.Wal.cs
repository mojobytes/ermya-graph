using Microsoft.Win32.SafeHandles;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal sealed class WalReaderHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private WalReaderHandle() : base(ownsHandle: true) { }

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreeWalReader(handle);
        return true;
    }
}

internal sealed class WalWriterHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private WalWriterHandle() : base(ownsHandle: true) { }

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreeWalWriter(handle);
        return true;
    }
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint WalRecordReceiver(nint record);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint WalSummaryReceiver(nuint skipped, nint committedIds, nuint count);

    [DllImport(Library, EntryPoint = "ermya_wal_reader_open", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OpenWalReader(ByteView path, out WalReaderHandle reader);

    [DllImport(Library, EntryPoint = "ermya_wal_reader_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreeWalReader(nint reader);

    [DllImport(Library, EntryPoint = "ermya_wal_reader_next", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NextWalRecord(
        WalReaderHandle reader, ref nuint offset, ref nuint skipped, WalRecordReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_wal_read_all", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadWal(ByteView path, WalRecordReceiver record, WalSummaryReceiver summary);

    [DllImport(Library, EntryPoint = "ermya_wal_writer_open", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OpenWalWriter(ByteView path, out WalWriterHandle writer);

    [DllImport(Library, EntryPoint = "ermya_wal_writer_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreeWalWriter(nint writer);

    [DllImport(Library, EntryPoint = "ermya_wal_append", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AppendWal(WalWriterHandle writer, in WalRecordView record, out ulong lsn);

    [DllImport(Library, EntryPoint = "ermya_wal_writer_flush", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode FlushWal(WalWriterHandle writer, byte truncate);

    [DllImport(Library, EntryPoint = "ermya_wal_writer_counter", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WalCounter(WalWriterHandle writer, byte bytes, out ulong value);
}
