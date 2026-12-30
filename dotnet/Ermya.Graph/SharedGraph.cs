namespace Ermya.Graph;

/// <summary>A graph shared across threads through scoped native read and write guards.</summary>
public sealed class SharedGraph : IDisposable
{
    private readonly SharedGraphHandle handle;
    private readonly GraphCallbackGuard callbackGuard;
    private readonly GraphCallbackGuard sharedGuard = new();

    internal SharedGraph(SharedGraphHandle handle, GraphCallbackGuard callbackGuard)
    {
        this.handle = handle;
        this.callbackGuard = callbackGuard;
    }

    /// <summary>Runs a synchronous callback with a read-only view that expires on return.</summary>
    public T Read<T>(Func<GraphReadView, T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        return Use(graph => action(new GraphReadView(graph)), NativeMethods.ReadShared);
    }

    /// <summary>Runs a synchronous callback under an exclusive guard. The view expires on return.</summary>
    public T Write<T>(Func<Graph, T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        return Use(action, NativeMethods.WriteShared);
    }

    private T Use<T>(Func<Graph, T> action, Func<SharedGraphHandle, NativeMethods.SharedReceiver, ErmyaErrorCode> enter)
    {
        callbackGuard.EnsureOutsideCallback();
        ObjectDisposedException.ThrowIf(handle.IsClosed, this);
        return sharedGuard.Invoke(() =>
        {
            var result = new NativeResult<T>();
            ErmyaErrorCode status = enter(handle, borrowed => result.Capture(() =>
            {
                using var graph = new Graph(borrowed, callbackGuard, handle.Callbacks);
                return action(graph);
            }));
            return result.Read(status);
        });
    }

    public void Dispose()
    {
        callbackGuard.EnsureOutsideCallback();
        sharedGuard.EnsureOutsideCallback();
        handle.Dispose();
    }
}
