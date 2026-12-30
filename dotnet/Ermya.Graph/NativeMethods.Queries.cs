using System.Runtime.InteropServices;

namespace Ermya.Graph;

[StructLayout(LayoutKind.Sequential)]
internal readonly struct QueryOptions
{
    private readonly ByteView label;
    private readonly nuint depth;
    private readonly byte direction;
    private readonly byte hasLabel;
    private readonly byte hasDepth;
    private readonly byte dfs;

    internal QueryOptions(QuerySettings settings, PinnedInputs inputs)
    {
        label = settings.Label is null ? default : inputs.Pin(NativeUtf8.Encode(settings.Label));
        depth = settings.Depth.GetValueOrDefault();
        direction = (byte)settings.Direction;
        hasLabel = settings.Label is null ? (byte)0 : (byte)1;
        hasDepth = settings.Depth.HasValue ? (byte)1 : (byte)0;
        dfs = settings.Dfs ? (byte)1 : (byte)0;
    }
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint PathReceiver(nint nodes, nuint nodeCount, nint edges, nuint edgeCount);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint WeightedPathReceiver(double cost, nint nodes, nuint nodeCount, nint edges, nuint edgeCount);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint EdgeWeightReceiver(
        ulong id, ulong source, ulong target, ByteView label, nint properties, nuint count, out double cost);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint QueryNodeReceiver(ulong id, ByteView label, nint properties, nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_extract_subgraph", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExtractSubgraph(
        GraphHandle handle, ulong start, QueryOptions options, QueryNodeReceiver node, AdjacencyReceiver edge);

    [DllImport(Library, EntryPoint = "ermya_graph_neighbor_edges", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NeighborEdges(
        GraphHandle handle, ulong node, QueryOptions options, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_neighbor_nodes", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NeighborNodes(
        GraphHandle handle, ulong node, QueryOptions options, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_shortest_path", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ShortestPath(
        GraphHandle handle, ulong from, ulong to, QueryOptions options, PathReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_weighted_shortest_path", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WeightedShortestPath(
        GraphHandle handle, ulong from, ulong to, QueryOptions options, WeightedPathReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_weighted_shortest_path_with_weight", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WeightedShortestPathWithWeight(GraphHandle handle, ulong from, ulong to,
        QueryOptions options, EdgeWeightReceiver weight, WeightedPathReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_traverse_nodes", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode TraverseNodes(
        GraphHandle handle, ulong node, QueryOptions options, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_traverse_paths", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode TraversePaths(
        GraphHandle handle, ulong node, QueryOptions options, PathReceiver receive);
}
