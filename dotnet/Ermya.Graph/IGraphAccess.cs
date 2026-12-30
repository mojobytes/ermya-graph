namespace Ermya.Graph;

public sealed record AdjacencyPointer(uint? OutgoingPage, uint? IncomingPage);

/// <summary>Read operations available to the native query engine during a synchronous call.</summary>
public interface IGraphReadAccess
{
    IReadOnlyList<NodeId> NodeIds();
    IReadOnlyList<NodeId> NodesByLabel(string label);
    Node Node(NodeId id);
    string NodeLabel(NodeId id) => Node(id).Label;
    Node NodeProjected(NodeId id, IReadOnlyList<string> keys);
    bool NodeExists(NodeId id);
    bool NodeVisible(NodeId id) => NodeExists(id);
    nuint NodeCount { get; }

    IReadOnlyList<EdgeId> EdgesByLabel(string label);
    Edge Edge(EdgeId id);
    nuint EdgeCount { get; }
    IReadOnlyList<Edge> OutgoingEdges(NodeId node);
    IReadOnlyList<Edge> IncomingEdges(NodeId node);

    IReadOnlyList<NodeId> NodesByLabelAndProperty(string label, string key, Property value) =>
        NodesByLabel(label).Where(id => EqualProperty(TryGetProperty(id, key), value)).ToArray();

    IReadOnlyList<NodeId> NodesByLabelAndPropertyRange(string label, string key, long? lo, long? hi) =>
        NodesByLabel(label).Where(id => TryGetProperty(id, key) is Property.Integer(var number)
            && (lo is null || number >= lo.Value) && (hi is null || number < hi.Value)).ToArray();

    NodeId? MaxNodeByProperty(string label, string key) =>
        NodesByLabel(label).Select(id => (Id: id, Value: TryGetProperty(id, key)))
            .Where(item => item.Value is Property.Integer)
            .OrderByDescending(item => ((Property.Integer)item.Value!).Value).ThenBy(item => item.Id.Value)
            .Select(item => (NodeId?)item.Id).FirstOrDefault();

    IReadOnlyList<NodeId> NodesByLabelWithoutProperty(string label, string key) =>
        NodesByLabel(label).Where(id => TryGetNode(id) is { } node && !node.Properties.ContainsKey(key)).ToArray();

    IReadOnlyList<Edge> OutgoingEdgesByLabel(NodeId node, string label) =>
        OutgoingEdges(node).Where(edge => edge.Label == label).ToArray();

    IReadOnlyList<Edge> IncomingEdgesByLabel(NodeId node, string label) =>
        IncomingEdges(node).Where(edge => edge.Label == label).ToArray();

    private Node? TryGetNode(NodeId id)
    {
        try
        {
            return Node(id);
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.NodeNotFound)
        {
            return null;
        }
    }

    private Property? TryGetProperty(NodeId id, string key) =>
        TryGetNode(id)?.Properties.GetValueOrDefault(key);

    private static bool EqualProperty(Property? actual, Property expected) => (actual, expected) switch
    {
        (Property.Bytes left, Property.Bytes right) => left.Value.Span.SequenceEqual(right.Value.Span),
        (Property.Float left, Property.Float right) => left.Value == right.Value,
        _ => actual == expected,
    };
}

/// <summary>Full graph access with mutation and adjacency administration.</summary>
public interface IGraphAccess : IGraphReadAccess
{
    NodeId AddNode(string label, IReadOnlyDictionary<string, Property> properties);
    void UpdateNode(Node node);
    Node RemoveNode(NodeId id);

    EdgeId AddEdge(string label, NodeId source, NodeId target, IReadOnlyDictionary<string, Property>? properties);
    void UpdateEdge(Edge edge);
    Edge RemoveEdge(EdgeId id);

    AdjacencyPointer? AdjPointer(NodeId node) => null;
    void SetAdjPointer(NodeId node, AdjacencyPointer pointer) { }
}
