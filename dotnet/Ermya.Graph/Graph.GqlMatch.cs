using System.Collections.ObjectModel;

namespace Ermya.Graph;

public sealed record MatchRow(
    IReadOnlyDictionary<string, NodeId> Nodes, IReadOnlyDictionary<string, EdgeId> Edges);

public sealed partial class Graph
{
    public IReadOnlyList<KeyValuePair<string, NodeId>> CompileMatchForMutation(GqlStatement statement,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null)
        => FlatNodes(CompileMatch(statement, MatchKind.FlatNodes, parameters, transaction, timeout));

    public IReadOnlyList<KeyValuePair<string, NodeId>> CompileMatchForMutation(MatchClause clause,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null)
        => FlatNodes(CompileMatch(clause, null, MatchKind.FlatNodes, parameters, transaction, timeout));

    public IReadOnlyList<IReadOnlyDictionary<string, NodeId>> CompileMatchBindings(GqlStatement statement,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null)
        => NodeRows(CompileMatch(statement, MatchKind.NodeRows, parameters, transaction, timeout));

    public IReadOnlyList<IReadOnlyDictionary<string, NodeId>> CompileMatchBindings(MatchClause clause,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null)
        => NodeRows(CompileMatch(clause, null, MatchKind.NodeRows, parameters, transaction, timeout));

    public IReadOnlyList<MatchRow> CompileMatchRows(GqlStatement statement,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null) =>
        EntityRows(CompileMatch(statement, MatchKind.EntityRows, parameters, transaction, timeout));

    public IReadOnlyList<MatchRow> CompileMatchRows(MatchClause clause,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null) =>
        EntityRows(CompileMatch(clause, null, MatchKind.EntityRows, parameters, transaction, timeout));

    public IReadOnlyList<MatchRow> CompileMatchRowsForMutation(GqlStatement statement,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null) =>
        EntityRows(CompileMatch(statement, MatchKind.FilteredEntityRows, parameters, transaction, timeout));

    public IReadOnlyList<MatchRow> CompileMatchRowsForMutation(MatchClause clause, WhereClause? where = null,
        IReadOnlyDictionary<string, GqlValue>? parameters = null, ulong? transaction = null, TimeSpan? timeout = null) =>
        EntityRows(CompileMatch(clause, where, MatchKind.FilteredEntityRows, parameters, transaction, timeout));

    private static IReadOnlyList<KeyValuePair<string, NodeId>> FlatNodes(
        IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> rows) =>
        rows.Select(row => row.Select(binding => new KeyValuePair<string, NodeId>(
            binding.Key, new NodeId(BindingId(binding.Value)))).Single()).ToList().AsReadOnly();

    private static IReadOnlyList<IReadOnlyDictionary<string, NodeId>> NodeRows(
        IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> rows) =>
        rows.Select(row => ConvertBindings(row, static id => new NodeId(id))).ToList().AsReadOnly();

    private static IReadOnlyList<MatchRow> EntityRows(IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> rows) =>
        rows.Select(row => new MatchRow(ConvertBindings(BindingMap(row["nodes"]), static id => new NodeId(id)),
            ConvertBindings(BindingMap(row["edges"]), static id => new EdgeId(id)))).ToList().AsReadOnly();

    private IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> CompileMatch(GqlStatement statement, MatchKind mode,
        IReadOnlyDictionary<string, GqlValue>? parameters, ulong? transaction, TimeSpan? timeout)
    {
        CheckStatement(statement);
        using var inputs = new PinnedInputs();
        GqlExecutionInput execution = PrepareExecution(inputs, parameters, transaction, 0, timeout);
        return ReadGqlRows((receive, diagnostic) =>
            NativeMethods.CompileMatch(handle, statement.Handle, execution, mode, receive, diagnostic));
    }

    private IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> CompileMatch(MatchClause clause, WhereClause? where,
        MatchKind mode, IReadOnlyDictionary<string, GqlValue>? parameters, ulong? transaction, TimeSpan? timeout)
    {
        ArgumentNullException.ThrowIfNull(clause);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView match = EncodeAst(inputs, clause);
        nint predicate = where is null ? 0 : inputs.PinArray(new[] { EncodeAst(inputs, where) });
        GqlExecutionInput execution = PrepareExecution(inputs, parameters, transaction, 0, timeout);
        return ReadGqlRows((receive, diagnostic) =>
            NativeMethods.CompileMatchClauses(handle, in match, predicate, execution, mode, receive, diagnostic));
    }

    private static IReadOnlyDictionary<string, T> ConvertBindings<T>(
        IReadOnlyDictionary<string, GqlValue> bindings, Func<ulong, T> convert) =>
        new ReadOnlyDictionary<string, T>(bindings.ToDictionary(
            entry => entry.Key, entry => convert(BindingId(entry.Value)), StringComparer.Ordinal));

    private static IReadOnlyDictionary<string, GqlValue> BindingMap(GqlValue value) =>
        value is GqlValue.Map(var bindings) ? bindings : throw new ErmyaException("Expected a MATCH binding map.");

    private static ulong BindingId(GqlValue value) =>
        value is GqlValue.Integer(var id) ? unchecked((ulong)id) : throw new ErmyaException("Expected a MATCH entity ID.");
}

internal enum MatchKind : byte
{
    FlatNodes,
    NodeRows,
    EntityRows,
    FilteredEntityRows,
}
