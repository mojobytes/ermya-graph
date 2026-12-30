using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed record PoolInstrumentation(ulong Hits, ulong Misses, ulong Evictions);
public sealed record DataFilePageCounts(uint Nodes, uint Edges, uint Adjacency, uint Strings);

public sealed partial class Graph
{
    public nuint PendingVersionChains => checked((nuint)DiagnosticValue(0));
    public uint OverflowPageCount => checked((uint)DiagnosticValue(1));
    public uint ReusableOverflowPageCount => checked((uint)DiagnosticValue(2));

    public PoolInstrumentation PoolInstrumentation
    {
        get
        {
            ulong[] values = ReadPoolCounters(0);
            return new(values[0], values[1], values[2]);
        }
    }

    public DataFilePageCounts DataFilePageCounts
    {
        get
        {
            ulong[] values = ReadPoolCounters(1);
            return new(checked((uint)values[0]), checked((uint)values[1]),
                checked((uint)values[2]), checked((uint)values[3]));
        }
    }

    public void ResetPoolInstrumentation()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.PoolCounters(handle, 2, static (_, _) => 0));
    }

    private ulong[] ReadPoolCounters(byte operation) =>
        ReceiveIds(receive => NativeMethods.PoolCounters(handle, operation, receive), static id => id);

    public (NodeId Source, NodeId Target) ReadEdgeEndpoints(EdgeId edge)
    {
        EnsureUsable();
        var result = new NativeResult<(NodeId, NodeId)>();
        ErmyaErrorCode status = NativeMethods.ReadEdgeEndpoints(handle, edge.Value,
            (source, target) => result.Capture(() => (new NodeId(source), new NodeId(target))));
        return result.Read(status);
    }

    public uint ReadEdgeLabelHash(EdgeId edge) => checked((uint)DiagnosticValue(3, edge.Value));

    public void RebuildIndexes()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.RebuildIndexes(handle));
    }

    public void VerifyAllPages()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.VerifyAllPages(handle));
    }

    public void SetBatchLimits(ulong? maxOperations, ulong? maxBytes)
    {
        EnsureUsable();
        byte flags = (byte)((maxOperations.HasValue ? 1 : 0) | (maxBytes.HasValue ? 2 : 0));
        NativeMethods.CheckStatus(NativeMethods.SetBatchLimits(handle,
            maxOperations.GetValueOrDefault(), maxBytes.GetValueOrDefault(), flags));
    }

    private ulong DiagnosticValue(byte operation, ulong edge = 0)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.ReadDiagnosticValue(handle, operation, edge, out ulong value));
        return value;
    }
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint EdgeEndpointsReceiver(ulong source, ulong target);

    [DllImport(Library, EntryPoint = "ermya_graph_pool_counters", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PoolCounters(GraphHandle graph, byte operation, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_read_edge_endpoints", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadEdgeEndpoints(GraphHandle graph, ulong edge, EdgeEndpointsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_diagnostic_value", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadDiagnosticValue(GraphHandle graph, byte operation, ulong edge, out ulong value);

    [DllImport(Library, EntryPoint = "ermya_graph_rebuild_indexes", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RebuildIndexes(GraphHandle graph);

    [DllImport(Library, EntryPoint = "ermya_graph_verify_all_pages", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode VerifyAllPages(GraphHandle graph);

    [DllImport(Library, EntryPoint = "ermya_graph_set_batch_limits", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SetBatchLimits(GraphHandle graph, ulong operations, ulong bytes, byte flags);
}
