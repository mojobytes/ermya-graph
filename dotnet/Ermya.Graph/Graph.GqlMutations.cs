using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed record MergeLookup(NodeId? ExistingId, IReadOnlyList<KeyValuePair<string, Property>> LookupProps);
public sealed record UnwindReadPhase(IReadOnlyList<GqlValue> Elements, IReadOnlyList<IReadOnlyDictionary<string, NodeId>> Rows);

public sealed partial class Graph
{
    /// <summary>Finds the MERGE target in the graph or transaction snapshot.</summary>
    /// <remarks>Use the lookup with this graph and transaction. Hold a shared graph write scope across lookup and apply when another writer may change the result.</remarks>
    public MergeLookup MergeLookup(MergeClause clause, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(clause);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView value = EncodeAst(inputs, clause);
        GqlExecutionInput execution = PrepareExecution(inputs, null, transaction, 0, null);
        var result = new NativeResult<MergeLookup>();
        var diagnostic = new GqlDiagnostic();
        ErmyaErrorCode status = NativeMethods.GqlMergeLookup(handle, in value, execution,
            (id, hasId, props, count) => result.Capture(() => new MergeLookup(
                hasId == 0 ? null : new NodeId(id), NativeProperties.CopyEntries(props, count))), diagnostic.Receive);
        result.ThrowIfFailed();
        diagnostic.Check(status);
        return result.Read(status);
    }

    /// <summary>Evaluates the read phase of an UNWIND mutation in the selected graph or transaction.</summary>
    /// <remarks>The returned elements and bindings belong to this graph and snapshot. Hold a shared graph write scope across both phases if concurrent mutations would invalidate them.</remarks>
    public UnwindReadPhase EvalUnwindAndMatch(MutationStatement mutation, UnwindClause unwind,
        ulong? transaction = null, TimeSpan? timeout = null)
    {
        ArgumentNullException.ThrowIfNull(mutation);
        ArgumentNullException.ThrowIfNull(unwind);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView mutationView = EncodeAst(inputs, mutation);
        GqlValueView unwindView = EncodeAst(inputs, unwind);
        GqlExecutionInput execution = PrepareExecution(inputs, null, transaction, 0, timeout);
        var result = new NativeResult<UnwindReadPhase>();
        var diagnostic = new GqlDiagnostic();
        ErmyaErrorCode status = NativeMethods.GqlEvalUnwind(handle, in mutationView, in unwindView, execution,
            data => result.Capture(() => NativeGqlValues.Copy(data) switch
            {
                GqlValue.List { Values: [GqlValue.List(var elements), GqlValue.List(var rows)] } =>
                    new UnwindReadPhase(elements, rows.Select(row =>
                        ConvertBindings(BindingMap(row), static id => new NodeId(id))).ToList().AsReadOnly()),
                _ => throw new ErmyaException("The embedded engine returned an invalid UNWIND result."),
            }), diagnostic.Receive);
        result.ThrowIfFailed();
        diagnostic.Check(status);
        return result.Read(status);
    }

    /// <summary>Applies a mutation to previously resolved MATCH bindings.</summary>
    /// <remarks>Supply bindings produced for this graph and transaction. The caller coordinates the read and write phases or uses Execute to perform the complete statement under one guard.</remarks>
    public GqlResult ApplyMatchMutationBody(MutationStatement mutation, IReadOnlyList<MatchRow> rows,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(mutation);
        ArgumentNullException.ThrowIfNull(rows);
        var bindings = new GqlValue.List(rows.Select(row => (GqlValue)new GqlValue.List(
            [EncodeBindings(row.Nodes, static id => id.Value), EncodeBindings(row.Edges, static id => id.Value)])).ToArray());
        return ApplyGqlMutation(MutationMode.Match, mutation, null, bindings, null, null, parameters, transaction);
    }

    /// <summary>Applies MERGE using the supplied lookup result for this graph and transaction.</summary>
    /// <remarks>The caller must keep the lookup valid through the write. Use Execute or an exclusive shared graph scope to coordinate both phases.</remarks>
    public GqlResult ApplyMergeWrite(MergeClause clause, MergeLookup lookup,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(clause);
        ArgumentNullException.ThrowIfNull(lookup);
        return ApplyGqlMutation(MutationMode.Merge, clause, null, null, null, lookup, parameters, transaction);
    }

    /// <summary>Applies the UNWIND write phase to bindings from this graph and transaction.</summary>
    public GqlMutationResult ApplyUnwindCreateBody(UnwindClause unwind, CreateClause create,
        IReadOnlyList<GqlValue> elements, IReadOnlyList<IReadOnlyDictionary<string, NodeId>> rows, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(unwind);
        ArgumentNullException.ThrowIfNull(create);
        ArgumentNullException.ThrowIfNull(elements);
        ArgumentNullException.ThrowIfNull(rows);
        return ApplyGqlMutation(MutationMode.UnwindCreate, unwind, create, EncodeNodeRows(rows),
            new GqlValue.List(elements), null, null, transaction).Mutation
            ?? throw new ErmyaException("The embedded engine did not return mutation statistics.");
    }

