using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal sealed class ManagedSecondaryIndex(ISecondaryIndex index, GraphCallbackGuard guard)
{
    private static readonly Clear Reset = ClearIndex;
    private static readonly Apply Change = ApplyChange;
    private static readonly Lookup Find = LookupKey;
    private static readonly Keys SelectKeys = EntityKeys;
    private static readonly ConditionalWeakTable<ISecondaryIndex, ManagedSecondaryIndex> Registrations = new();

    internal static readonly IndexCallbacks Callbacks = new(
        PersistentCallbacks.ReleasePointer, Marshal.GetFunctionPointerForDelegate(Reset),
        Marshal.GetFunctionPointerForDelegate(Change), Marshal.GetFunctionPointerForDelegate(Find),
        Marshal.GetFunctionPointerForDelegate(SelectKeys));

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint Clear(nint context);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint Apply(nint context, nint before, nint after);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint Lookup(nint context, ByteView key, nint sink, nint emit);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint Keys(nint context, nint entity, nint sink, nint emit);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint EmitId(nint sink, byte kind, ulong id);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint EmitKey(nint sink, ByteView key);

    private readonly ISecondaryIndex index = index;
    private readonly GraphCallbackGuard guard = guard;

    internal void Reserve()
    {
        if (!Registrations.TryAdd(index, this))
            throw new ErmyaException("This secondary index instance is already registered.", ErmyaErrorCode.SecondaryIndexError);
    }

    internal void ReleaseReservation() => Registrations.Remove(index);

    private static uint Dispatch(nint context, Action<ISecondaryIndex> action)
    {
        try
        {
            var state = PersistentCallbacks.State<ManagedSecondaryIndex>(context);
            return state.guard.Invoke(() =>
            {
                action(state.index);
                return 0u;
            });
        }
        catch (Exception)
        {
            return 1;
        }
    }

    private static uint ClearIndex(nint context) => Dispatch(context, static current => current.Clear());

    private static uint ApplyChange(nint context, nint before, nint after) => Dispatch(context,
        current => current.Apply(CopyOptional(before), CopyOptional(after)));

    private static uint LookupKey(nint context, ByteView key, nint sink, nint emit) => Dispatch(context, current =>
    {
        EmitId receive = Marshal.GetDelegateForFunctionPointer<EmitId>(emit);
        foreach (IndexEntityId id in current.Lookup(key.Copy()))
        {
            uint status = id switch
            {
                IndexEntityId.Node node => receive(sink, 0, node.Value.Value),
                IndexEntityId.Edge edge => receive(sink, 1, edge.Value.Value),
                _ => 1,
            };
            if (status != 0)
                throw new ErmyaException("The graph rejected a secondary-index entity ID.");
        }
    });

    private static uint EntityKeys(nint context, nint entity, nint sink, nint emit) => Dispatch(context, current =>
    {
        EmitKey receive = Marshal.GetDelegateForFunctionPointer<EmitKey>(emit);
        foreach (ReadOnlyMemory<byte> key in current.Keys(CopyOptional(entity)
            ?? throw new ErmyaException("Expected a secondary-index entity.")))
        {
            using var inputs = new PinnedInputs();
            if (receive(sink, inputs.Pin(key.ToArray())) != 0)
                throw new ErmyaException("The graph rejected a secondary-index key.");
        }
    });

    private static IndexEntity? CopyOptional(nint address) =>
        address == 0 ? null : Marshal.PtrToStructure<IndexEntityView>(address).Copy();
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct IndexCallbacks(nint release, nint clear, nint apply, nint lookup, nint keys)
{
    private readonly nint release = release;
    private readonly nint clear = clear;
    private readonly nint apply = apply;
    private readonly nint lookup = lookup;
    private readonly nint keys = keys;
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct IndexEntityView
{
    private readonly ulong id;
    private readonly ulong source;
    private readonly ulong target;
    private readonly ByteView label;
    private readonly nint properties;
    private readonly nuint count;
    private readonly byte kind;

    internal IndexEntity Copy() => kind switch
    {
        0 => new IndexEntity.Node(new Node(new NodeId(id), NativeUtf8.Decode(label),
            NativeProperties.Copy(properties, count))),
        1 => new IndexEntity.Edge(new Edge(new EdgeId(id), NativeUtf8.Decode(label), new NodeId(source),
            new NodeId(target), NativeProperties.Copy(properties, count))),
        _ => throw new ErmyaException("The embedded engine returned an unknown index entity kind."),
    };
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint IndexIdReceiver(byte kind, ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_register_secondary_index", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RegisterSecondaryIndex(GraphHandle graph, ByteView name,
        IndexCallbacks callbacks, nint context, out byte accepted);

    [DllImport(Library, EntryPoint = "ermya_graph_lookup_secondary_index", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode LookupSecondaryIndex(GraphHandle graph, ByteView name, ByteView key,
        ulong transaction, byte hasTransaction, IndexIdReceiver receive);
}
