using System.Runtime.InteropServices;

namespace Ermya.Graph;

public enum ProcedureKind : byte
{
    VertexLabels = 1,
    EdgeTypes = 2,
    Snapshot = 3,
    Restore = 4,
}

public static class Procedures
{
    public static ProcedureKind? ResolveProcedure(string? procedureNamespace, string name)
    {
        ArgumentNullException.ThrowIfNull(name);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ByteView ns = procedureNamespace is null ? default : inputs.Pin(NativeUtf8.Encode(procedureNamespace));
        ByteView procedure = inputs.Pin(NativeUtf8.Encode(name));
        NativeMethods.CheckStatus(NativeMethods.ResolveProcedure(
            ns, procedureNamespace is null ? (byte)0 : (byte)1, procedure, out byte kind));
        return kind switch
        {
            0 => null,
            (byte)ProcedureKind.VertexLabels or (byte)ProcedureKind.EdgeTypes
                or (byte)ProcedureKind.Snapshot or (byte)ProcedureKind.Restore => (ProcedureKind)kind,
            _ => throw new ErmyaException($"The embedded engine returned an unknown procedure kind ({kind})."),
        };
    }
}

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_resolve_procedure", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ResolveProcedure(
        ByteView procedureNamespace, byte hasNamespace, ByteView name, out byte kind);
}
