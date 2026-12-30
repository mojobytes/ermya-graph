namespace Ermya.Graph;

public sealed partial class Graph
{
    public NeighborQuery Neighbors(NodeId node) => new(this, node);

    public ShortestPathQuery ShortestPath(NodeId from, NodeId to) => new(this, from, to);

    public WeightedPathQuery WeightedShortestPath(NodeId from, NodeId to) => new(this, from, to);

    public TraversalBuilder Traverse(NodeId start) => new(this, start);

    public SubgraphQuery Subgraph(NodeId start) => new(this, start);

    internal Subgraph ExtractSubgraph(NodeId start, QuerySettings settings)
    {
        EnsureUsable();
        return ReadSubgraph(settings, (options, node, edge) =>
            NativeMethods.ExtractSubgraph(handle, start.Value, options, node, edge));
    }

    private static Subgraph ReadSubgraph(QuerySettings settings,
        Func<QueryOptions, NativeMethods.QueryNodeReceiver, NativeMethods.AdjacencyReceiver, ErmyaErrorCode> read)
    {
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        var nodes = new List<Node>();
        var edges = new List<Edge>();
        var result = new NativeResult<Subgraph>();
        var subgraph = new Subgraph(nodes, edges);
        ErmyaErrorCode status = read(options,
            (id, label, properties, count) => result.Capture(() =>
            {
                nodes.Add(new Node(new NodeId(id), NativeUtf8.Decode(label), NativeProperties.Copy(properties, count)));
                return subgraph;
            }),
            (id, source, target, label, properties, count) => result.Capture(() =>
            {
                edges.Add(new Edge(new EdgeId(id), NativeUtf8.Decode(label), new NodeId(source), new NodeId(target),
                    NativeProperties.Copy(properties, count)));
                return subgraph;
            }));
        return result.Read(status);
    }

    internal IReadOnlyList<Edge> NeighborEdges(NodeId node, QuerySettings settings)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        return ReceiveEdges(receive => NativeMethods.NeighborEdges(handle, node.Value, options, receive));
    }

    internal IReadOnlyList<NodeId> NeighborNodes(NodeId node, QuerySettings settings) =>
        QueryNodes(node, settings, NativeMethods.NeighborNodes);

    internal IReadOnlyList<NodeId> TraverseNodes(NodeId node, QuerySettings settings) =>
        QueryNodes(node, settings, NativeMethods.TraverseNodes);

    internal GraphPath? FindShortestPath(NodeId from, NodeId to, QuerySettings settings) =>
        ReceivePaths(settings, (options, receive) =>
            NativeMethods.ShortestPath(handle, from.Value, to.Value, options, receive)).SingleOrDefault();

    internal (double Cost, GraphPath Path)? FindWeightedShortestPath(
        NodeId from, NodeId to, QuerySettings settings, Func<Edge, double>? weight)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        var result = new NativeResult<(double Cost, GraphPath Path)>();
        NativeMethods.WeightedPathReceiver receive =
            (cost, nodes, nodeCount, edges, edgeCount) => result.Capture(() =>
                (cost, CopyPath(nodes, nodeCount, edges, edgeCount)));
        var costs = new NativeResult<double>();
        ErmyaErrorCode status = weight is null
            ? NativeMethods.WeightedShortestPath(handle, from.Value, to.Value, options, receive)
            : NativeMethods.WeightedShortestPathWithWeight(handle, from.Value, to.Value, options,
                (ulong id, ulong source, ulong target, ByteView label, nint properties, nuint count, out double cost) =>
                {
                    double computed = 0;
                    uint failure = costs.Capture(() => computed = callbackGuard.Invoke(() => EdgeCost(weight, new Edge(
                        new EdgeId(id), NativeUtf8.Decode(label), new NodeId(source), new NodeId(target),
                        NativeProperties.Copy(properties, count)))));
                    cost = computed;
                    return failure;
                }, receive);
        costs.ThrowIfFailed();
        return result.TryRead(status, out var path) ? path : null;
    }

    private static double EdgeCost(Func<Edge, double> weight, Edge edge)
    {
        double cost = weight(edge);
        if (double.IsNaN(cost) || cost < 0)
            throw new ArgumentOutOfRangeException(nameof(weight), cost, "Edge weights must be non-negative.");
        return cost;
    }

    internal IReadOnlyList<GraphPath> TraversePaths(NodeId node, QuerySettings settings) =>
        ReceivePaths(settings, (options, receive) =>
            NativeMethods.TraversePaths(handle, node.Value, options, receive));

    private IReadOnlyList<NodeId> QueryNodes(NodeId node, QuerySettings settings,
        Func<GraphHandle, ulong, QueryOptions, NativeMethods.IdsReceiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        return ReceiveIds(receive => read(handle, node.Value, options, receive), static id => new NodeId(id));
    }

    private IReadOnlyList<GraphPath> ReceivePaths(QuerySettings settings,
        Func<QueryOptions, NativeMethods.PathReceiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        return ReadPaths(settings, read);
    }

    private static IReadOnlyList<GraphPath> ReadPaths(QuerySettings settings,
        Func<QueryOptions, NativeMethods.PathReceiver, ErmyaErrorCode> read)
    {
        using var inputs = new PinnedInputs();
        var options = new QueryOptions(settings, inputs);
        var paths = new List<GraphPath>();
        var result = new NativeResult<List<GraphPath>>();
        ErmyaErrorCode status = read(options, (nodes, nodeCount, edges, edgeCount) => result.Capture(() =>
        {
            paths.Add(CopyPath(nodes, nodeCount, edges, edgeCount));
            return paths;
        }));
        result.Check(status);
        return paths.AsReadOnly();
    }

    private static GraphPath CopyPath(nint nodes, nuint nodeCount, nint edges, nuint edgeCount) =>
        new(CopyIds(nodes, nodeCount, static id => new NodeId(id)),
            CopyIds(edges, edgeCount, static id => new EdgeId(id)));
}
