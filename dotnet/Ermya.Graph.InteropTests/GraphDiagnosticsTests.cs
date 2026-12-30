using Ermya.Graph;

internal static class GraphDiagnosticsTests
{
    internal static void Run(bool instrumentationEnabled)
    {
        using var graph = Graph.New();
        NodeId first = graph.AddNode("Source");
        NodeId last = graph.AddNode("Destination");
        EdgeId a = graph.AddEdge("ARC", first, last);
        EdgeId b = graph.AddEdge("ARC", last, first);
        if (graph.ReadEdgeEndpoints(a) != (first, last) || graph.ReadEdgeLabelHash(a) != graph.ReadEdgeLabelHash(b))
            throw new InvalidOperationException("The graph's native edge projections lost their endpoint or label data.");
        graph.RebuildIndexes();
        graph.VerifyAllPages();
        if (graph.ReusableOverflowPageCount > graph.OverflowPageCount || graph.PendingVersionChains != 0)
            throw new InvalidOperationException("An in-memory legacy graph has inconsistent diagnostics.");

        graph.SetBatchLimits(1, null);
        graph.BeginBatch();
        graph.AddNode("Accepted");
        try
        {
            graph.AddNode("Rejected");
            throw new InvalidOperationException("The batch exceeded its configured operation count.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.BatchLimitExceeded
            && error.Diagnostic is { Kind: ErmyaErrorKind.BatchLimitExceeded } batch
            && batch.Fields["kind"] is ErmyaDiagnosticValue.BatchLimit(BatchLimitKind.Operations)
            && batch.Fields["current"] is ErmyaDiagnosticValue.Unsigned(2)
            && batch.Fields["limit"] is ErmyaDiagnosticValue.Unsigned(1))
        {
        }
        graph.EndBatch();
        if (graph.NodesByLabel("Accepted").Count != 1 || graph.NodesByLabel("Rejected").Count != 0)
            throw new InvalidOperationException("Batch limit rejection changed earlier writes or accepted a later write.");

        graph.SetBatchLimits(null, 1);
        graph.BeginBatch();
        try
        {
            graph.AddNode("AboveByteCap");
            throw new InvalidOperationException("The batch exceeded its configured byte count.");
        }
        catch (ErmyaException error) when (error.Diagnostic is { Kind: ErmyaErrorKind.BatchLimitExceeded } batch
            && batch.Fields["kind"] is ErmyaDiagnosticValue.BatchLimit(BatchLimitKind.Bytes)
            && batch.Fields["current"] is ErmyaDiagnosticValue.Unsigned(var current) && current > 1
            && batch.Fields["limit"] is ErmyaDiagnosticValue.Unsigned(1)) { }
        graph.EndBatch();

        NodeId missing = new(ulong.MaxValue);
        try
        {
            graph.Node(missing);
            throw new InvalidOperationException("The graph found a missing ID.");
        }
        catch (ErmyaException error) when (error.Diagnostic is { Kind: ErmyaErrorKind.NodeNotFound } failure
            && failure.Fields["node_id"] is ErmyaDiagnosticValue.Unsigned(ulong.MaxValue))
        {
        }

        graph.EnableMvcc();
        ulong transaction = graph.BeginTransaction();
        EdgeId pending = graph.AddEdgeInTransaction(transaction, "Pending", first, last);
        if (!graph.IncomingEdgesByLabelInTransaction(transaction, last, "Pending").Select(edge => edge.Id).SequenceEqual([pending])
            || graph.IncomingEdgesByLabelInTransaction(transaction, last, "").Count != 0)
            throw new InvalidOperationException("Transactional incoming-edge projections lost their label filter.");
        graph.CommitTransaction(transaction);
        if (graph.PendingVersionChains == 0)
            throw new InvalidOperationException("The committed native delta chain was not visible in diagnostics.");
        graph.VacuumOnce();
        if (graph.PendingVersionChains != 0)
            throw new InvalidOperationException("Vacuum did not remove the committed native delta chain.");

        if (instrumentationEnabled)
        {
            if (graph.DataFilePageCounts is not { Nodes: > 0, Edges: > 0 })
                throw new InvalidOperationException("Native page instrumentation did not observe the graph.");
            graph.ResetPoolInstrumentation();
            if (graph.PoolInstrumentation is not { Hits: 0, Misses: 0, Evictions: 0 })
                throw new InvalidOperationException("The graph did not reset its native pool counters.");
        }
        else
        {
            try
            {
                _ = graph.PoolInstrumentation;
                throw new InvalidOperationException("The default native build unexpectedly exposed pool counters.");
            }
            catch (ErmyaException error) when (error.Code == ErmyaErrorCode.FeatureUnavailable)
            {
            }
        }
    }
}
