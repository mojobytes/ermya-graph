using Ermya.Graph;
using static TestAssertions;

internal static class TxnViewTests
{
    internal static void Run()
    {
        using var owner = Graph.New();
        try
        {
            owner.WithTxnReadView(1, view => view.NodeCount);
            throw new InvalidOperationException("A legacy graph opened a transaction view.");
        }
        catch (ErmyaException error) when (error.Diagnostic?.Kind == ErmyaErrorKind.MvccNotEnabled) { }
        owner.EnableMvcc();
        NodeId target = owner.AddNode("Target");
        ulong txn = owner.BeginTransaction();
        using var query = GqlStatement.Compile("MATCH (n:Pending) RETURN n");
        using var shared = owner.Share();
        TxnView? expiredWrite = null;
        var (node, edge) = shared.Write(graph => graph.WithTxnView(txn, view =>
        {
            expiredWrite = view;
            Expect<InvalidOperationException>(() => _ = graph.NodeCount);
            Task.Run(() => Expect<InvalidOperationException>(() => _ = graph.NodeCount)).GetAwaiter().GetResult();
            Task.Run(() => Expect<InvalidOperationException>(() => _ = view.NodeCount)).GetAwaiter().GetResult();
            NodeId node = view.AddNode("Pending");
            EdgeId edge = view.AddEdge("REL", node, target);
            EdgeId removed = view.AddEdge("Old", target, node);
            view.UpdateNode(new Node(node, "Pending", new Dictionary<string, Property> { ["changed"] = new Property.Boolean(true) }));
            view.UpdateEdge(view.Edge(edge) with { Properties = new Dictionary<string, Property> { ["changed"] = new Property.Boolean(true) } });
            if (view.RemoveEdge(removed).Label != "Old" || view.RemoveNode(view.AddNode("Remove")).Label != "Remove")
                throw new InvalidOperationException("The view lost the removed entity.");
            return (node, edge);
        }));
        Expect<ObjectDisposedException>(() => _ = expiredWrite!.NodeCount);
        TxnReadView? expiredRead = null;
        shared.Read(graph => graph.WithTxnReadView(txn, view =>
        {
            expiredRead = view;
            if (!view.NodeVisible(node) || !view.NodeExists(node) || view.NodeLabel(node) != "Pending"
                || !Equals(view.NodeProjected(node, []).Properties["changed"], new Property.Boolean(true))
                || !Equals(view.Edge(edge).Properties["changed"], new Property.Boolean(true))
                || view.NodeCount != 2 || view.EdgeCount != 0
                || !view.NodeIds().Contains(node) || !view.NodesByLabel("Pending").SequenceEqual([node])
                || view.EdgesByLabel("REL").Count != 0 || view.OutgoingEdgesByLabel(node, "REL").Single().Id != edge
                || view.OutgoingEdges(node).Single().Id != edge
                || view.IncomingEdgesByLabel(target, "REL").Single().Id != edge
                || view.IncomingEdges(target).Single().Id != edge
                || view.Query(query).Rows.Count != 1)
                throw new InvalidOperationException("The view did not preserve the native transaction snapshot.");
            if (view is IGraphAccess)
                throw new InvalidOperationException("A read view advertises the write contract.");
            return 0;
        }));
        Expect<ObjectDisposedException>(() => expiredRead!.Node(node));
        shared.Read(view =>
        {
            if (view.NodeExists(node))
                throw new InvalidOperationException("The pending node escaped the transaction.");
            return 0;
        });
        shared.Write(graph =>
        {
            graph.CommitTransaction(txn);
            try
            {
                graph.WithTxnView(txn, view => view.NodeCount);
                throw new InvalidOperationException("An inactive transaction opened a view.");
            }
            catch (ErmyaException error) when (error.Code == ErmyaErrorCode.TransactionNotActive
                && error.Diagnostic is { Kind: ErmyaErrorKind.TxnNotActive } diagnostic
                && diagnostic.Fields["txn_id"] is ErmyaDiagnosticValue.Unsigned(var id) && id == txn) { }
            if (!graph.NodeExists(node))
                throw new InvalidOperationException("The scoped write did not commit.");
            return 0;
        });
    }
}
