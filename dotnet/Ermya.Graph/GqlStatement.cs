namespace Ermya.Graph;

public enum GqlStatementKind : byte
{
    Query = 1,
    Mutation,
    Pipeline,
    ConstReturn,
    Call,
    Ddl,
    Admin,
}

/// <summary>A parsed GQL statement that can be executed repeatedly with different parameters.</summary>
public sealed class GqlStatement : IDisposable
{
    public const string ResultCapMsgPrefix = "__result_cap__: ";
    public const string TimeoutMsgPrefix = "__query_timeout__: ";

    internal GqlStatementHandle Handle { get; }

    private GqlStatement(GqlStatementHandle handle, GqlStatementKind kind)
    {
        Handle = handle;
        Kind = kind;
    }

    public GqlStatementKind Kind { get; }

    public GqlStatement Bind(IReadOnlyDictionary<string, GqlValue> parameters)
    {
        ArgumentNullException.ThrowIfNull(parameters);
        ObjectDisposedException.ThrowIf(Handle.IsClosed, this);
        using var inputs = new PinnedInputs();
        GqlValueView[] values = NativeGqlValues.EncodeParameters(inputs, parameters);
        var diagnostic = new GqlDiagnostic();
        ErmyaErrorCode status = NativeMethods.BindGqlStatement(Handle, inputs.PinArray(values),
            (nuint)values.Length, out GqlStatementHandle statement, diagnostic.Receive);
        if (status != ErmyaErrorCode.Ok)
        {
            statement.Dispose();
            diagnostic.Check(status);
        }
        return new(statement, Kind);
    }

    public static GqlStatement Compile(string text) => Parse(text, NativeMethods.CompileGql);

    public static GqlStatement ParseQuery(string text) => Parse(text, NativeMethods.ParseGqlQuery);

    public GqlQuery? QueryAst() => ReadAst(GqlStatementKind.Query, NativeGqlAst.Query);
    public MutationStatement? MutationAst() => ReadAst(GqlStatementKind.Mutation, NativeGqlAst.Mutation);
    public PipelineQuery? PipelineAst() => ReadAst(GqlStatementKind.Pipeline, NativeGqlAst.Pipeline);
    public ConstReturnQuery? ConstReturnAst() => ReadAst(GqlStatementKind.ConstReturn, NativeGqlAst.Constant);
    public CallStatement? CallAst() => ReadAst(GqlStatementKind.Call, NativeGqlAst.Call);
    public DdlStatement? DdlAst() => ReadAst(GqlStatementKind.Ddl, NativeGqlAst.Ddl);
    public AdminStatement? AdminAst() => ReadAst(GqlStatementKind.Admin, NativeGqlAst.Admin);

    /// <summary>Copies the query AST if present and disposes the compiled statement.</summary>
    public GqlQuery? IntoQuery()
    {
        using (this)
            return QueryAst();
    }

    /// <summary>Copies the mutation AST if present and disposes the compiled statement.</summary>
    public MutationStatement? IntoMutation()
    {
        using (this)
            return MutationAst();
    }

    public static GqlStatement FromAst(GqlQuery query) => PackAst(GqlStatementKind.Query, query);
    public static GqlStatement FromAst(MutationStatement mutation) => PackAst(GqlStatementKind.Mutation, mutation);
    public static GqlStatement FromAst(PipelineQuery pipeline) => PackAst(GqlStatementKind.Pipeline, pipeline);
    public static GqlStatement FromAst(ConstReturnQuery query) => PackAst(GqlStatementKind.ConstReturn, query);
    public static GqlStatement FromAst(CallStatement call) => PackAst(GqlStatementKind.Call, call);
    public static GqlStatement FromAst(DdlStatement ddl) => PackAst(GqlStatementKind.Ddl, ddl);
    public static GqlStatement FromAst(AdminStatement admin) => PackAst(GqlStatementKind.Admin, admin);

    public static string ExprSurfaceName(Expr expression)
    {
        ArgumentNullException.ThrowIfNull(expression);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        GqlValueView value = NativeGqlValues.Encode(inputs, default, NativeGqlAst.Encode(expression), 0);
        var result = new NativeResult<string>();
        ErmyaErrorCode status = NativeMethods.GqlExprSurfaceName(in value,
            data => result.Capture(() => NativeGqlValues.Copy(data) is GqlValue.Text(var text)
                ? text : throw new ErmyaException("Expected a GQL expression name.")));
        return result.Read(status);
    }

    private T? ReadAst<T>(GqlStatementKind kind, Func<GqlValue, T> convert) where T : class
    {
        ObjectDisposedException.ThrowIf(Handle.IsClosed, this);
        if (Kind != kind)
            return null;
        var result = new NativeResult<T>();
        ErmyaErrorCode status = NativeMethods.ReadGqlAst(Handle, kind,
            data => result.Capture(() => convert(NativeGqlValues.Copy(data))));
        return result.Read(status);
    }

    private static GqlStatement PackAst(GqlStatementKind kind, object ast)
    {
        ArgumentNullException.ThrowIfNull(ast);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        GqlValueView value = NativeGqlValues.Encode(inputs, default, NativeGqlAst.Encode(ast), 0);
        ErmyaErrorCode status = NativeMethods.CreateGqlAst(in value, kind, out GqlStatementHandle handle);
        if (status != ErmyaErrorCode.Ok)
        {
            handle.Dispose();
            NativeMethods.CheckStatus(status);
        }
        return new(handle, kind);
    }

    private static GqlStatement Parse(string text, NativeMethods.GqlParser parser)
    {
        ArgumentNullException.ThrowIfNull(text);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        var diagnostics = new GqlDiagnostic();
        ErmyaErrorCode status = parser(inputs.Pin(NativeUtf8.Encode(text)),
            out GqlStatementHandle handle, out GqlStatementKind kind, diagnostics.Receive);
        if (status != ErmyaErrorCode.Ok)
        {
            handle.Dispose();
            diagnostics.Check(status);
        }
        return new(handle, kind);
    }

    public void Dispose() => Handle.Dispose();
}

internal sealed class GqlDiagnostic
{
    private readonly NativeResult<(string Message, uint Line, uint Column)> result = new();
    private (string Message, uint Line, uint Column)? diagnostic;

    internal uint Receive(ByteView message, uint line, uint column) =>
        result.Capture(() =>
        {
            var details = (NativeUtf8.Decode(message), line, column);
            diagnostic = details;
            return details;
        });

    internal void Check(ErmyaErrorCode status)
    {
        result.ThrowIfFailed();
        if (status != ErmyaErrorCode.Ok && diagnostic is { } details)
            throw NativeMethods.ErrorFor(status, details.Message,
                status == ErmyaErrorCode.GqlSyntaxError ? details.Line : null,
                status == ErmyaErrorCode.GqlSyntaxError ? details.Column : null);
        NativeMethods.CheckStatus(status);
    }
}
