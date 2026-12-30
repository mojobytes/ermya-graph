using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_nodes_by_label_and_property", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodesByLabelAndProperty(
        GraphHandle handle, ByteView label, ByteView key, in PropertyView value, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_nodes_by_label_and_property_range", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodesByLabelAndPropertyRange(
        GraphHandle handle, ByteView label, ByteView key, long lo, long hi, byte flags, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_max_node_by_property", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode MaxNodeByProperty(
        GraphHandle handle, ByteView label, ByteView key, IdsReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_nodes_by_label_without_property", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode NodesByLabelWithoutProperty(
        GraphHandle handle, ByteView label, ByteView key, IdsReceiver receive);
}

public sealed partial class Graph
{
    public IReadOnlyList<NodeId> NodesByLabelAndProperty(string label, string key, Property value)
    {
        ArgumentNullException.ThrowIfNull(value);
        using var buffer = new PinnedInputs();
        PropertyView view = buffer.EncodeValue(default, value);
        return PropertyIds(label, key,
            (labelBytes, keyBytes, receive) => NativeMethods.NodesByLabelAndProperty(handle, labelBytes, keyBytes, in view, receive));
    }

    /// <summary>Finds integer values in the half-open interval [lo, hi). Null bounds are open.</summary>
    public IReadOnlyList<NodeId> NodesByLabelAndPropertyRange(string label, string key, long? lo, long? hi)
    {
        byte flags = (byte)((lo.HasValue ? 1 : 0) | (hi.HasValue ? 2 : 0));
        return PropertyIds(label, key, (labelBytes, keyBytes, receive) =>
            NativeMethods.NodesByLabelAndPropertyRange(
                handle, labelBytes, keyBytes, lo.GetValueOrDefault(), hi.GetValueOrDefault(), flags, receive));
    }

    public NodeId? MaxNodeByProperty(string label, string key)
    {
        IReadOnlyList<NodeId> ids = PropertyIds(label, key, (labelBytes, keyBytes, receive) =>
            NativeMethods.MaxNodeByProperty(handle, labelBytes, keyBytes, receive));
        return ids.Count == 0 ? null : ids[0];
    }

    public IReadOnlyList<NodeId> NodesByLabelWithoutProperty(string label, string key) =>
        PropertyIds(label, key, (labelBytes, keyBytes, receive) =>
            NativeMethods.NodesByLabelWithoutProperty(handle, labelBytes, keyBytes, receive));

    private IReadOnlyList<NodeId> PropertyIds(
        string label, string key, Func<ByteView, ByteView, NativeMethods.IdsReceiver, ErmyaErrorCode> lookup)
    {
        EnsureUsable();
        using var buffer = new PinnedInputs();
        ByteView labelBytes = buffer.Pin(NativeUtf8.Encode(label));
        ByteView keyBytes = buffer.Pin(NativeUtf8.Encode(key));
        return ReceiveIds(receive => lookup(labelBytes, keyBytes, receive), static id => new NodeId(id));
    }
}
