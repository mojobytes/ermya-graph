using Ermya.Graph;
using System.Runtime.CompilerServices;

internal static class HookTests
{
    internal static void Run()
    {
        string root = Path.Combine(AppContext.BaseDirectory, $"hooks-{Guid.NewGuid():N}");
        try
        {
            bool reject = true;
            int attempts = 0;
            using (var graph = Graph.OpenWithHook(Path.Combine(root, "quota"), () =>
            {
                attempts++;
                if (reject)
                    throw new QuotaExceededException(100, 120);
            }))
            {
                if (attempts != 0)
                    throw new InvalidOperationException("The graph called its quota hook while opening.");
                try
                {
                    graph.AddNode("Refused");
                    throw new InvalidOperationException("A failed quota hook allowed a write.");
                }
                catch (ErmyaException error) when (error.Code == ErmyaErrorCode.QuotaExceeded
                    && error.Diagnostic?.Fields["limit_bytes"] is ErmyaDiagnosticValue.Unsigned(100)
                    && error.Diagnostic.Fields["current_bytes"] is ErmyaDiagnosticValue.Unsigned(120))
                {
                }
                if (graph.NodeCount != 0 || attempts != 1)
                    throw new InvalidOperationException("A refused quota write changed graph state.");
                reject = false;
                graph.AddNode("Allowed");
            }

            var causes = new List<FsyncCause>();
            var failures = new List<Exception>();
            using var observed = Graph.OpenWithWalObserver(Path.Combine(root, "wal"), (cause, duration) =>
            {
                if (duration < TimeSpan.Zero)
                    throw new InvalidOperationException("WAL sync duration was negative.");
                causes.Add(cause);
                throw new FormatException("observer");
            }, failures.Add);
            if (causes.Count != 0)
                throw new InvalidOperationException("Opening the graph fired its WAL observer.");
            NodeId node = observed.AddNode("Observed");
            if (observed.NodeLabel(node) != "Observed"
                || causes is not [FsyncCause.Individual] || failures is not [FormatException])
                throw new InvalidOperationException("The WAL observer changed the result of a persisted write.");

            observed.WithWalObserver((cause, duration) => causes.Add(cause), failures.Add);
            observed.BeginBatch();
            observed.AddNode("InBatch");
            observed.AddNode("InBatch");
            observed.EndBatch();
            if (causes is not [FsyncCause.Individual, FsyncCause.BatchClose(2)] || failures.Count != 1)
                throw new InvalidOperationException("The replacement observer missed WAL batching semantics.");

            string cyclePath = Path.Combine(root, "cycle");
            WeakReference cycle = AbandonGraphWithObserver(cyclePath);
            for (int attempt = 0; attempt < 3 && cycle.IsAlive; attempt++)
            {
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
            }
            if (cycle.IsAlive)
                throw new InvalidOperationException("A native observer kept its owning graph alive.");
            using var reopened = Graph.Open(cyclePath);
            if (reopened.NodeCount != 1)
                throw new InvalidOperationException("Finalization did not release a usable graph database.");
        }
        finally
        {
            if (Directory.Exists(root))
                Directory.Delete(root, recursive: true);
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference AbandonGraphWithObserver(string path)
    {
        Graph? graph = null;
        graph = Graph.OpenWithWalObserver(path, (_, _) => GC.KeepAlive(graph), _ => { });
        graph.AddNode("Cycle");
        graph.Flush();
        return new WeakReference(graph, trackResurrection: true);
    }
}
