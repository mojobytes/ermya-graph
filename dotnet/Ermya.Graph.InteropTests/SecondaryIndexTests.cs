using Ermya.Graph;

internal static class SecondaryIndexTests
{
    internal static void Run()
    {
        using var graph = Graph.New();
        graph.EnableMvcc();
        NodeId existing = graph.AddNode("Existing");
        var index = new LabelIndex();
        graph.RegisterSecondaryIndex(index);
        if (!graph.LookupSecondaryIndex(index.Name, [8]).SequenceEqual([new IndexEntityId.Node(existing)]))
            throw new InvalidOperationException("The secondary index was not rebuilt from visible data.");
        using (var other = Graph.New())
        {
            other.AddNode("Other");
            Reject(() => other.RegisterSecondaryIndex(index), native: false);
            if (!graph.LookupSecondaryIndex(index.Name, [8]).SequenceEqual([new IndexEntityId.Node(existing)]))
                throw new InvalidOperationException("A second registration changed the owning graph's index.");
        }
        ulong txn = graph.BeginTransaction();
        NodeId staged = graph.AddNodeInTransaction(txn, "Pending");
        if (!graph.LookupSecondaryIndexInTransaction(txn, index.Name, [7]).SequenceEqual([new IndexEntityId.Node(staged)])
            || graph.LookupSecondaryIndex(index.Name, [7]).Count != 0)
            throw new InvalidOperationException("The secondary index did not respect transaction visibility.");
        graph.CommitTransaction(txn);
        if (!graph.LookupSecondaryIndex(index.Name, [7]).SequenceEqual([new IndexEntityId.Node(staged)]))
            throw new InvalidOperationException("Commit did not update the registered secondary index.");

        Reject(() => graph.RegisterSecondaryIndex(new LabelIndex()));
        using var shared = graph.Share();
        shared.Write(view =>
        {
            try
            {
                _ = Task.Run(() => shared.Read(read => read.NodeCount)).GetAwaiter().GetResult();
            }
            catch (InvalidOperationException)
            {
                return view.NodeCount;
            }
            throw new InvalidOperationException("The shared graph allowed a callback task to reacquire its guard.");
        });
        index.BeforeApply = () => _ = shared.Read(view => view.NodeCount);
        NodeId committed = shared.Write(view => view.AddNode("CommittedDespiteIndexError"));
        shared.Write(view =>
        {
            if (!view.NodeVisible(committed))
                throw new InvalidOperationException("Rejecting index reentry lost the committed graph mutation.");
            Reject(() => view.LookupSecondaryIndex(index.Name, [8]));
            return true;
        });
        if (index.ReentrantCallbackCalls != 1)
            throw new InvalidOperationException("The managed callback did not run through the transferred graph guard.");

        string path = Path.Combine(AppContext.BaseDirectory, $"secondary-index-{Guid.NewGuid():N}");
        try
        {
            NodeId node;
            EdgeId edge;
            var rebuilt = new LabelIndex();
            using (var disk = Graph.OpenWithSecondaryIndexes(path, [rebuilt]))
            {
                node = disk.AddNode("Source");
                edge = disk.AddEdge("IN", node, disk.AddNode("Target"));
                disk.Flush();
            }
            using var reopened = Graph.OpenWithSecondaryIndexes(path, [rebuilt]);
            if (!reopened.LookupSecondaryIndex(rebuilt.Name, [2]).SequenceEqual([new IndexEntityId.Edge(edge)])
                || !reopened.LookupSecondaryIndex(rebuilt.Name, [6]).Contains(new IndexEntityId.Node(node)))
                throw new InvalidOperationException("Reopening did not rebuild the managed secondary index for both entity types.");
        }
        finally
        {
            if (Directory.Exists(path))
                Directory.Delete(path, recursive: true);
        }
    }

    private static void Reject(Action action, bool native = true)
    {
        try
        {
            action();
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.SecondaryIndexError
            && (!native || error.Diagnostic?.Kind == ErmyaErrorKind.SecondaryIndex))
        {
            return;
        }
        throw new InvalidOperationException("Expected a secondary index error.");
    }

    private sealed class LabelIndex : ISecondaryIndex
    {
        private readonly Dictionary<IndexEntityId, byte> entities = [];
        public string Name => "label_length";
        public Action? BeforeApply { get; set; }
        public int ReentrantCallbackCalls { get; private set; }

        public void Clear() => entities.Clear();

        public void Apply(IndexEntity? before, IndexEntity? after)
        {
            if (BeforeApply is { } callback)
            {
                ReentrantCallbackCalls++;
                callback();
            }
            if (before is { } previous)
                entities.Remove(previous.Id);
            if (after is { } current)
                entities[current.Id] = Keys(current)[0].Span[0];
        }

        public IReadOnlyList<IndexEntityId> Lookup(ReadOnlyMemory<byte> key) =>
            entities.Where(item => key.Span.SequenceEqual(new byte[] { item.Value })).Select(item => item.Key).ToArray();

        public IReadOnlyList<ReadOnlyMemory<byte>> Keys(IndexEntity entity) =>
            [new byte[] { checked((byte)(entity switch
            {
                IndexEntity.Node(var node) => node.Label.Length,
                IndexEntity.Edge(var edge) => edge.Label.Length,
                _ => throw new InvalidOperationException("Unknown entity kind."),
            })) }];
    }
}
