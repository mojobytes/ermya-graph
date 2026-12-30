namespace Ermya.Graph;

internal static partial class NativeGqlAst
{
    internal static GqlQuery Query(GqlValue value) => Items(value) switch
    {
        [var unwind, var match, var where, var ret, var group, var order, var limit] =>
            new GqlQuery(Match(match), Return(ret))
            {
                UnwindClause = Optional(unwind, Unwind), WhereClause = Optional(where, Where),
                GroupBy = Optional(group, Group), OrderBy = Optional(order, Order), Limit = Optional(limit, Limit),
            },
        _ => throw Invalid(),
    };

    internal static MutationStatement Mutation(GqlValue value) => Items(value) switch
    {
        [var unwind, var match, var where, var mutation, var set, var ret] =>
            new(Optional(unwind, Unwind), Optional(match, Match), Optional(where, Where),
                MutationKind(mutation), Optional(set, Set), Optional(ret, Return)),
        _ => throw Invalid(),
    };

    internal static PipelineQuery Pipeline(GqlValue value) => Items(value) switch
    {
        [var stages, var terminal] => new(List(stages, Stage), Terminal(terminal)),
        _ => throw Invalid(),
    };

    internal static ConstReturnQuery Constant(GqlValue value) => Items(value) switch
    {
        [var items, var distinct, var limit, var skip] =>
            new(List(items, ReturnItem), Boolean(distinct), Optional(limit, Expression), Optional(skip, Expression)),
        _ => throw Invalid(),
    };

    internal static CallStatement Call(GqlValue value) => Items(value) switch
    {
        [var ns, var proc, var args, var yield, var unwind, var ret] =>
            new(Optional(ns, Text), Text(proc), List(args, Expression), Text(yield),
                Optional(unwind, Unwind), Optional(ret, Return)),
        _ => throw Invalid(),
    };