    /// <summary>Deletes entities using bindings from this graph and transaction.</summary>
    public GqlMutationResult ApplyUnwindDeleteBody(IReadOnlyList<IReadOnlyDictionary<string, NodeId>> rows,
        DeleteClause delete, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(delete);
        ArgumentNullException.ThrowIfNull(rows);
        return ApplyGqlMutation(MutationMode.UnwindDelete, delete, null, EncodeNodeRows(rows),
            null, null, null, transaction).Mutation
            ?? throw new ErmyaException("The embedded engine did not return mutation statistics.");
    }

    public void ApplyMapToNodeMerge(NodeId node, IReadOnlyDictionary<string, GqlValue> values) =>
        ApplyMapToNode(node, values, overwrite: false);

    public void ApplyMapToNodeOverwrite(NodeId node, IReadOnlyDictionary<string, GqlValue> values) =>
        ApplyMapToNode(node, values, overwrite: true);

    private void ApplyMapToNode(NodeId node, IReadOnlyDictionary<string, GqlValue> values, bool overwrite)
    {
        ArgumentNullException.ThrowIfNull(values);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView view = NativeGqlValues.Encode(inputs, default, new GqlValue.Map(values), 0);
        NativeMethods.CheckStatus(NativeMethods.GqlApplyMap(handle, node.Value, in view, overwrite ? (byte)1 : (byte)0));
    }

    private GqlResult ApplyGqlMutation(MutationMode mode, object ast, object? auxiliary, GqlValue? rows,
        GqlValue? elements, MergeLookup? lookup, IReadOnlyDictionary<string, GqlValue>? parameters, ulong? transaction)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        var input = new GqlMutationInput(inputs.PinArray(new[] { EncodeAst(inputs, ast) }),
            auxiliary is null ? 0 : inputs.PinArray(new[] { EncodeAst(inputs, auxiliary) }),
            rows is null ? 0 : PinGqlValue(inputs, rows),
            elements is null ? 0 : PinGqlValue(inputs, elements),
            new GqlMergeInput(inputs, lookup), PrepareExecution(inputs, parameters, transaction, 0, null), mode);
        return ReceiveGqlResult((row, stats, diagnostic) =>
            NativeMethods.GqlApplyMutation(handle, input, row, stats, diagnostic));
    }

    private static GqlValueView EncodeAst(PinnedInputs inputs, object ast) =>
        NativeGqlValues.Encode(inputs, default, NativeGqlAst.Encode(ast), 0);

    private static nint PinGqlValue(PinnedInputs inputs, GqlValue value) =>
        inputs.PinArray(new[] { NativeGqlValues.Encode(inputs, default, value, 0) });

    private static GqlValue.List EncodeNodeRows(IReadOnlyList<IReadOnlyDictionary<string, NodeId>> rows) =>
        new(rows.Select(row => (GqlValue)EncodeBindings(row, static id => id.Value)).ToArray());

    private static GqlValue.Map EncodeBindings<T>(IReadOnlyDictionary<string, T> row, Func<T, ulong> id) =>
        new(row.ToDictionary(item => item.Key, item => (GqlValue)new GqlValue.Integer(unchecked((long)id(item.Value))),
            StringComparer.Ordinal));
}

internal enum MutationMode : byte
{
    Match, Merge, UnwindCreate, UnwindDelete,
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GqlMergeInput
{
    private readonly ulong id;
    private readonly byte hasId;
    private readonly nint properties;
    private readonly nuint count;

    internal GqlMergeInput(PinnedInputs inputs, MergeLookup? lookup)
    {
        id = lookup?.ExistingId?.Value ?? 0;
        hasId = lookup?.ExistingId is null ? (byte)0 : (byte)1;
        PropertyView[] views = lookup?.LookupProps.Select(entry => inputs.EncodeValue(
            inputs.Pin(NativeUtf8.Encode(entry.Key)), entry.Value)).ToArray() ?? [];
        properties = inputs.PinArray(views);
        count = (nuint)views.Length;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GqlMutationInput(nint ast, nint auxiliary, nint rows, nint elements, GqlMergeInput merge,
    GqlExecutionInput execution, MutationMode mode)
{
    private readonly nint ast = ast;
    private readonly nint auxiliary = auxiliary;
    private readonly nint rows = rows;
    private readonly nint elements = elements;
    private readonly GqlMergeInput merge = merge;
    private readonly GqlExecutionInput execution = execution;
    private readonly MutationMode mode = mode;
}
