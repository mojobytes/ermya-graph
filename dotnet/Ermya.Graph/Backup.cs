using System.Runtime.InteropServices;

namespace Ermya.Graph;

public enum ReconcileOutcome : byte
{
    Clean,
    RolledBackFromBackup,
    RemovedResidual,
}

/// <summary>Filesystem operations on embedded graph backups.</summary>
public static class Backup
{
    public static void ValidateDbName(string name) => Run(BackupOperation.ValidateName, name);

    public static string ValidatePathUnder(string path, string dataDirectory) =>
        Run(BackupOperation.ValidatePath, path, dataDirectory).Text;

    /// <summary>Copies a checkpointed database directory. Hold exclusive access if the source is open.</summary>
    public static void CopyDbFilesAtomic(string source, string destination) =>
        Run(BackupOperation.Copy, source, destination);

    /// <summary>Restores a closed database directory under the caller's exclusive access.</summary>
    public static void RestoreDbFilesAtomic(string snapshot, string live) =>
        Run(BackupOperation.Restore, snapshot, live);

    /// <summary>Reconciles interrupted restores before opening a database.</summary>
    public static ReconcileOutcome ReconcileRestoreArtifacts(string live) =>
        (ReconcileOutcome)Run(BackupOperation.Reconcile, live).Code;

    private static (byte Code, string Text) Run(BackupOperation operation, string first, string? second = null)
    {
        ArgumentNullException.ThrowIfNull(first);
        if (operation is BackupOperation.ValidatePath or BackupOperation.Copy or BackupOperation.Restore)
            ArgumentNullException.ThrowIfNull(second);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ByteView firstView = inputs.Pin(NativeUtf8.Encode(first));
        ByteView secondView = second is null ? default : inputs.Pin(NativeUtf8.Encode(second));
        var result = new NativeResult<(byte Code, string Text)>();
        (byte Code, string Text)? received = null;
        ErmyaErrorCode status = NativeMethods.Backup(operation, firstView, secondView, (code, text) =>
            result.Capture(() =>
            {
                var response = (code, NativeUtf8.Decode(text));
                received = response;
                return response;
            }));
        result.ThrowIfFailed();
        if (status != ErmyaErrorCode.Ok && received is { } details)
            throw NativeMethods.ErrorFor(status, details.Text);
        if (operation is BackupOperation.ValidatePath or BackupOperation.Reconcile)
            return result.Read(status);
        NativeMethods.CheckStatus(status);
        return (0, "");
    }
}

internal enum BackupOperation : byte
{
    ValidateName, ValidatePath, Copy, Restore, Reconcile,
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint BackupReceiver(byte code, ByteView text);

    [DllImport(Library, EntryPoint = "ermya_backup", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Backup(
        BackupOperation operation, ByteView first, ByteView second, BackupReceiver receive);
}