    internal static AdminStatement Admin(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var username, var password] => new AdminStatement.CreateUser(Text(username), Secret(password)),
        [GqlValue.Integer(1), var username] => new AdminStatement.DropUser(Text(username)),
        [GqlValue.Integer(2), var username, var password] => new AdminStatement.AlterUserPassword(Text(username), Secret(password)),
        [GqlValue.Integer(3), var username, var enabled] => new AdminStatement.AlterUserStatus(Text(username), Boolean(enabled)),
        [GqlValue.Integer(4), var username, var isAdmin] => new AdminStatement.AlterUserAdmin(Text(username), Boolean(isAdmin)),
        [GqlValue.Integer(5)] => new AdminStatement.ShowUsers(),
        [GqlValue.Integer(6), var name, var ifNotExists, var options] =>
            new AdminStatement.CreateDatabase(Text(name), Boolean(ifNotExists), Options(options)),
        [GqlValue.Integer(7), var name, var ifExists] => new AdminStatement.DropDatabase(Text(name), Boolean(ifExists)),
        [GqlValue.Integer(8)] => new AdminStatement.ShowDatabases(),
        [GqlValue.Integer(9), var username, var target, var level] =>
            new AdminStatement.Grant(Text(username), GrantTarget(target), Code<AccessLevelAst>(level)),
        [GqlValue.Integer(10), var username, var target] => new AdminStatement.Revoke(Text(username), GrantTarget(target)),
        [GqlValue.Integer(11), var filter] => new AdminStatement.ShowGrants(Optional(filter, Text)),
        _ => throw Invalid(),
    };

    internal static DdlStatement Ddl(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var label, var prop] => new DdlStatement.CreateIndexLegacy(Text(label), Text(prop)),
        [GqlValue.Integer(1), var label, var prop] => new DdlStatement.CreateIndexFor(Text(label), Text(prop)),
        [GqlValue.Integer(2), var label, var prop] => new DdlStatement.DropIndex(Text(label), Text(prop)),
        [GqlValue.Integer(3), var label, var prop] => new DdlStatement.CreateUniqueConstraint(Text(label), Text(prop)),
        [GqlValue.Integer(4), var label, var prop] => new DdlStatement.DropConstraint(Text(label), Text(prop)),
        [GqlValue.Integer(5)] => new DdlStatement.ShowIndexInfo(),
        [GqlValue.Integer(6)] => new DdlStatement.ShowConstraintInfo(),
        [GqlValue.Integer(7), var label, var on] => new DdlStatement.SetLabelAppendOnly(Text(label), Boolean(on)),
        [GqlValue.Integer(8)] => new DdlStatement.ShowAppendOnlyInfo(),
        _ => throw Invalid(),
    };

    private static SecretPlainPassword Secret(GqlValue value) =>
        new(Items(value).Select(item => checked((byte)Integer(item))).ToArray());

    private static GrantTargetAst GrantTarget(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var name] => new GrantTargetAst.Named(Text(name)),
        [GqlValue.Integer(1)] => new GrantTargetAst.Wildcard(),
        _ => throw Invalid(),
    };

    private static DatabaseOptions Options(GqlValue value) => Items(value) switch
    {
        [var maxSize, var maxConnections] => new(
            maxSize is GqlValue.Null ? null : unchecked((ulong)Integer(maxSize)),
            maxConnections is GqlValue.Null ? null : checked((nuint)unchecked((ulong)Integer(maxConnections)))),
        _ => throw Invalid(),
    };

    private static MatchClause Match(GqlValue value) => Items(value) switch
    {
        [var patterns, var variable] => new(List(patterns, Path), Optional(variable, Text)),
        _ => throw Invalid(),
    };

    private static PathPattern Path(GqlValue value) => Items(value) switch
    {
        [var start, var hops] => new(Node(start), List(hops, Hop)),
        _ => throw Invalid(),
    };

    private static PathHop Hop(GqlValue value) => Items(value) switch
    {
        [var edge, var node] => new(Edge(edge), Node(node)),
        _ => throw Invalid(),
    };

    private static NodePattern Node(GqlValue value) => Items(value) switch
    {
        [var variable, var labels, var props] => new(Optional(variable, Text), List(labels, Text), List(props, Prop)),
        _ => throw Invalid(),
    };

    private static EdgePattern Edge(GqlValue value) => Items(value) switch
    {
        [var variable, var labels, var props, var direction, var length] =>
            new(Optional(variable, Text), List(labels, Text), List(props, Prop),
                Code<AstDirection>(direction), Length(length)),
        _ => throw Invalid(),
    };

    private static PropertyExpression Prop(GqlValue value) => Items(value) switch
    {
        [var key, var expression] => new(Text(key), Expression(expression)),
        _ => throw Invalid(),
    };

    private static WhereClause Where(GqlValue value) => Items(value) switch
    {
        [var predicate] => new(Expression(predicate)),
        _ => throw Invalid(),
    };

    private static ReturnClause Return(GqlValue value) => Items(value) switch
    {
        [var distinct, var items] => new(Boolean(distinct), List(items, ReturnItem)),
        _ => throw Invalid(),
    };

    private static ReturnItem ReturnItem(GqlValue value) => Items(value) switch
    {
        [var expr, var alias] => new(Expression(expr), Optional(alias, Text)),
        _ => throw Invalid(),
    };

    private static UnwindClause Unwind(GqlValue value) => Items(value) switch
    {
        [var expr, var variable] => new(Expression(expr), Text(variable)),
        _ => throw Invalid(),
    };

    private static GroupByClause Group(GqlValue value) => Items(value) switch
    {
        [var keys] => new(List(keys, Expression)),
        _ => throw Invalid(),
    };

    private static OrderByClause Order(GqlValue value) => Items(value) switch
    {
        [var items] => new(List(items, SortItem)),
        _ => throw Invalid(),
    };

    private static OrderItem SortItem(GqlValue value) => Items(value) switch
    {
        [var expr, var ascending] => new(Expression(expr), Boolean(ascending)),
        _ => throw Invalid(),
    };

    private static LimitClause Limit(GqlValue value) => Items(value) switch
    {
        [var count] => new(unchecked((ulong)Integer(count))),
        _ => throw Invalid(),
    };

    private static SkipClause Skip(GqlValue value) => Items(value) switch
    {
        [var count] => new(unchecked((ulong)Integer(count))),
        _ => throw Invalid(),
    };

    private static EdgeLength Length(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0)] => new EdgeLength.Fixed(),
        [GqlValue.Integer(1), var min, var max] => new EdgeLength.Variable(
            min is GqlValue.Null ? null : checked((uint)Integer(min)),
            max is GqlValue.Null ? null : checked((uint)Integer(max))),
        _ => throw Invalid(),
    };

    private static Literal ReadLiteral(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), GqlValue.Integer(var number)] => new Literal.Integer(number),
        [GqlValue.Integer(1), GqlValue.Float(var number)] => new Literal.Float(number),
        [GqlValue.Integer(2), GqlValue.Text(var text)] => new Literal.Text(text),
        [GqlValue.Integer(3), GqlValue.Boolean(var flag)] => new Literal.Boolean(flag),
        [GqlValue.Integer(4)] => new Literal.Null(),
        [GqlValue.Integer(5), var items] => new Literal.List(List(items, ReadLiteral)),
        _ => throw Invalid(),
    };

    private static ParamRef Parameter(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), GqlValue.Text(var name)] => new ParamRef.Named(name),
        [GqlValue.Integer(1), GqlValue.Integer(var position)] => new ParamRef.Positional(checked((uint)position)),
        _ => throw Invalid(),
    };

    private static Expr Expression(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var literal] => new Expr.Literal(ReadLiteral(literal)),
        [GqlValue.Integer(1), var name] => new Expr.Var(Text(name)),
        [GqlValue.Integer(2), var variable, var prop] => new Expr.PropAccess(Text(variable), Text(prop)),
        [GqlValue.Integer(3), var left, var op, var right] => new Expr.BinaryOp(Expression(left), Code<BinOp>(op), Expression(right)),
        [GqlValue.Integer(4), var op, var expr] => new Expr.UnaryOp(Code<UnaryOp>(op), Expression(expr)),
        [GqlValue.Integer(5), var expr, var negated] => new Expr.IsNull(Expression(expr), Boolean(negated)),
        [GqlValue.Integer(6), var func, var arg] => new Expr.Aggregate(Code<AggFunc>(func), Optional(arg, Expression)),
        [GqlValue.Integer(7), var name, var args] => new Expr.FunctionCall(Text(name), List(args, Expression)),
        [GqlValue.Integer(8), var kind, var variable, var list, var predicate] =>
            new Expr.ListPredicate(Code<ListPredKind>(kind), Text(variable), Expression(list), Expression(predicate)),
        [GqlValue.Integer(9), var pattern] => new Expr.ShortestPath(Path(pattern)),
        [GqlValue.Integer(10), var list, var index] => new Expr.Subscript(Expression(list), Expression(index)),
        [GqlValue.Integer(11), var items] => new Expr.ListLit(List(items, Expression)),
        [GqlValue.Integer(12), var param] => new Expr.ParamRef(Parameter(param)),
        _ => throw Invalid(),
    };

    private static MutationClause MutationKind(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var clause] => new MutationClause.Create(Create(clause)),
        [GqlValue.Integer(1), var clause] => new MutationClause.Set(Set(clause)),
        [GqlValue.Integer(2), var clause] => new MutationClause.Delete(Delete(clause)),
        [GqlValue.Integer(3), var clause] => new MutationClause.Merge(Merge(clause)),
        _ => throw Invalid(),
    };

    private static CreateClause Create(GqlValue value) => Items(value) switch
    {
        [var patterns] => new(List(patterns, CreatePattern)),
        _ => throw Invalid(),
    };

    private static CreatePattern CreatePattern(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var variable, var label, var props, var propMap] =>
            new CreatePattern.Node(Optional(variable, Text), Text(label), List(props, Prop), Optional(propMap, Expression)),
        [GqlValue.Integer(1), var source, var label, var props, var target] =>
            new CreatePattern.Edge(Text(source), Text(label), List(props, Prop), Text(target)),
        _ => throw Invalid(),
    };

    private static SetClause Set(GqlValue value) => Items(value) switch
    {
        [var assignments] => new(List(assignments, Assignment)),
        _ => throw Invalid(),
    };

    private static SetAssignment Assignment(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var variable, var prop, var expr] =>
            new SetAssignment.Property(Text(variable), Text(prop), Expression(expr)),
        [GqlValue.Integer(1), var variable, var expr] => new SetAssignment.EntityOverwrite(Text(variable), Expression(expr)),
        [GqlValue.Integer(2), var variable, var expr] => new SetAssignment.EntityMerge(Text(variable), Expression(expr)),
        _ => throw Invalid(),
    };

    private static DeleteClause Delete(GqlValue value) => Items(value) switch
    {
        [var detach, var variables] => new(Boolean(detach), List(variables, Text)),
        _ => throw Invalid(),
    };

    private static MergeClause Merge(GqlValue value) => Items(value) switch
    {
        [var variable, var label, var props, var onCreate, var onMatch, var returnVar] =>
            new(Optional(variable, Text), Text(label), List(props, Prop), Optional(onCreate, Set),
                Optional(onMatch, Set), Optional(returnVar, Text)),
        _ => throw Invalid(),
    };

    private static PipelineStage Stage(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var clause, var where] => new PipelineStage.Match(Match(clause), Optional(where, Where)),
        [GqlValue.Integer(1), var clause] => new PipelineStage.Unwind(Unwind(clause)),
        [GqlValue.Integer(2), var clause] => new PipelineStage.With(With(clause)),
        _ => throw Invalid(),
    };

    private static WithClause With(GqlValue value) => Items(value) switch
    {
        [var distinct, var items, var where, var order, var skip, var limit] =>
            new(Boolean(distinct), List(items, ReturnItem), Optional(where, Where),
                Optional(order, Order), Optional(skip, Skip), Optional(limit, Limit)),
        _ => throw Invalid(),
    };

    private static PipelineTerminal Terminal(GqlValue value) => Items(value) switch
    {
        [GqlValue.Integer(0), var clause, var order, var skip, var limit] =>
            new PipelineTerminal.Return(Return(clause), Optional(order, Order), Optional(skip, Skip), Optional(limit, Limit)),
        [GqlValue.Integer(1), var clause] => new PipelineTerminal.Set(Set(clause)),
        [GqlValue.Integer(2), var clause] => new PipelineTerminal.Create(Create(clause)),
        [GqlValue.Integer(3), var clause] => new PipelineTerminal.Delete(Delete(clause)),
        _ => throw Invalid(),
    };

    private static IReadOnlyList<GqlValue> Items(GqlValue value) =>
        value is GqlValue.List(var items) ? items : throw Invalid();

    private static IReadOnlyList<T> List<T>(GqlValue value, Func<GqlValue, T> convert) =>
        Array.AsReadOnly(Items(value).Select(convert).ToArray());

    private static T? Optional<T>(GqlValue value, Func<GqlValue, T> convert) where T : class =>
        value is GqlValue.Null ? null : convert(value);

    private static long Integer(GqlValue value) =>
        value is GqlValue.Integer(var integer) ? integer : throw Invalid();

    private static string Text(GqlValue value) =>
        value is GqlValue.Text(var text) ? text : throw Invalid();

    private static bool Boolean(GqlValue value) =>
        value is GqlValue.Boolean(var flag) ? flag : throw Invalid();

    private static T Code<T>(GqlValue value) where T : struct, Enum =>
        Enum.ToObject(typeof(T), Integer(value)) is T code && Enum.IsDefined(code) ? code : throw Invalid();

    private static ErmyaException Invalid() => new("The embedded engine returned an invalid GQL AST.");
}
