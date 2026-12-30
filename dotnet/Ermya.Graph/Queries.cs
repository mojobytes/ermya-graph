namespace Ermya.Graph;

public enum Direction : byte
{
    Both = 0,
    Outgoing = 1,
    Incoming = 2,
}

internal readonly record struct QuerySettings(Direction Direction, string? Label, nuint? Depth, bool Dfs);

public sealed class NeighborQuery
{
    private readonly IGraphReadAccess graph;
    private readonly NodeId node;
    private readonly QuerySettings settings;

    public NeighborQuery(IGraphReadAccess graph, NodeId node) : this(graph, node, default) { }

    private NeighborQuery(IGraphReadAccess graph, NodeId node, QuerySettings settings)
    {
        this.graph = graph ?? throw new ArgumentNullException(nameof(graph));
        this.node = node;
        this.settings = settings;
    }

    public NeighborQuery Direction(Direction direction) => new(graph, node, settings with { Direction = direction });

    public NeighborQuery Label(string label) =>
        new(graph, node, settings with { Label = label ?? throw new ArgumentNullException(nameof(label)) });

    public IReadOnlyList<Edge> Collect() =>
        graph is Graph native ? native.NeighborEdges(node, settings) : Graph.NeighborEdgesWithAccess(graph, node, settings);

    public IReadOnlyList<NodeId> NodeIds() =>
        graph is Graph native ? native.NeighborNodes(node, settings) : Graph.NodeQueryWithAccess(graph, node, settings, traverse: false);
}

public sealed class ShortestPathQuery
{
    private readonly Graph graph;
    private readonly NodeId from;
    private readonly NodeId to;
    private readonly QuerySettings settings;

    internal ShortestPathQuery(Graph graph, NodeId from, NodeId to, QuerySettings settings = default)
    {
        this.graph = graph;
        this.from = from;
        this.to = to;
        this.settings = settings;
    }

    public ShortestPathQuery Direction(Direction direction) => new(graph, from, to, settings with { Direction = direction });

    public ShortestPathQuery Label(string label) =>
        new(graph, from, to, settings with { Label = label ?? throw new ArgumentNullException(nameof(label)) });

    public GraphPath? Find() => graph.FindShortestPath(from, to, settings);
}

public sealed class WeightedPathQuery
{
    private readonly Graph graph;
    private readonly NodeId from;
    private readonly NodeId to;
    private readonly QuerySettings settings;
    private readonly Func<Edge, double>? weight;

    internal WeightedPathQuery(Graph graph, NodeId from, NodeId to,
        QuerySettings settings = default, Func<Edge, double>? weight = null)
    {
        this.graph = graph;
        this.from = from;
        this.to = to;
        this.settings = settings;
        this.weight = weight;
    }

    public WeightedPathQuery Direction(Direction direction) =>
        new(graph, from, to, settings with { Direction = direction }, weight);

    public WeightedPathQuery Label(string label) =>
        new(graph, from, to, settings with { Label = label ?? throw new ArgumentNullException(nameof(label)) }, weight);

    /// <summary>Assigns edge costs from a synchronous callback that cannot access this graph.</summary>
    public WeightedPathQuery Weight(Func<Edge, double> weight) =>
        new(graph, from, to, settings, weight ?? throw new ArgumentNullException(nameof(weight)));

    public (double Cost, GraphPath Path)? Find() => graph.FindWeightedShortestPath(from, to, settings, weight);
}

public sealed class TraversalBuilder
{
    private readonly IGraphReadAccess graph;
    private readonly NodeId start;
    private readonly QuerySettings settings;

    public TraversalBuilder(IGraphReadAccess graph, NodeId start) : this(graph, start, default) { }

    private TraversalBuilder(IGraphReadAccess graph, NodeId start, QuerySettings settings)
    {
        this.graph = graph ?? throw new ArgumentNullException(nameof(graph));
        this.start = start;
        this.settings = settings;
    }

    public TraversalBuilder Direction(Direction direction) => new(graph, start, settings with { Direction = direction });

    public TraversalBuilder Label(string label) =>
        new(graph, start, settings with { Label = label ?? throw new ArgumentNullException(nameof(label)) });

    public TraversalBuilder MaxDepth(nuint depth) => new(graph, start, settings with { Depth = depth });

    public TraversalBuilder Bfs() => new(graph, start, settings with { Dfs = false });

    public TraversalBuilder Dfs() => new(graph, start, settings with { Dfs = true });

    public IReadOnlyList<NodeId> Collect() =>
        graph is Graph native ? native.TraverseNodes(start, settings) : Graph.NodeQueryWithAccess(graph, start, settings, traverse: true);

    public IReadOnlyList<GraphPath> CollectPaths() =>
        graph is Graph native ? native.TraversePaths(start, settings) : Graph.TraversePathsWithAccess(graph, start, settings);
}
