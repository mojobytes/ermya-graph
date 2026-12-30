namespace Ermya.Graph;

public sealed partial class Graph
{
    /// <summary>Runs a synchronous callback with a transaction snapshot while holding the native guard.</summary>
    public T WithTxnReadView<T>(ulong transaction, Func<TxnReadView, T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        return UseTxnView(transaction, graph => action(new TxnReadView(graph, transaction)), NativeMethods.WithTxnReadView);
    }

    /// <summary>Runs a synchronous callback with the transaction's read and write view under the native guard.</summary>
    public T WithTxnView<T>(ulong transaction, Func<TxnView, T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        return UseTxnView(transaction, graph => action(new TxnView(graph, transaction)), NativeMethods.WithTxnView);
    }

    private T UseTxnView<T>(ulong transaction, Func<Graph, T> action,
        Func<GraphHandle, ulong, NativeMethods.SharedReceiver, ErmyaErrorCode> enter)
    {
        EnsureUsable();
        return transactionScope.Invoke(() =>
        {
            var result = new NativeResult<T>();
            ErmyaErrorCode status = enter(handle, transaction, borrowed => result.Capture(() =>
            {
                using var graph = new Graph(borrowed, callbackGuard, handle.LiveCallbacks);
                return action(graph);
            }));
            return result.Read(status);
        });
    }

    internal IReadOnlyList<EdgeId> EdgesByLabelInTransaction(ulong txn, string label)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveIds(
            receive => NativeMethods.EdgesByLabelInTransaction(handle, txn, utf8, (nuint)utf8.Length, receive),
            static value => new EdgeId(value));
    }

    public bool MvccEnabled
    {
        get
        {
            EnsureUsable();
            NativeMethods.CheckStatus(NativeMethods.MvccEnabled(handle, out byte enabled));
            return enabled != 0;
        }
    }

    public void EnableMvcc()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.EnableMvcc(handle));
    }

    public ulong BeginTransaction()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.BeginTransaction(handle, out ulong txn));
        return txn;
    }

    public void CommitTransaction(ulong txn)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.CommitTransaction(handle, txn));
    }

    public void RollbackTransaction(ulong txn)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.RollbackTransaction(handle, txn));
    }

    public bool TransactionIsActive(ulong txn)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.TransactionIsActive(handle, txn, out byte active));
        return active != 0;
    }

    public NodeId AddNodeInTransaction(ulong txn, string label, IReadOnlyDictionary<string, Property>? properties = null)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = properties is null ? [] : buffers.Encode(properties);
        NativeMethods.CheckStatus(NativeMethods.AddNodeInTransaction(
            handle, txn, utf8, (nuint)utf8.Length, views, (nuint)views.Length, out ulong id));
        return new NodeId(id);
    }

    public Node NodeInTransaction(ulong txn, NodeId node) =>
        ReceiveNode(node, (handle, id, receive) => NativeMethods.NodeInTransaction(handle, txn, id, receive));

    public bool NodeVisible(NodeId id)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.NodeVisible(handle, id.Value, out byte visible));
        return visible != 0;
    }

    public bool NodeVisibleInTransaction(ulong txn, NodeId id)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.NodeVisibleInTransaction(handle, txn, id.Value, out byte visible));
        return visible != 0;
    }

    public nuint VacuumOnce()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.VacuumOnce(handle, out nuint count));
        return count;
    }

    public EdgeId AddEdgeInTransaction(
        ulong txn, string label, NodeId source, NodeId target, IReadOnlyDictionary<string, Property>? properties = null)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = properties is null ? [] : buffers.Encode(properties);
        NativeMethods.CheckStatus(NativeMethods.AddEdgeInTransaction(
            handle, txn, source.Value, target.Value, utf8, (nuint)utf8.Length, views, (nuint)views.Length, out ulong id));
        return new EdgeId(id);
    }

    public Edge EdgeInTransaction(ulong txn, EdgeId edge) =>
        ReceiveEdge(edge, (handle, id, receive) => NativeMethods.EdgeInTransaction(handle, txn, id, receive));

    public void UpdateNodeInTransaction(ulong txn, Node node)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(node);
        byte[] label = NativeUtf8.Encode(node.Label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = buffers.Encode(node.Properties);
        NativeMethods.CheckStatus(NativeMethods.UpdateNodeInTransaction(
            handle, txn, node.Id.Value, label, (nuint)label.Length, views, (nuint)views.Length));
    }

    public void UpdateEdgeInTransaction(ulong txn, Edge edge)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(edge);
        byte[] label = NativeUtf8.Encode(edge.Label);
        using var buffers = new PinnedInputs();
        PropertyView[] views = buffers.Encode(edge.Properties);
        NativeMethods.CheckStatus(NativeMethods.UpdateEdgeInTransaction(
            handle, txn, edge.Id.Value, edge.Source.Value, edge.Target.Value,
            label, (nuint)label.Length, views, (nuint)views.Length));
    }

    public void RemoveNodeInTransaction(ulong txn, NodeId node)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.RemoveNodeInTransaction(handle, txn, node.Value));
    }

    public void RemoveEdgeInTransaction(ulong txn, EdgeId edge)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.RemoveEdgeInTransaction(handle, txn, edge.Value));
    }

    public nuint NodeCountInTransaction(ulong txn)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.NodeCountInTransaction(handle, txn, out nuint count));
        return count;
    }

    public IReadOnlyList<NodeId> NodeIdsInTransaction(ulong txn) => ReceiveIds(
        receive => NativeMethods.NodeIdsInTransaction(handle, txn, receive),
        static value => new NodeId(value));

    public IReadOnlyList<NodeId> NodesByLabelInTransaction(ulong txn, string label)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveIds(
            receive => NativeMethods.NodesByLabelInTransaction(handle, txn, utf8, (nuint)utf8.Length, receive),
            static value => new NodeId(value));
    }

    public IReadOnlyList<Edge> OutgoingEdgesInTransaction(ulong txn, NodeId node) =>
        ReceiveEdges(receive => NativeMethods.OutgoingEdgesInTransaction(handle, txn, node.Value, receive));

    public IReadOnlyList<Edge> IncomingEdgesInTransaction(ulong txn, NodeId node) =>
        ReceiveEdges(receive => NativeMethods.IncomingEdgesInTransaction(handle, txn, node.Value, receive));

    public IReadOnlyList<Edge> OutgoingEdgesByLabelInTransaction(ulong txn, NodeId node, string label)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveEdges(receive =>
            NativeMethods.OutgoingEdgesByLabelInTransaction(handle, txn, node.Value, utf8, (nuint)utf8.Length, receive));
    }

    public IReadOnlyList<Edge> IncomingEdgesByLabelInTransaction(ulong txn, NodeId node, string label)
    {
        byte[] utf8 = NativeUtf8.Encode(label);
        return ReceiveEdges(receive =>
            NativeMethods.IncomingEdgesByLabelInTransaction(handle, txn, node.Value, utf8, (nuint)utf8.Length, receive));
    }

    public void SetTransactionMemoryCap(ulong? bytes)
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.SetTransactionMemoryCap(
            handle, bytes.HasValue ? (byte)1 : (byte)0, bytes.GetValueOrDefault()));
    }
}
