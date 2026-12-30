namespace Ermya.Graph;

/// <summary>A transaction snapshot usable only on its callback thread and until the callback returns.</summary>
public class TxnReadView : IGraphReadAccess
{
    private protected Graph Graph { get; }
    private protected ulong Transaction { get; }

    internal TxnReadView(Graph graph, ulong transaction)
    {
        Graph = graph;
        Transaction = transaction;
    }

    public nuint NodeCount => Graph.NodeCountInTransaction(Transaction);
    /// <summary>The native count of committed edges.</summary>
    public nuint EdgeCount => Graph.EdgeCount;
    public Node Node(NodeId id) => Graph.NodeInTransaction(Transaction, id);
    public Edge Edge(EdgeId id) => Graph.EdgeInTransaction(Transaction, id);
    public bool NodeExists(NodeId id) => NodeVisible(id);
    public bool NodeVisible(NodeId id) => Graph.NodeVisibleInTransaction(Transaction, id);
    public string NodeLabel(NodeId id) => Node(id).Label;
    /// <summary>Reads the complete snapshot node under the native transaction projection rules.</summary>
    public Node NodeProjected(NodeId id, IReadOnlyList<string> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        return Node(id);
    }
    public IReadOnlyList<NodeId> NodeIds() => Graph.NodeIdsInTransaction(Transaction);
    public IReadOnlyList<NodeId> NodesByLabel(string label) => Graph.NodesByLabelInTransaction(Transaction, label);
    /// <summary>Filters the committed label index by the transaction's snapshot.</summary>
    public IReadOnlyList<EdgeId> EdgesByLabel(string label) => Graph.EdgesByLabelInTransaction(Transaction, label);
    public IReadOnlyList<Edge> IncomingEdges(NodeId node) => Graph.IncomingEdgesInTransaction(Transaction, node);
    public IReadOnlyList<Edge> OutgoingEdges(NodeId node) => Graph.OutgoingEdgesInTransaction(Transaction, node);
    public IReadOnlyList<Edge> IncomingEdgesByLabel(NodeId node, string label) =>
        Graph.IncomingEdgesByLabelInTransaction(Transaction, node, label);
    public IReadOnlyList<Edge> OutgoingEdgesByLabel(NodeId node, string label) =>
        Graph.OutgoingEdgesByLabelInTransaction(Transaction, node, label);

    public GqlResult Query(GqlStatement statement, IReadOnlyDictionary<string, GqlValue>? parameters = null,
        ulong maxRows = 0, TimeSpan? timeout = null) =>
        Graph.ExecuteRead(statement, parameters, Transaction, maxRows, timeout);
}

/// <summary>A transaction view with pending writes, valid for the duration of its synchronous callback.</summary>
public sealed class TxnView : TxnReadView, IGraphAccess
{
    internal TxnView(Graph graph, ulong transaction) : base(graph, transaction) { }

    public NodeId AddNode(string label, IReadOnlyDictionary<string, Property>? properties = null) =>
        Graph.AddNodeInTransaction(Transaction, label, properties);
    public void UpdateNode(Node node) => Graph.UpdateNodeInTransaction(Transaction, node);
    public Node RemoveNode(NodeId id)
    {
        Node snapshot = Node(id);
        Graph.RemoveNodeInTransaction(Transaction, id);
        return snapshot;
    }

    public EdgeId AddEdge(string label, NodeId source, NodeId target, IReadOnlyDictionary<string, Property>? properties = null) =>
        Graph.AddEdgeInTransaction(Transaction, label, source, target, properties);
    public void UpdateEdge(Edge edge) => Graph.UpdateEdgeInTransaction(Transaction, edge);
    public Edge RemoveEdge(EdgeId id)
    {
        Edge snapshot = Edge(id);
        Graph.RemoveEdgeInTransaction(Transaction, id);
        return snapshot;
    }
}
