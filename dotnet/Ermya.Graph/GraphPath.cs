namespace Ermya.Graph;

/// <summary>An ordered sequence of nodes and the edges joining them.</summary>
public sealed class GraphPath
{
    private readonly List<NodeId> nodes;
    private readonly List<EdgeId> edges;

    public GraphPath() : this([], []) { }

    internal GraphPath(NodeId[] nodes, EdgeId[] edges)
    {
        this.nodes = [..nodes];
        this.edges = [..edges];
        Nodes = this.nodes.AsReadOnly();
        Edges = this.edges.AsReadOnly();
    }

    public static GraphPath Single(NodeId node) => new([node], []);

    public IReadOnlyList<NodeId> Nodes { get; }
    public IReadOnlyList<EdgeId> Edges { get; }
    public NodeId? Start => nodes.Count == 0 ? null : nodes[0];
    public NodeId? End => nodes.Count == 0 ? null : nodes[^1];
    public int Length => edges.Count;
    public bool IsEmpty => edges.Count == 0;

    public void Push(NodeId node, EdgeId edge)
    {
        if (nodes.Count != 0)
            edges.Add(edge);
        nodes.Add(node);
    }
}
