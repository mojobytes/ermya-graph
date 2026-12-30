using System.Runtime.InteropServices;

namespace Ermya.Graph;

public delegate void QuotaHook();

public sealed class QuotaExceededException(ulong limitBytes, ulong currentBytes)
    : Exception($"The quota is {limitBytes} bytes and the current size is {currentBytes} bytes.")
{
    public ulong LimitBytes { get; } = limitBytes;
    public ulong CurrentBytes { get; } = currentBytes;
}

public abstract record FsyncCause
{
    private FsyncCause() { }

    public sealed record Individual : FsyncCause;
    public sealed record BatchClose(ulong OpCount) : FsyncCause;
}

public delegate void WalObserver(FsyncCause cause, TimeSpan duration);

public sealed partial class Graph
{
    public static Graph OpenWithHook(string path, QuotaHook hook, GraphConfig? config = null)
    {
        ArgumentNullException.ThrowIfNull(hook);
        return OpenWithManagedHook(path, config, hook, null, null);
    }

    public static Graph OpenWithWalObserver(string path, WalObserver observe, Action<Exception> onError,
        GraphConfig? config = null)
    {
        ArgumentNullException.ThrowIfNull(observe);
        ArgumentNullException.ThrowIfNull(onError);
        return OpenWithManagedHook(path, config, null, observe, onError);
    }

    public Graph WithWalObserver(WalObserver observe, Action<Exception> onError)
    {
        ArgumentNullException.ThrowIfNull(observe);
        ArgumentNullException.ThrowIfNull(onError);
        EnsureUsable();
        var state = new ManagedHooks(callbackGuard, null, observe, onError);
        nint context = handle.LiveCallbacks.Register(state);
        byte accepted = 0;
        try
        {
            NativeMethods.CheckStatus(NativeMethods.SetWalObserver(handle, state.Callbacks,
                context, out accepted));
            return this;
        }
        finally
        {
            if (accepted == 0)
                PersistentCallbacks.ReleaseContext(context);
        }
    }

    private static Graph OpenWithManagedHook(string path, GraphConfig? config, QuotaHook? quota,
        WalObserver? observe, Action<Exception>? onError)
    {
        ArgumentException.ThrowIfNullOrEmpty(path);
        EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ByteView encoded = inputs.Pin(NativeUtf8.Encode(path));
        var settings = new GraphConfigView(config ?? new GraphConfig());
        var guard = new GraphCallbackGuard();
        var state = new ManagedHooks(guard, quota, observe, onError);
        var callbacks = new PersistentCallbacks();
        nint context = callbacks.Register(state);
        byte accepted = 0;
        try
        {
            ErmyaErrorCode status = NativeMethods.OpenWithHooks(encoded, in settings, state.Callbacks,
                context, out accepted, out GraphHandle graph);
            if (status != ErmyaErrorCode.Ok)
            {
                graph.Dispose();
                NativeMethods.CheckStatus(status);
            }
            graph.Callbacks = callbacks;
            return new Graph(graph, guard);
        }
        finally
        {
            if (accepted == 0)
                PersistentCallbacks.ReleaseContext(context);
        }
    }
}

internal sealed class ManagedHooks(GraphCallbackGuard guard, QuotaHook? quota, WalObserver? observe, Action<Exception>? onError)
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint CheckQuota(nint context, out ulong limit, out ulong current);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Observe(nint context, byte kind, ulong count, ulong ticks);

    private static readonly CheckQuota Check = CheckManagedQuota;
    private static readonly Observe Notify = ObserveWal;
    private static readonly nint QuotaPointer = Marshal.GetFunctionPointerForDelegate(Check);
    private static readonly nint ObservePointer = Marshal.GetFunctionPointerForDelegate(Notify);

    private readonly GraphCallbackGuard guard = guard;
    private readonly QuotaHook? quota = quota;
    private readonly WalObserver? observe = observe;
    private readonly Action<Exception>? onError = onError;

    internal GraphHooksView Callbacks => new(PersistentCallbacks.ReleasePointer, quota is null ? 0 : QuotaPointer,
        observe is null ? 0 : ObservePointer);

    private static uint CheckManagedQuota(nint context, out ulong limit, out ulong current)
    {
        limit = 0;
        current = 0;
        try
        {
            ManagedHooks state = State(context);
            return state.guard.Invoke(() =>
            {
                state.quota!();
                return 0u;
            });
        }
        catch (QuotaExceededException exceeded)
        {
            limit = exceeded.LimitBytes;
            current = exceeded.CurrentBytes;
            return 1;
        }
        catch (Exception)
        {
            return 2;
        }
    }

    private static void ObserveWal(nint context, byte kind, ulong count, ulong ticks)
    {
        try
        {
            ManagedHooks state = State(context);
            state.guard.Invoke(() =>
            {
                try
                {
                    FsyncCause cause = kind switch
                    {
                        0 => new FsyncCause.Individual(),
                        1 => new FsyncCause.BatchClose(count),
                        _ => throw new ErmyaException($"Unknown native WAL fsync cause ({kind})."),
                    };
                    state.observe!(cause, TimeSpan.FromTicks(checked((long)ticks)));
                }
                catch (Exception error)
                {
                    state.onError!(error);
                }
                return 0;
            });
        }
        catch (Exception)
        {
            // The observer and its diagnostic receiver cannot change the completed fsync.
        }
    }

    private static ManagedHooks State(nint context) => PersistentCallbacks.State<ManagedHooks>(context);
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GraphHooksView(nint release, nint quota, nint observe)
{
    private readonly nint release = release;
    private readonly nint quota = quota;
    private readonly nint observe = observe;
}

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_open_with_hooks", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OpenWithHooks(ByteView path, in GraphConfigView config,
        GraphHooksView callbacks, nint context, out byte accepted, out GraphHandle graph);

    [DllImport(Library, EntryPoint = "ermya_graph_set_wal_observer", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SetWalObserver(GraphHandle graph,
        GraphHooksView callbacks, nint context, out byte accepted);
}
