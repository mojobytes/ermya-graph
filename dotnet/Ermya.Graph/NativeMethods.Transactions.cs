using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_with_txn_read_view", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WithTxnReadView(GraphHandle handle, ulong txn, SharedReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_with_txn_view", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WithTxnView(GraphHandle handle, ulong txn, SharedReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_edges_by_label_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EdgesByLabelInTransaction(
        GraphHandle handle, ulong txn, byte[] label, nuint length, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_enable_mvcc", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EnableMvcc(GraphHandle handle);

    [DllImport(Library, EntryPoint = "ermya_graph_mvcc_enabled", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode MvccEnabled(GraphHandle handle, out byte enabled);

    [DllImport(Library, EntryPoint = "ermya_graph_begin_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode BeginTransaction(GraphHandle handle, out ulong txn);

    [DllImport(Library, EntryPoint = "ermya_graph_commit_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode CommitTransaction(GraphHandle handle, ulong txn);

    [DllImport(Library, EntryPoint = "ermya_graph_rollback_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RollbackTransaction(GraphHandle handle, ulong txn);

    [DllImport(Library, EntryPoint = "ermya_graph_transaction_is_active", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode TransactionIsActive(GraphHandle handle, ulong txn, out byte active);

    [DllImport(Library, EntryPoint = "ermya_graph_add_node_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AddNodeInTransaction(
        GraphHandle handle, ulong txn, byte[] label, nuint length,
        [In] PropertyView[] properties, nuint count, out ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_node_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeInTransaction(GraphHandle handle, ulong txn, ulong node, NodeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_node_visible", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeVisible(GraphHandle handle, ulong node, out byte visible);

    [DllImport(Library, EntryPoint = "ermya_graph_node_visible_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeVisibleInTransaction(GraphHandle handle, ulong txn, ulong node, out byte visible);

    [DllImport(Library, EntryPoint = "ermya_graph_vacuum_once", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode VacuumOnce(GraphHandle handle, out nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_add_edge_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode AddEdgeInTransaction(
        GraphHandle handle, ulong txn, ulong source, ulong target, byte[] label, nuint length,
        [In] PropertyView[] properties, nuint count, out ulong id);

    [DllImport(Library, EntryPoint = "ermya_graph_edge_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode EdgeInTransaction(GraphHandle handle, ulong txn, ulong edge, EdgeReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_update_node_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode UpdateNodeInTransaction(
        GraphHandle handle, ulong txn, ulong node, byte[] label, nuint length,
        [In] PropertyView[] properties, nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_update_edge_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode UpdateEdgeInTransaction(
        GraphHandle handle, ulong txn, ulong edge, ulong source, ulong target, byte[] label,
        nuint length, [In] PropertyView[] properties, nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_remove_node_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RemoveNodeInTransaction(GraphHandle handle, ulong txn, ulong node);

    [DllImport(Library, EntryPoint = "ermya_graph_remove_edge_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode RemoveEdgeInTransaction(GraphHandle handle, ulong txn, ulong edge);

    [DllImport(Library, EntryPoint = "ermya_graph_node_count_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeCountInTransaction(GraphHandle handle, ulong txn, out nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_node_ids_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodeIdsInTransaction(GraphHandle handle, ulong txn, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_nodes_by_label_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodesByLabelInTransaction(
        GraphHandle handle, ulong txn, byte[] label, nuint length, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_outgoing_edges_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OutgoingEdgesInTransaction(
        GraphHandle handle, ulong txn, ulong node, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_incoming_edges_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode IncomingEdgesInTransaction(
        GraphHandle handle, ulong txn, ulong node, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_outgoing_edges_by_label_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode OutgoingEdgesByLabelInTransaction(
        GraphHandle handle, ulong txn, ulong node, byte[] label, nuint length, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_incoming_edges_by_label_in_transaction", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode IncomingEdgesByLabelInTransaction(
        GraphHandle handle, ulong txn, ulong node, byte[] label, nuint length, AdjacencyReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_set_transaction_memory_cap", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SetTransactionMemoryCap(GraphHandle handle, byte hasCap, ulong cap);
}
