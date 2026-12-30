using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed partial class Graph
{
    public GqlValue ExecuteExpr(Expr expression, PatternMatch? bindings = null)
    {
        ArgumentNullException.ThrowIfNull(expression);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView value = NativeGqlValues.Encode(inputs, default, NativeGqlAst.Encode(expression), 0);
        var result = new NativeResult<GqlValue>();
        ErmyaErrorCode status = NativeMethods.ExecuteGqlExpr(handle, in value, new BindingsView(inputs, bindings),
            data => result.Capture(() => NativeGqlValues.Copy(data)));
        return result.Read(status);
    }

    public IReadOnlyDictionary<string, Property> ResolveCreateProps(IReadOnlyList<PropertyExpression> properties,
        PatternMatch? bindings = null, (string Variable, GqlValue Value)? unwind = null)
    {
        ArgumentNullException.ThrowIfNull(properties);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        GqlValueView propertyViews = NativeGqlValues.Encode(inputs, default, NativeGqlAst.Encode(properties), 0);
        GqlValue unwindValue = unwind is { } binding
            ? new GqlValue.List([new GqlValue.Text(binding.Variable), binding.Value])
            : new GqlValue.Null();
        GqlValueView unwindView = NativeGqlValues.Encode(inputs, default, unwindValue, 0);
        var result = new NativeResult<IReadOnlyDictionary<string, Property>>();
        ErmyaErrorCode status = NativeMethods.ResolveGqlCreateProps(handle, in propertyViews,
            new BindingsView(inputs, bindings), in unwindView,
            (data, count) => result.Capture(() => NativeProperties.Copy(data, count)));
        return result.Read(status);
    }

    public IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> ExecuteCallResult(
        CallStatement call, GqlValue procedureList, ulong? transaction = null)
    {
        ArgumentNullException.ThrowIfNull(call);
        ArgumentNullException.ThrowIfNull(procedureList);
        EnsureUsable();
        using var statement = GqlStatement.FromAst(call);
        using var inputs = new PinnedInputs();
        GqlValueView value = NativeGqlValues.Encode(inputs, default, procedureList, 0);
        GqlExecutionInput execution = PrepareExecution(inputs, null, transaction, 0, null);
        return ReadGqlRows((receive, diagnostic) =>
            NativeMethods.ExecuteGqlCall(handle, statement.Handle, in value, execution, receive, diagnostic));
    }

    /// <summary>Runs a compiled statement against the graph or an active transaction.</summary>
    /// <param name="statement">The compiled statement.</param>
    /// <param name="parameters">Values for named and positional placeholders.</param>
    /// <param name="transaction">Optional active transaction for this graph.</param>
    /// <param name="maxRows">Native MATCH row cap. A zero value disables the cap. Pipeline, constant, and UNWIND results use their native rules.</param>
    /// <param name="timeout">Optional cooperative budget for the native operations that check a deadline.</param>
    public GqlResult Execute(GqlStatement statement, IReadOnlyDictionary<string, GqlValue>? parameters = null,
        ulong? transaction = null, ulong maxRows = 0, TimeSpan? timeout = null)
    {
        CheckStatement(statement);
        using var inputs = new PinnedInputs();
        GqlExecutionInput execution = PrepareExecution(inputs, parameters, transaction, maxRows, timeout);
        return ReceiveGqlResult((row, stats, diagnostic) =>
            NativeMethods.ExecuteGql(handle, statement.Handle, execution, row, stats, diagnostic));
    }

    private static GqlResult ReceiveGqlResult(
        Func<NativeMethods.GqlRowReceiver, NativeMethods.GqlStatsReceiver, NativeMethods.GqlDiagnosticReceiver,
            ErmyaErrorCode> read)
    {
        var rows = new List<IReadOnlyDictionary<string, GqlValue>>();
        var rowResult = new NativeResult<List<IReadOnlyDictionary<string, GqlValue>>>();
        var statsResult = new NativeResult<GqlMutationResult>();
        GqlMutationResult? summary = null;
        var diagnostic = new GqlDiagnostic();
        ErmyaErrorCode status = read(
            (data, count) => rowResult.Capture(() =>
            {
                rows.Add(NativeGqlValues.CopyRow(data, count));
                return rows;
            }),
            stats => statsResult.Capture(() => summary = Marshal.PtrToStructure<GqlStatsView>(stats).Copy()),
            diagnostic.Receive);
        rowResult.ThrowIfFailed();
        statsResult.ThrowIfFailed();
        diagnostic.Check(status);
        return new GqlResult(rows.AsReadOnly(), summary);
    }

    private void CheckStatement(GqlStatement statement)
    {
        ArgumentNullException.ThrowIfNull(statement);
        EnsureUsable();
        ObjectDisposedException.ThrowIf(statement.Handle.IsClosed, statement);
    }

    private static IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> ReadGqlRows(
        Func<NativeMethods.GqlRowReceiver, NativeMethods.GqlDiagnosticReceiver, ErmyaErrorCode> read)
    {
        var rows = new List<IReadOnlyDictionary<string, GqlValue>>();
        var result = new NativeResult<List<IReadOnlyDictionary<string, GqlValue>>>();
        var diagnostic = new GqlDiagnostic();
        ErmyaErrorCode status = read((data, count) => result.Capture(() =>
        {
            rows.Add(NativeGqlValues.CopyRow(data, count));
            return rows;
        }), diagnostic.Receive);
        result.ThrowIfFailed();
        diagnostic.Check(status);
        return rows.AsReadOnly();
    }

    private static GqlExecutionInput PrepareExecution(PinnedInputs inputs,
        IReadOnlyDictionary<string, GqlValue>? parameters, ulong? transaction, ulong maxRows, TimeSpan? timeout)
    {
        ulong? timeoutMillis = null;
        if (timeout is TimeSpan duration)
        {
            ArgumentOutOfRangeException.ThrowIfLessThan(duration, TimeSpan.Zero, nameof(timeout));
            timeoutMillis = (ulong)Math.Ceiling(duration.TotalMilliseconds);
        }

        GqlValueView[] values = NativeGqlValues.EncodeParameters(inputs, parameters);
        return new GqlExecutionInput(inputs.PinArray(values), (nuint)values.Length, transaction, maxRows,
            timeoutMillis);
    }
}
