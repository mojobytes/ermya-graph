using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace Ermya.Graph;

internal sealed class GraphHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private GraphHandle() : base(ownsHandle: true) { }

    internal GraphHandle(nint borrowed, PersistentCallbacks callbacks) : base(ownsHandle: false)
    {
        Callbacks = callbacks;
        SetHandle(borrowed);
    }

    internal PersistentCallbacks? Callbacks { get; set; } = new();
    internal PersistentCallbacks LiveCallbacks => Callbacks ?? throw new ObjectDisposedException(nameof(GraphHandle));

    protected override bool ReleaseHandle()
    {
        NativeMethods.Free(handle);
        GC.KeepAlive(Callbacks);
        Callbacks = null;
        return true;
    }
}

internal sealed class SharedGraphHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private SharedGraphHandle() : base(ownsHandle: true) { }

    internal PersistentCallbacks Callbacks { get; set; } = new();

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreeShared(handle);
        GC.KeepAlive(Callbacks);
        return true;
    }
}

internal static partial class NativeMethods
{
    private const string Library = "ermya_graph_ffi";

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint Utf8Receiver(nint bytes, nuint length);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint NodeReceiver(ByteView label, nint properties, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint EdgeReceiver(ulong source, ulong target, ByteView label, nint properties, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint IdsReceiver(nint values, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint AdjacencyReceiver(
        ulong id, ulong source, ulong target, ByteView label, nint properties, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint SharedReceiver(nint graph);

    [DllImport(Library, EntryPoint = "ermya_graph_abi_version", CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint AbiVersion();

    [DllImport(Library, EntryPoint = "ermya_graph_new", CallingConvention = CallingConvention.Cdecl)]
    internal static extern GraphHandle New();

    [DllImport(Library, EntryPoint = "ermya_graph_open", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Open(
        byte[] path, nuint length, in GraphConfigView config, out GraphHandle handle);

    [DllImport(Library, EntryPoint = "ermya_graph_flush", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Flush(GraphHandle handle);

    [DllImport(Library, EntryPoint = "ermya_graph_begin_batch", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode BeginBatch(GraphHandle handle);

    [DllImport(Library, EntryPoint = "ermya_graph_end_batch", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EndBatch(GraphHandle handle);

    [DllImport(Library, EntryPoint = "ermya_graph_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void Free(nint handle);

    [DllImport(Library, EntryPoint = "ermya_graph_node_count", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadNodeCount(GraphHandle handle, out nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_edge_count", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadEdgeCount(GraphHandle handle, out nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_add_node", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AddNode(GraphHandle handle, byte[] label, nuint length, out ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_add_node_with_properties", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AddNodeWithProperties(
        GraphHandle handle, byte[] label, nuint length, [In] PropertyView[] properties,
        nuint propertyCount, out ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_node_label", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeLabel(GraphHandle handle, ulong id, Utf8Receiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_node", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Node(GraphHandle handle, ulong id, NodeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_remove_node", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RemoveNode(GraphHandle handle, ulong id, NodeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_add_edge", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AddEdge(
        GraphHandle handle, byte[] label, nuint length, ulong source, ulong target,
        [In] PropertyView[] properties, nuint propertyCount, out ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_edge", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Edge(GraphHandle handle, ulong id, EdgeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_remove_edge", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RemoveEdge(GraphHandle handle, ulong id, EdgeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_update_node", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode UpdateNode(
        GraphHandle handle, ulong id, byte[] label, nuint length, [In] PropertyView[] properties, nuint propertyCount);

    [DllImport(Library, EntryPoint = "ermya_graph_update_edge", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode UpdateEdge(
        GraphHandle handle, ulong id, ulong source, ulong target, byte[] label, nuint length,
        [In] PropertyView[] properties, nuint propertyCount);

    [DllImport(Library, EntryPoint = "ermya_graph_node_ids", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeIds(GraphHandle handle, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_nodes_by_label", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodesByLabel(GraphHandle handle, byte[] label, nuint length, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_edges_by_label", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EdgesByLabel(GraphHandle handle, byte[] label, nuint length, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_node_projected", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeProjected(
        GraphHandle handle, ulong id, [In] ByteView[] keys, nuint count, NodeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_outgoing_edges", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OutgoingEdges(GraphHandle handle, ulong node, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_incoming_edges", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode IncomingEdges(GraphHandle handle, ulong node, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_outgoing_edges_by_label", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OutgoingEdgesByLabel(
        GraphHandle handle, ulong node, byte[] label, nuint length, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_incoming_edges_by_label", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode IncomingEdgesByLabel(
        GraphHandle handle, ulong node, byte[] label, nuint length, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_edges_between", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EdgesBetween(
        GraphHandle handle, ulong source, ulong target, byte[] label, nuint length, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_has_edge", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode HasEdge(
        GraphHandle handle, ulong source, ulong target, byte[] label, nuint length, out byte exists);

    [DllImport(Library, EntryPoint = "ermya_graph_node_exists", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeExists(GraphHandle handle, ulong id, out byte exists);

    [DllImport(Library, EntryPoint = "ermya_graph_node_labels", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeLabels(GraphHandle handle, Utf8Receiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_edge_types", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EdgeTypes(GraphHandle handle, Utf8Receiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_share", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode Share(GraphHandle graph, out SharedGraphHandle shared);

    [DllImport(Library, EntryPoint = "ermya_shared_graph_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreeShared(nint handle);

    [DllImport(Library, EntryPoint = "ermya_shared_graph_read", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadShared(SharedGraphHandle handle, SharedReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_shared_graph_write", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WriteShared(SharedGraphHandle handle, SharedReceiver receive);

    internal static void CheckStatus(ErmyaErrorCode status)
    {
        if (status != ErmyaErrorCode.Ok)
            throw ErrorFor(status);
    }
}
