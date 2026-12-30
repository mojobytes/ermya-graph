using Microsoft.Win32.SafeHandles;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal sealed class GqlStatementHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private GqlStatementHandle() : base(ownsHandle: true) { }

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreeGql(handle);
        return true;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GqlExecutionInput(
    nint parameters, nuint count, ulong? transaction, ulong maxRows, ulong? timeoutMillis)
{
    private readonly nint parameters = parameters;
    private readonly nuint count = count;
    private readonly ulong transaction = transaction.GetValueOrDefault();
    private readonly ulong maxRows = maxRows;
    private readonly ulong timeoutMillis = timeoutMillis.GetValueOrDefault();
    private readonly byte hasTransaction = transaction.HasValue ? (byte)1 : (byte)0;
    private readonly byte hasTimeout = timeoutMillis.HasValue ? (byte)1 : (byte)0;
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GqlStatsView
{
    private readonly ulong nodesCreated;
    private readonly ulong edgesCreated;
    private readonly ulong nodesDeleted;
    private readonly ulong edgesDeleted;
    private readonly ulong propertiesSet;
    private readonly ulong labelsAdded;
    private readonly ulong elementsChanged;

    internal GqlMutationResult Copy() =>
        new(nodesCreated, edgesCreated, nodesDeleted, edgesDeleted, propertiesSet, labelsAdded, elementsChanged);
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlDiagnosticReceiver(ByteView message, uint line, uint column);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlRowReceiver(nint values, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlStatsReceiver(nint stats);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlValueReceiver(nint value);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlPropertiesReceiver(nint properties, nuint count);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint GqlLookupReceiver(ulong id, byte hasId, nint properties, nuint count);

    internal delegate ErmyaErrorCode GqlParser(ByteView text,
        out GqlStatementHandle statement, out GqlStatementKind kind, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_compile", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode CompileGql(ByteView text,
        out GqlStatementHandle statement, out GqlStatementKind kind, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_parse_query", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ParseGqlQuery(ByteView text,
        out GqlStatementHandle statement, out GqlStatementKind kind, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreeGql(nint statement);

    [DllImport(Library, EntryPoint = "ermya_gql_execute", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExecuteGql(GraphHandle graph, GqlStatementHandle statement,
        GqlExecutionInput input, GqlRowReceiver row, GqlStatsReceiver stats, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_execute_read", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExecuteGqlRead(GraphHandle graph, GqlStatementHandle statement,
        GqlExecutionInput input, GqlRowReceiver row, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_bind_statement", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode BindGqlStatement(GqlStatementHandle statement, nint parameters,
        nuint count, out GqlStatementHandle bound, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_execute_call_result", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExecuteGqlCall(GraphHandle graph, GqlStatementHandle statement,
        in GqlValueView value, GqlExecutionInput input, GqlRowReceiver row, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_compile_match", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode CompileMatch(GraphHandle graph, GqlStatementHandle statement,
        GqlExecutionInput input, MatchKind mode, GqlRowReceiver row, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_compile_match_clauses", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode CompileMatchClauses(GraphHandle graph, in GqlValueView clause, nint where,
        GqlExecutionInput input, MatchKind mode, GqlRowReceiver row, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_from_property", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlFromProperty(in PropertyView property, GqlValueReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_to_property", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlToProperty(in GqlValueView value, GqlValueReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_statement_ast", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadGqlAst(
        GqlStatementHandle statement, GqlStatementKind kind, GqlValueReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_statement_from_ast", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode CreateGqlAst(
        in GqlValueView value, GqlStatementKind kind, out GqlStatementHandle statement);

    [DllImport(Library, EntryPoint = "ermya_gql_execute_expr", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ExecuteGqlExpr(
        GraphHandle graph, in GqlValueView expression, BindingsView bindings, GqlValueReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_resolve_create_props", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ResolveGqlCreateProps(GraphHandle graph, in GqlValueView properties,
        BindingsView bindings, in GqlValueView unwind, GqlPropertiesReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_expr_surface_name", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlExprSurfaceName(in GqlValueView expression, GqlValueReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_gql_merge_lookup", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlMergeLookup(GraphHandle graph, in GqlValueView clause,
        GqlExecutionInput input, GqlLookupReceiver receive, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_eval_unwind_match", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlEvalUnwind(GraphHandle graph, in GqlValueView mutation, in GqlValueView unwind,
        GqlExecutionInput input, GqlValueReceiver receive, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_apply_mutation", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlApplyMutation(GraphHandle graph, GqlMutationInput input,
        GqlRowReceiver row, GqlStatsReceiver stats, GqlDiagnosticReceiver diagnostic);

    [DllImport(Library, EntryPoint = "ermya_gql_apply_property_map", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode GqlApplyMap(
        GraphHandle graph, ulong node, in GqlValueView values, byte overwrite);
}
