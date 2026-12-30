using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed partial class Graph
{
    /// <summary>Adds a node with the given label and empty properties.</summary>
    public NodeId AddNode(string label)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(label);
        byte[] utf8 = NativeUtf8.Encode(label);
        NativeMethods.CheckStatus(NativeMethods.AddNode(handle, utf8, (nuint)utf8.Length, out ulong id));
        return new NodeId(id);
    }

    public NodeId AddNode(string label, IReadOnlyDictionary<string, Property> properties)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(label);
        ArgumentNullException.ThrowIfNull(properties);
        byte[] utf8 = NativeUtf8.Encode(label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = buffers.Encode(properties);
        NativeMethods.CheckStatus(NativeMethods.AddNodeWithProperties(
            handle, utf8, (nuint)utf8.Length, views, (nuint)views.Length, out ulong id));
        return new NodeId(id);
    }

    public Node Node(NodeId id) => ReceiveNode(id, NativeMethods.Node);

    public Node RemoveNode(NodeId id) => ReceiveNode(id, NativeMethods.RemoveNode);

    private Node ReceiveNode(NodeId id, Func<GraphHandle, ulong, NativeMethods.NodeReceiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        var result = new NativeResult<Node>();
        ErmyaErrorCode status = read(handle, id.Value, (label, properties, count) =>
            result.Capture(() => new Node(id, NativeUtf8.Decode(label), NativeProperties.Copy(properties, count))));
        return result.Read(status);
    }

    public EdgeId AddEdge(
        string label, NodeId source, NodeId target, IReadOnlyDictionary<string, Property>? properties = null)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(label);
        byte[] utf8 = NativeUtf8.Encode(label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = properties is null ? [] : buffers.Encode(properties);
        NativeMethods.CheckStatus(NativeMethods.AddEdge(
            handle, utf8, (nuint)utf8.Length, source.Value, target.Value, views, (nuint)views.Length, out ulong id));
        return new EdgeId(id);
    }

    public Edge Edge(EdgeId id) => ReceiveEdge(id, NativeMethods.Edge);

    public Edge RemoveEdge(EdgeId id) => ReceiveEdge(id, NativeMethods.RemoveEdge);

    private Edge ReceiveEdge(EdgeId id, Func<GraphHandle, ulong, NativeMethods.EdgeReceiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        var result = new NativeResult<Edge>();
        ErmyaErrorCode status = read(handle, id.Value, (source, target, label, properties, count) =>
            result.Capture(() => new Edge(id, NativeUtf8.Decode(label), new NodeId(source), new NodeId(target),
                NativeProperties.Copy(properties, count))));
        return result.Read(status);
    }

    public string NodeLabel(NodeId id)
    {
        EnsureUsable();
        var result = new NativeResult<string>();
        ErmyaErrorCode status = NativeMethods.NodeLabel(handle, id.Value, (bytes, length) =>
            result.Capture(() => NativeUtf8.Decode(new ByteView(bytes, length))));
        return result.Read(status);
    }

    /// <summary>Replaces the label and properties of the node identified by the snapshot.</summary>
    public void UpdateNode(Node node)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(node);
        byte[] label = NativeUtf8.Encode(node.Label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = buffers.Encode(node.Properties);
        NativeMethods.CheckStatus(NativeMethods.UpdateNode(
            handle, node.Id.Value, label, (nuint)label.Length, views, (nuint)views.Length));
    }

    /// <summary>Replaces an edge's label and properties. Its endpoints must match the stored edge.</summary>
    public void UpdateEdge(Edge edge)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(edge);
        byte[] label = NativeUtf8.Encode(edge.Label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = buffers.Encode(edge.Properties);
        NativeMethods.CheckStatus(NativeMethods.UpdateEdge(
            handle, edge.Id.Value, edge.Source.Value, edge.Target.Value,
            label, (nuint)label.Length, views, (nuint)views.Length));
    }

    public IReadOnlyList<NodeId> NodeIds() => ReceiveIds(
        receive => NativeMethods.NodeIds(handle, receive),
        static value => new NodeId(value));

    public IReadOnlyList<NodeId> NodesByLabel(string label)
    {
        ArgumentNullException.ThrowIfNull(label);
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveIds(
            receive => NativeMethods.NodesByLabel(handle, utf8, (nuint)utf8.Length, receive),
            static value => new NodeId(value));
    }

    public IReadOnlyList<EdgeId> EdgesByLabel(string label)
    {
        ArgumentNullException.ThrowIfNull(label);
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveIds(
            receive => NativeMethods.EdgesByLabel(handle, utf8, (nuint)utf8.Length, receive),
            static value => new EdgeId(value));
    }

    public Node NodeProjected(NodeId id, IReadOnlyList<string> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        EnsureUsable();
        using var buffers = new PinnedInputs();
        ByteView[] views = keys.Select(key => buffers.Pin(NativeUtf8.Encode(key))).ToArray();
        return ReceiveNode(id, (native, node, receive) =>
            NativeMethods.NodeProjected(native, node, views, (nuint)views.Length, receive));
    }

    public IReadOnlyList<Edge> OutgoingEdges(NodeId node) =>
        ReceiveEdges(receive => NativeMethods.OutgoingEdges(handle, node.Value, receive));

    public IReadOnlyList<Edge> IncomingEdges(NodeId node) =>
        ReceiveEdges(receive => NativeMethods.IncomingEdges(handle, node.Value, receive));

    public IReadOnlyList<Edge> OutgoingEdgesByLabel(NodeId node, string label) =>
        ReceiveEdgesByLabel(node, label, NativeMethods.OutgoingEdgesByLabel);

    public IReadOnlyList<Edge> IncomingEdgesByLabel(NodeId node, string label) =>
        ReceiveEdgesByLabel(node, label, NativeMethods.IncomingEdgesByLabel);

    public IReadOnlyList<Edge> EdgesBetween(NodeId source, NodeId target, string label)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveEdges(receive =>
            NativeMethods.EdgesBetween(handle, source.Value, target.Value, utf8, (nuint)utf8.Length, receive));
    }

    public bool HasEdge(NodeId source, NodeId target, string label)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(label);
        NativeMethods.CheckStatus(NativeMethods.HasEdge(
            handle, source.Value, target.Value, utf8, (nuint)utf8.Length, out byte exists));
        return exists != 0;
    }

    public bool NodeExists(NodeId id)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.NodeExists(handle, id.Value, out byte exists));
        return exists != 0;
    }

    public IReadOnlyList<string> NodeLabels() => ReceiveLabels(NativeMethods.NodeLabels);

    public IReadOnlyList<string> EdgeTypes() => ReceiveLabels(NativeMethods.EdgeTypes);

    private IReadOnlyList<string> ReceiveLabels(Func<GraphHandle, NativeMethods.Utf8Receiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        var labels = new List<string>();
        var result = new NativeResult<List<string>>();
        ErmyaErrorCode status = read(handle, (bytes, length) => result.Capture(() =>
        {
            labels.Add(NativeUtf8.Decode(new ByteView(bytes, length)));
            return labels;
        }));
        result.Check(status);
        return labels;
    }

    private IReadOnlyList<Edge> ReceiveEdgesByLabel(
        NodeId node, string label,
        Func<GraphHandle, ulong, byte[], nuint, NativeMethods.AdjacencyReceiver, ErmyaErrorCode> read)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveEdges(receive => read(handle, node.Value, utf8, (nuint)utf8.Length, receive));
    }

    private IReadOnlyList<Edge> ReceiveEdges(Func<NativeMethods.AdjacencyReceiver, ErmyaErrorCode> read)
    {
        EnsureUsable();
        return ReadEdges(read);
    }

    private static IReadOnlyList<Edge> ReadEdges(Func<NativeMethods.AdjacencyReceiver, ErmyaErrorCode> read)
    {
        var edges = new List<Edge>();
        var result = new NativeResult<List<Edge>>();
        ErmyaErrorCode status = read((id, source, target, label, properties, count) =>
            result.Capture(() =>
            {
                edges.Add(new Edge(new EdgeId(id), NativeUtf8.Decode(label), new NodeId(source), new NodeId(target),
                    NativeProperties.Copy(properties, count)));
                return edges;
            }));
        result.Check(status);
        return edges;
    }

    private T[] ReceiveIds<T>(Func<NativeMethods.IdsReceiver, ErmyaErrorCode> read, Func<ulong, T> convert)
    {
        EnsureUsable();
        return ReadIds(read, convert);
    }

    private static T[] ReadIds<T>(Func<NativeMethods.IdsReceiver, ErmyaErrorCode> read, Func<ulong, T> convert)
    {
        var result = new NativeResult<T[]>();
        ErmyaErrorCode status = read((values, count) => result.Capture(() => CopyIds(values, count, convert)));
        return result.Read(status);
    }

    internal static T[] CopyIds<T>(nint values, nuint count, Func<ulong, T> convert)
    {
        if (count == 0)
            return [];

        var ids = new long[checked((int)count)];
        Marshal.Copy(values, ids, 0, ids.Length);
        return Array.ConvertAll(ids, id => convert(unchecked((ulong)id)));
    }
}
