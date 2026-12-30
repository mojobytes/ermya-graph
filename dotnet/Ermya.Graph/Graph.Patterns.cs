using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed partial class Graph
{
    public PatternBuilder Pattern() => new(this);

    internal IReadOnlyList<PatternMatch> MatchPattern(PatternOperation[] operations, string[]? projection)
    {
        EnsureUsable();
        return ReadPattern(operations, projection, (pattern, node, edge, end) =>
            NativeMethods.MatchPattern(handle, pattern, node, edge, end));
    }

    private static IReadOnlyList<PatternMatch> ReadPattern(PatternOperation[] operations, string[]? projection,
        Func<PatternInput, NativeMethods.BoundNodeReceiver, NativeMethods.BoundEdgeReceiver,
            NativeMethods.MatchReceiver, ErmyaErrorCode> read)
    {
        using var inputs = new PinnedInputs();
        PatternOperationView[] steps = operations.Select(operation => new PatternOperationView(inputs, operation)).ToArray();
        ByteView[] keys = projection?.Select(key => inputs.Pin(NativeUtf8.Encode(key))).ToArray() ?? [];
        var pattern = new PatternInput(inputs.PinArray(steps), (nuint)steps.Length,
            inputs.PinArray(keys), (nuint)keys.Length, projection is null ? (byte)0 : (byte)1);
        var matches = new List<PatternMatch>();
        var status = new NativeResult<List<PatternMatch>>();
        Dictionary<string, Node> nodes = new(StringComparer.Ordinal);
        Dictionary<string, Edge> edges = new(StringComparer.Ordinal);
        ErmyaErrorCode code = read(pattern,
            (name, id, label, props, count) => status.Capture(() =>
            {
                nodes.Add(NativeUtf8.Decode(name), new Node(new NodeId(id),
                    NativeUtf8.Decode(label), NativeProperties.Copy(props, count)));
                return matches;
            }),
            (name, id, source, target, label, props, count) => status.Capture(() =>
            {
                edges.Add(NativeUtf8.Decode(name), new Edge(new EdgeId(id), NativeUtf8.Decode(label),
                    new NodeId(source), new NodeId(target), NativeProperties.Copy(props, count)));
                return matches;
            }),
            () => status.Capture(() =>
            {
                matches.Add(new PatternMatch(nodes, edges));
                nodes = new(StringComparer.Ordinal);
                edges = new(StringComparer.Ordinal);
                return matches;
            }));
        status.Check(code);
        return matches.AsReadOnly();
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct PatternOperationView(PinnedInputs inputs, PatternOperation operation)
{
    private readonly ByteView text = inputs.Pin(NativeUtf8.Encode(operation.Text));
    private readonly PropertyView value = operation.Value is null ? default : inputs.EncodeValue(default, operation.Value);
    private readonly PatternOperationKind kind = operation.Kind;
    private readonly byte direction = (byte)operation.Direction;
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct PatternInput(
    nint operations, nuint operationCount, nint projection, nuint projectionCount, byte hasProjection)
{
    private readonly nint operations = operations;
    private readonly nuint operationCount = operationCount;
    private readonly nint projection = projection;
    private readonly nuint projectionCount = projectionCount;
    private readonly byte hasProjection = hasProjection;
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint BoundNodeReceiver(ByteView name, ulong id, ByteView label, nint props, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint BoundEdgeReceiver(
        ByteView name, ulong id, ulong source, ulong target, ByteView label, nint props, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint MatchReceiver();

    [DllImport(Library, EntryPoint = "ermya_graph_match_pattern", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode MatchPattern(
        GraphHandle handle, PatternInput pattern, BoundNodeReceiver node, BoundEdgeReceiver edge, MatchReceiver endMatch);
}
