using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal enum AccessOperation : byte
{
    NodeIds, NodesByLabel, Node, NodeLabel, NodeProjected, NodeExists, NodeVisible, NodeCount,
    EdgesByLabel, Edge, EdgeCount, Outgoing, Incoming, Equal, Range, Max, Without, OutgoingByLabel, IncomingByLabel,
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct AccessRequest
{
    internal readonly ulong Id;
    internal readonly ByteView Label;
    internal readonly ByteView Key;
    internal readonly nint Properties;
    internal readonly nuint PropertyCount;
    internal readonly nint Projection;
    internal readonly nuint ProjectionCount;
    internal readonly long Low;
    internal readonly long High;
    internal readonly byte Flags;

    internal string[] CopyProjection()
    {
        var keys = new string[checked((int)ProjectionCount)];
        int stride = Marshal.SizeOf<ByteView>();
        for (int i = 0; i < keys.Length; i++)
            keys[i] = NativeUtf8.Decode(Marshal.PtrToStructure<ByteView>(Projection + checked(i * stride)));
        return keys;
    }

    internal IReadOnlyDictionary<string, Property> CopyProperties() => NativeProperties.Copy(Properties, PropertyCount);
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct AccessReply(ulong id, ulong source, ulong target, ByteView label, nint properties, nuint count)
{
    private readonly ulong id = id;
    private readonly ulong source = source;
    private readonly ulong target = target;
    private readonly ByteView label = label;
    private readonly nint properties = properties;
    private readonly nuint count = count;

    internal static AccessReply Scalar(ulong value) => new(value, 0, 0, default, 0, 0);

    internal static AccessReply Text(PinnedInputs inputs, string text) =>
        new(0, 0, 0, inputs.Pin(NativeUtf8.Encode(text)), 0, 0);

    internal static AccessReply Entity(PinnedInputs inputs, ulong id, ulong source, ulong target,
        string label, IReadOnlyDictionary<string, Property> properties)
    {
        PropertyView[] views = inputs.Encode(properties);
        return new(id, source, target, inputs.Pin(NativeUtf8.Encode(label)), inputs.PinArray(views),
            (nuint)views.Length);
    }
}

internal sealed class ManagedGraphAccess(IGraphReadAccess graph)
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint Emit(nint sink, in AccessReply reply);

    private ExceptionDispatchInfo? failure;

    internal void ThrowIfFailed() => failure?.Throw();

    internal uint Dispatch(AccessOperation operation, nint requestAddress, nint sink, nint callback)
    {
        try
        {
            AccessRequest request = Marshal.PtrToStructure<AccessRequest>(requestAddress);
            Emit emit = Marshal.GetDelegateForFunctionPointer<Emit>(callback);
            return Send(operation, request, sink, emit);
        }
        catch (ErmyaException error) when (CanReturnMissing(operation, error.Code))
        {
            return (uint)error.Code;
        }
        catch (Exception error)
        {
            failure ??= ExceptionDispatchInfo.Capture(error);
            return (uint)ErmyaErrorCode.CallbackFailed;
        }
    }

    private static bool CanReturnMissing(AccessOperation operation, ErmyaErrorCode code) => code switch
    {
        ErmyaErrorCode.NodeNotFound => operation is AccessOperation.Node or AccessOperation.NodeLabel
            or AccessOperation.NodeProjected or AccessOperation.Outgoing or AccessOperation.Incoming
            or AccessOperation.OutgoingByLabel or AccessOperation.IncomingByLabel,
        ErmyaErrorCode.EdgeNotFound => operation is AccessOperation.Edge,
        _ => false,
    };

    private uint Send(AccessOperation operation, AccessRequest request, nint sink, Emit emit)
    {
        uint Reply(AccessReply reply) => emit(sink, in reply);
        uint ReplyNode(Node node)
        {
            using var pins = new PinnedInputs();
            return Reply(AccessReply.Entity(pins, node.Id.Value, 0, 0, node.Label, node.Properties));
        }

        uint ReplyEdge(Edge edge)
        {
            using var pins = new PinnedInputs();
            return Reply(AccessReply.Entity(pins, edge.Id.Value, edge.Source.Value, edge.Target.Value, edge.Label, edge.Properties));
        }

        uint ReplyLabel(string label)
        {
            using var pins = new PinnedInputs();
            return Reply(AccessReply.Text(pins, label));
        }

        uint ReplyNodeIds(IReadOnlyList<NodeId> nodes) => SendAll(nodes, node => Reply(AccessReply.Scalar(node.Value)));
        string Label() => NativeUtf8.Decode(request.Label);
        string Key() => NativeUtf8.Decode(request.Key);
        NodeId node = new(request.Id);
        EdgeId edge = new(request.Id);
        switch (operation)
        {
            case AccessOperation.NodeIds:
                return ReplyNodeIds(graph.NodeIds());
            case AccessOperation.NodesByLabel:
                return ReplyNodeIds(graph.NodesByLabel(Label()));
            case AccessOperation.Node:
                return ReplyNode(graph.Node(node));
            case AccessOperation.NodeLabel:
                return ReplyLabel(graph.NodeLabel(node));
            case AccessOperation.NodeProjected:
                return ReplyNode(graph.NodeProjected(node, request.CopyProjection()));
            case AccessOperation.NodeExists:
                return Reply(AccessReply.Scalar(graph.NodeExists(node) ? 1UL : 0UL));
            case AccessOperation.NodeVisible:
                return Reply(AccessReply.Scalar(graph.NodeVisible(node) ? 1UL : 0UL));
            case AccessOperation.NodeCount:
                return Reply(AccessReply.Scalar(graph.NodeCount));
            case AccessOperation.EdgesByLabel:
                return SendAll(graph.EdgesByLabel(Label()), item => Reply(AccessReply.Scalar(item.Value)));
            case AccessOperation.Edge:
                return ReplyEdge(graph.Edge(edge));
            case AccessOperation.EdgeCount:
                return Reply(AccessReply.Scalar(graph.EdgeCount));
            case AccessOperation.Outgoing:
                return SendAll(graph.OutgoingEdges(node), ReplyEdge);
            case AccessOperation.Incoming:
                return SendAll(graph.IncomingEdges(node), ReplyEdge);
            case AccessOperation.Equal:
                return ReplyNodeIds(graph.NodesByLabelAndProperty(Label(), Key(), request.CopyProperties()[Key()]));
            case AccessOperation.Range:
                return ReplyNodeIds(graph.NodesByLabelAndPropertyRange(Label(), Key(),
                    (request.Flags & 1) == 0 ? null : request.Low, (request.Flags & 2) == 0 ? null : request.High));
            case AccessOperation.Max:
                return graph.MaxNodeByProperty(Label(), Key()) is { } maximum ? Reply(AccessReply.Scalar(maximum.Value)) : 0;
            case AccessOperation.Without:
                return ReplyNodeIds(graph.NodesByLabelWithoutProperty(Label(), Key()));
            case AccessOperation.OutgoingByLabel:
                return SendAll(graph.OutgoingEdgesByLabel(node, Label()), ReplyEdge);
            case AccessOperation.IncomingByLabel:
                return SendAll(graph.IncomingEdgesByLabel(node, Label()), ReplyEdge);
            default:
                return (uint)ErmyaErrorCode.InvalidArgument;
        }
    }

    private static uint SendAll<T>(IReadOnlyList<T> items, Func<T, uint> send)
    {
        foreach (T item in items)
        {
            uint status = send(item);
            if (status != 0)
                return status;
        }
        return 0;
    }
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GraphAccessReceiver(AccessOperation operation, nint request, nint sink, nint emit);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint AdjPointerReceiver(uint outgoing, uint incoming, byte flags);

    [DllImport(Library, EntryPoint = "ermya_gql_execute_access", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExecuteWithAccess(GqlStatementHandle statement, GqlExecutionInput input,
        GraphAccessReceiver access, GqlRowReceiver row, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_graph_adj_pointer", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadAdjPointer(GraphHandle graph, ulong node, AdjPointerReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_graph_set_adj_pointer", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode WriteAdjPointer(GraphHandle graph, ulong node, uint outgoing, uint incoming, byte flags);
}
