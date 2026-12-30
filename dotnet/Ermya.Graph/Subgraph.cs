namespace Ermya.Graph;

public sealed class Subgraph
{
    internal Subgraph(List<Node> nodes, List<Edge> edges)
    {
        Nodes = nodes.AsReadOnly();
        Edges = edges.AsReadOnly();
    }

    public IReadOnlyList<Node> Nodes { get; }
    public IReadOnlyList<Edge> Edges { get; }
    public int NodeCount => Nodes.Count;
    public int EdgeCount => Edges.Count;
    public bool IsEmpty => Nodes.Count == 0;
}

public sealed class SubgraphQuery
{
    private readonly IGraphReadAccess graph;
    private readonly NodeId start;
    private readonly QuerySettings settings;

    public SubgraphQuery(IGraphReadAccess graph, NodeId start) : this(graph, start, default) { }

    private SubgraphQuery(IGraphReadAccess graph, NodeId start, QuerySettings settings)
    {
        this.graph = graph ?? throw new ArgumentNullException(nameof(graph));
        this.start = start;
        this.settings = settings;
    }

    public SubgraphQuery Direction(Direction direction) => new(graph, start, settings with { Direction = direction });

    public SubgraphQuery Label(string label) =>
        new(graph, start, settings with { Label = label ?? throw new ArgumentNullException(nameof(label)) });

    public SubgraphQuery MaxDepth(nuint depth) => new(graph, start, settings with { Depth = depth });

    public Subgraph Extract() =>
        graph is Graph native ? native.ExtractSubgraph(start, settings) : Graph.SubgraphWithAccess(graph, start, settings);
}
