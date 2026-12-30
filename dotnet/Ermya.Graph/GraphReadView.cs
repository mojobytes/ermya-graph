namespace Ermya.Graph;

/// <summary>A read-only graph view valid on the callback thread until the callback returns.</summary>
public sealed class GraphReadView : IGraphReadAccess
{
    private readonly Graph graph;

    internal GraphReadView(Graph graph) => this.graph = graph;

    public nuint NodeCount => graph.NodeCount;
    public nuint EdgeCount => graph.EdgeCount;
    public Node Node(NodeId id) => graph.Node(id);
    public Edge Edge(EdgeId id) => graph.Edge(id);
    public bool NodeExists(NodeId id) => graph.NodeExists(id);
    public bool NodeVisible(NodeId id) => graph.NodeVisible(id);
    public string NodeLabel(NodeId id) => graph.NodeLabel(id);
    public Node NodeProjected(NodeId id, IReadOnlyList<string> keys) => graph.NodeProjected(id, keys);
    public IReadOnlyList<NodeId> NodeIds() => graph.NodeIds();
    public IReadOnlyList<NodeId> NodesByLabel(string label) => graph.NodesByLabel(label);
    public IReadOnlyList<EdgeId> EdgesByLabel(string label) => graph.EdgesByLabel(label);
    public IReadOnlyList<string> NodeLabels() => graph.NodeLabels();
    public IReadOnlyList<string> EdgeTypes() => graph.EdgeTypes();
    public IReadOnlyList<Edge> IncomingEdges(NodeId node) => graph.IncomingEdges(node);
    public IReadOnlyList<Edge> OutgoingEdges(NodeId node) => graph.OutgoingEdges(node);
    public IReadOnlyList<Edge> IncomingEdgesByLabel(NodeId node, string label) =>
        graph.IncomingEdgesByLabel(node, label);
    public IReadOnlyList<Edge> OutgoingEdgesByLabel(NodeId node, string label) =>
        graph.OutgoingEdgesByLabel(node, label);
    public IReadOnlyList<Edge> EdgesBetween(NodeId source, NodeId target, string label) =>
        graph.EdgesBetween(source, target, label);
    public bool HasEdge(NodeId source, NodeId target, string label) => graph.HasEdge(source, target, label);
    public NeighborQuery Neighbors(NodeId node) => graph.Neighbors(node);
    public TraversalBuilder Traverse(NodeId start) => graph.Traverse(start);
    public SubgraphQuery Subgraph(NodeId start) => graph.Subgraph(start);
    public PatternBuilder Pattern() => graph.Pattern();
    public T WithTxnReadView<T>(ulong transaction, Func<TxnReadView, T> action) =>
        graph.WithTxnReadView(transaction, action);
    public GqlResult Query(GqlStatement statement, IReadOnlyDictionary<string, GqlValue>? parameters = null,
        ulong maxRows = 0, TimeSpan? timeout = null) =>
        Graph.ExecuteWithAccess(graph, statement, parameters, maxRows, timeout);
}
