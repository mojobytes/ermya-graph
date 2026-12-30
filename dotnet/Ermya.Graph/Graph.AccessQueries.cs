using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed partial class Graph
{
    internal static IReadOnlyList<NodeId> NodeQueryWithAccess(
        IGraphReadAccess access, NodeId node, QuerySettings settings, bool traverse)
    {
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        return ReadIds(receive => AccessQuery(access, callback =>
            NativeMethods.AccessQueryIds(callback, node.Value, options, traverse ? (byte)1 : (byte)0, receive)),
            static id => new NodeId(id));
    }

    internal static IReadOnlyList<Edge> NeighborEdgesWithAccess(IGraphReadAccess access, NodeId node, QuerySettings settings)
    {
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        return ReadEdges(receive => AccessQuery(access, callback =>
            NativeMethods.AccessNeighborEdges(callback, node.Value, options, receive)));
    }

    internal static IReadOnlyList<GraphPath> TraversePathsWithAccess(IGraphReadAccess access, NodeId node, QuerySettings settings) =>
        ReadPaths(settings, (options, receive) => AccessQuery(access, callback =>
            NativeMethods.AccessTraversePaths(callback, node.Value, options, receive)));

    internal static Subgraph SubgraphWithAccess(IGraphReadAccess access, NodeId start, QuerySettings settings) =>
        ReadSubgraph(settings, (options, node, edge) => AccessQuery(access, callback =>
            NativeMethods.AccessExtractSubgraph(callback, start.Value, options, node, edge)));

    internal static IReadOnlyList<PatternMatch> PatternWithAccess(
        IGraphReadAccess access, PatternOperation[] operations, string[]? projection) =>
        ReadPattern(operations, projection, (pattern, node, edge, end) => AccessQuery(access, callback =>
            NativeMethods.AccessMatchPattern(callback, pattern, node, edge, end)));

    private static ErmyaErrorCode AccessQuery(IGraphReadAccess access,
        Func<NativeMethods.GraphAccessReceiver, ErmyaErrorCode> read)
    {
        EnsureCompatibleAbi();
        var bridge = new ManagedGraphAccess(access);
        ErmyaErrorCode status = read(bridge.Dispatch);
        bridge.ThrowIfFailed();
        return status;
    }
}

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_access_query_ids", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AccessQueryIds(
        GraphAccessReceiver graph, ulong node, QueryOptions options, byte traverse, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_access_neighbor_edges", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AccessNeighborEdges(
        GraphAccessReceiver graph, ulong node, QueryOptions options, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_access_traverse_paths", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AccessTraversePaths(
        GraphAccessReceiver graph, ulong node, QueryOptions options, PathReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_access_extract_subgraph", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AccessExtractSubgraph(
        GraphAccessReceiver graph, ulong node, QueryOptions options, QueryNodeReceiver receiveNode, AdjacencyReceiver receiveEdge);

    [DllImport(Library, EntryPoint = "ermya_access_match_pattern", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AccessMatchPattern(
        GraphAccessReceiver graph, PatternInput pattern, BoundNodeReceiver node, BoundEdgeReceiver edge, MatchReceiver end);
}
