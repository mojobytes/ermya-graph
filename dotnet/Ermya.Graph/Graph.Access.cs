namespace Ermya.Graph;

public sealed partial class Graph
{
    /// <summary>Executes a read-only statement over a provider with a stable view for the duration of the call.</summary>
    public static GqlResult ExecuteWithAccess(IGraphReadAccess access, GqlStatement statement,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong maxRows = 0, TimeSpan? timeout = null)
    {
        ArgumentNullException.ThrowIfNull(access);
        if (access is Graph native)
            return native.ExecuteRead(statement, parameters, null, maxRows, timeout);

        ArgumentNullException.ThrowIfNull(statement);
        ObjectDisposedException.ThrowIf(statement.Handle.IsClosed, statement);
        using var inputs = new PinnedInputs();
        GqlExecutionInput execution = PrepareExecution(inputs, parameters, null, maxRows, timeout);
        var rows = ReadGqlRows((receive, diagnostic) => AccessQuery(access, callback =>
            NativeMethods.ExecuteWithAccess(statement.Handle, execution, callback, receive, diagnostic)));
        return new GqlResult(rows, null);
    }

    internal GqlResult ExecuteRead(GqlStatement statement, IReadOnlyDictionary<string, GqlValue>? parameters,
        ulong? transaction, ulong maxRows, TimeSpan? timeout)
    {
        CheckStatement(statement);
        using var inputs = new PinnedInputs();
        GqlExecutionInput execution = PrepareExecution(inputs, parameters, transaction, maxRows, timeout);
        return new GqlResult(ReadGqlRows((receive, diagnostic) =>
            NativeMethods.ExecuteGqlRead(handle, statement.Handle, execution, receive, diagnostic)), null);
    }

    public AdjacencyPointer? AdjPointer(NodeId node)
    {
        EnsureUsable();
        var result = new NativeResult<AdjacencyPointer>();
        ErmyaErrorCode status = NativeMethods.ReadAdjPointer(handle, node.Value, (outgoing, incoming, flags) =>
            result.Capture(() => new((flags & 1) == 0 ? null : outgoing,
                (flags & 2) == 0 ? null : incoming)));
        return result.TryRead(status, out var pointer) ? pointer : null;
    }

    /// <summary>Pre-warms the cache with the current adjacency pages of this node.</summary>
    /// <remarks>Pass the pointer read from this node on this graph. A pointer whose pages differ from the current ones is rejected.</remarks>
    public void SetAdjPointer(NodeId node, AdjacencyPointer pointer)
    {
        ArgumentNullException.ThrowIfNull(pointer);
        EnsureUsable();
        byte flags = (byte)((pointer.OutgoingPage.HasValue ? 1 : 0) | (pointer.IncomingPage.HasValue ? 2 : 0));
        NativeMethods.CheckStatus(NativeMethods.WriteAdjPointer(handle, node.Value, pointer.OutgoingPage.GetValueOrDefault(),
            pointer.IncomingPage.GetValueOrDefault(), flags));
    }
}
