namespace Ermya.Graph;

public sealed partial class Graph
{
    public static Graph OpenWithSecondaryIndexes(string path, IReadOnlyList<ISecondaryIndex> indexes,
        GraphConfig? config = null)
    {
        ArgumentNullException.ThrowIfNull(indexes);
        Graph graph = Open(path, config);
        try
        {
            foreach (ISecondaryIndex index in indexes)
                graph.RegisterSecondaryIndex(index);
            return graph;
        }
        catch
        {
            graph.Dispose();
            throw;
        }
    }

    public void RegisterSecondaryIndex(ISecondaryIndex index)
    {
        ArgumentNullException.ThrowIfNull(index);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        ByteView name = inputs.Pin(NativeUtf8.Encode(index.Name));
        var state = new ManagedSecondaryIndex(index, callbackGuard);
        state.Reserve();
        nint context = 0;
        byte accepted = 0;
        try
        {
            context = handle.LiveCallbacks.Register(state, state.ReleaseReservation);
            NativeMethods.CheckStatus(NativeMethods.RegisterSecondaryIndex(handle, name,
                ManagedSecondaryIndex.Callbacks, context, out accepted));
        }
        finally
        {
            if (accepted == 0)
            {
                if (context == 0)
                    state.ReleaseReservation();
                else
                    PersistentCallbacks.ReleaseContext(context);
            }
        }
    }

    public IReadOnlyList<IndexEntityId> LookupSecondaryIndex(string name, ReadOnlySpan<byte> key) =>
        LookupIndex(name, key, null);

    public IReadOnlyList<IndexEntityId> LookupSecondaryIndexInTransaction(
        ulong transaction, string name, ReadOnlySpan<byte> key) => LookupIndex(name, key, transaction);

    private IReadOnlyList<IndexEntityId> LookupIndex(string name, ReadOnlySpan<byte> key, ulong? transaction)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        ByteView nameView = inputs.Pin(NativeUtf8.Encode(name));
        ByteView keyView = inputs.Pin(key.ToArray());
        var ids = new List<IndexEntityId>();
        var result = new NativeResult<List<IndexEntityId>>();
        ErmyaErrorCode status = NativeMethods.LookupSecondaryIndex(handle, nameView, keyView,
            transaction.GetValueOrDefault(), transaction.HasValue ? (byte)1 : (byte)0, (kind, id) => result.Capture(() =>
            {
                ids.Add(kind switch
                {
                    0 => new IndexEntityId.Node(new NodeId(id)),
                    1 => new IndexEntityId.Edge(new EdgeId(id)),
                    _ => throw new ErmyaException("The graph returned an unknown secondary-index entity kind."),
                });
                return ids;
            }));
        result.Check(status);
        return ids.AsReadOnly();
    }
}
