namespace Ermya.Graph;

/// <summary>An embedded Ermya graph. Dispose it to release the native engine.</summary>
public sealed partial class Graph : IDisposable, IGraphAccess
{
    private const uint SupportedAbiVersion = 3;
    private readonly GraphHandle handle;
    private readonly GraphCallbackGuard callbackGuard;
    private readonly GraphCallbackGuard transactionScope = new();

    private readonly Thread? callbackThread;

    private Graph(GraphHandle handle, GraphCallbackGuard? callbackGuard = null)
    {
        this.handle = handle;
        this.callbackGuard = callbackGuard ?? new();
    }

    internal Graph(nint borrowed, GraphCallbackGuard callbackGuard, PersistentCallbacks callbacks)
    {
        handle = new GraphHandle(borrowed, callbacks);
        this.callbackGuard = callbackGuard;
        callbackThread = Thread.CurrentThread;
    }

    private void EnsureUsable()
    {
        callbackGuard.EnsureOutsideCallback();
        transactionScope.EnsureOutsideCallback();
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        if (callbackThread is not null && callbackThread != Thread.CurrentThread)
            throw new InvalidOperationException("A shared graph view is confined to its callback thread.");
    }

    /// <summary>Transfers graph ownership to a shared graph.</summary>
    public SharedGraph Share()
    {
        EnsureUsable();
        if (callbackThread is not null)
            throw new InvalidOperationException("A borrowed graph cannot transfer ownership.");

        PersistentCallbacks callbacks = handle.LiveCallbacks;
        ErmyaErrorCode status = NativeMethods.Share(handle, out SharedGraphHandle shared);
        if (status != ErmyaErrorCode.Ok)
        {
            shared.Dispose();
            NativeMethods.CheckStatus(status);
        }
        shared.Callbacks = callbacks;
        Dispose();
        return new SharedGraph(shared, callbackGuard);
    }

    /// <summary>Creates a new in-memory graph.</summary>
    public static Graph New()
    {
        EnsureCompatibleAbi();

        GraphHandle handle = NativeMethods.New();
        if (handle.IsInvalid)
        {
            handle.Dispose();
            throw new InvalidOperationException("The embedded engine could not create the graph.");
        }

        return new Graph(handle);
    }

    /// <summary>Opens a persisted graph directory with the specified configuration.</summary>
    public static Graph Open(string path, GraphConfig? config = null)
    {
        ArgumentException.ThrowIfNullOrEmpty(path);
        EnsureCompatibleAbi();
        byte[] utf8 = NativeUtf8.Encode(path);
        var options = new GraphConfigView(config ?? new GraphConfig());
        ErmyaErrorCode status = NativeMethods.Open(utf8, (nuint)utf8.Length, in options, out GraphHandle handle);
        if (status != ErmyaErrorCode.Ok)
        {
            handle.Dispose();
            NativeMethods.CheckStatus(status);
        }
        return new Graph(handle);
    }

    internal static void EnsureCompatibleAbi()
    {
        uint abiVersion = NativeMethods.AbiVersion();
        if (abiVersion != SupportedAbiVersion)
            throw new NotSupportedException($"Expected Ermya Graph ABI {SupportedAbiVersion}, found {abiVersion}.");
    }

    /// <summary>Flushes pending graph changes through the native engine.</summary>
    public void Flush()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.Flush(handle));
    }

    /// <summary>Starts a graph-wide batch. Call EndBatch for each successful begin.</summary>
    public void BeginBatch()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.BeginBatch(handle));
    }

    /// <summary>Closes a batch. Closing the outermost batch can flush the WAL.</summary>
    public void EndBatch()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.EndBatch(handle));
    }

    public nuint NodeCount
    {
        get
        {
            EnsureUsable();
            NativeMethods.CheckStatus(NativeMethods.ReadNodeCount(handle, out nuint count));
            return count;
        }
    }

    public nuint EdgeCount
    {
        get
        {
            EnsureUsable();
            NativeMethods.CheckStatus(NativeMethods.ReadEdgeCount(handle, out nuint count));
            return count;
        }
    }

    public void Dispose()
    {
        callbackGuard.EnsureOutsideCallback();
        transactionScope.EnsureOutsideCallback();
        handle.Dispose();
        if (callbackThread is not null)
            handle.Callbacks = null;
    }
}
