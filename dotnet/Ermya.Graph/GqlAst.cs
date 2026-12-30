namespace Ermya.Graph;

public sealed class GqlQuery(MatchClause matchClause, ReturnClause returnClause)
{
    public UnwindClause? UnwindClause { get; set; }
    public MatchClause MatchClause { get; set; } = matchClause;
    public WhereClause? WhereClause { get; set; }
    public ReturnClause ReturnClause { get; set; } = returnClause;
    public GroupByClause? GroupBy { get; set; }
    public OrderByClause? OrderBy { get; set; }
    public LimitClause? Limit { get; set; }
}

public sealed record MatchClause(IReadOnlyList<PathPattern> Patterns, string? PathVar = null);
public sealed record PathPattern(NodePattern Start, IReadOnlyList<PathHop> Hops);
public sealed record PathHop(EdgePattern Edge, NodePattern Node);
public sealed record NodePattern(string? Var, IReadOnlyList<string> Labels, IReadOnlyList<PropertyExpression> Props);
public sealed record EdgePattern(string? Var, IReadOnlyList<string> Labels, IReadOnlyList<PropertyExpression> Props,
    AstDirection Direction, EdgeLength Length);
public sealed record PropertyExpression(string Key, Expr Expression);
public sealed record WhereClause(Expr Predicate);
public sealed record ReturnClause(bool Distinct, IReadOnlyList<ReturnItem> Items);
public sealed record ReturnItem(Expr Expr, string? Alias = null);
public sealed record UnwindClause(Expr Expr, string Var);
public sealed record GroupByClause(IReadOnlyList<Expr> Keys);
public sealed record OrderByClause(IReadOnlyList<OrderItem> Items);
public sealed record OrderItem(Expr Expr, bool Ascending);
public sealed record LimitClause(ulong Count);
public sealed record SkipClause(ulong Count);
public sealed record ConstReturnQuery(IReadOnlyList<ReturnItem> Items, bool Distinct, Expr? Limit, Expr? Skip);

public enum AstDirection { Outgoing = 0, Incoming = 1, Both = 2 }

public abstract record EdgeLength
{
    private EdgeLength() { }

    public sealed record Fixed : EdgeLength;
    public sealed record Variable(uint? Min, uint? Max) : EdgeLength;
}

public enum BinOp
{
    Eq = 0, NotEq = 1, Lt = 2, Gt = 3, LtEq = 4, GtEq = 5, And = 6, Or = 7,
    Add = 8, Sub = 9, Mul = 10, Div = 11, StartsWith = 12, EndsWith = 13, Contains = 14, In = 15,
}

public enum UnaryOp { Not = 0, Neg = 1 }
public enum AggFunc { Count = 0, Sum = 1, Avg = 2, Min = 3, Max = 4, Collect = 5 }
public enum ListPredKind { All = 0, Any = 1, None = 2, Single = 3 }

public abstract record Literal
{
    private Literal() { }

    public sealed record Integer(long Value) : Literal;
    public sealed record Float(double Value) : Literal;
    public sealed record Text(string Value) : Literal;
    public sealed record Boolean(bool Value) : Literal;
    public sealed record Null : Literal;
    public sealed record List(IReadOnlyList<Literal> Items) : Literal;
}

public abstract record ParamRef
{
    private ParamRef() { }

    public sealed record Named(string Name) : ParamRef;
    public sealed record Positional(uint Position) : ParamRef;
}

public abstract record Expr
{
    private Expr() { }

    public sealed record Literal(global::Ermya.Graph.Literal Value) : Expr;
    public sealed record Var(string Name) : Expr;
    public sealed record PropAccess(string Variable, string Prop) : Expr;
    public sealed record BinaryOp(Expr Left, BinOp Op, Expr Right) : Expr;
    public sealed record UnaryOp(global::Ermya.Graph.UnaryOp Op, Expr Operand) : Expr;
    public sealed record IsNull(Expr Operand, bool Negated) : Expr;
    public sealed record Aggregate(AggFunc Func, Expr? Arg) : Expr;
    public sealed record FunctionCall(string Name, IReadOnlyList<Expr> Args) : Expr;
    public sealed record ListPredicate(ListPredKind Kind, string Variable, Expr List, Expr Predicate) : Expr;
    public sealed record ShortestPath(PathPattern Pattern) : Expr;
    public sealed record Subscript(Expr List, Expr Index) : Expr;
    public sealed record ListLit(IReadOnlyList<Expr> Items) : Expr;
    public sealed record ParamRef(global::Ermya.Graph.ParamRef Reference) : Expr;
}

public sealed record MutationStatement(UnwindClause? UnwindClause, MatchClause? MatchClause,
    WhereClause? WhereClause, MutationClause Mutation, SetClause? SetClause, ReturnClause? ReturnClause);

public abstract record MutationClause
{
    private MutationClause() { }

    public sealed record Create(CreateClause Clause) : MutationClause;
    public sealed record Set(SetClause Clause) : MutationClause;
    public sealed record Delete(DeleteClause Clause) : MutationClause;
    public sealed record Merge(MergeClause Clause) : MutationClause;
}

public sealed record CreateClause(IReadOnlyList<CreatePattern> Patterns);

public abstract record CreatePattern
{
    private CreatePattern() { }

    public string? Var => (this as Node)?.Variable;

    public sealed record Node(string? Variable, string Label, IReadOnlyList<PropertyExpression> Props,
        Expr? PropMap = null) : CreatePattern;
    public sealed record Edge(string SourceVar, string RelLabel, IReadOnlyList<PropertyExpression> RelProps,
        string TargetVar) : CreatePattern;
}

public sealed record SetClause(IReadOnlyList<SetAssignment> Assignments);

public abstract record SetAssignment
{
    private SetAssignment() { }

    public sealed record Property(string Var, string Prop, Expr Value) : SetAssignment;
    public sealed record EntityOverwrite(string Var, Expr MapExpr) : SetAssignment;
    public sealed record EntityMerge(string Var, Expr MapExpr) : SetAssignment;
}

public sealed record DeleteClause(bool Detach, IReadOnlyList<string> Vars);
public sealed record MergeClause(string? Var, string Label, IReadOnlyList<PropertyExpression> Props,
    SetClause? OnCreate = null, SetClause? OnMatch = null, string? ReturnVar = null);
public sealed record PipelineQuery(IReadOnlyList<PipelineStage> Stages, PipelineTerminal Terminal);

public abstract record PipelineStage
{
    private PipelineStage() { }

    public sealed record Match(MatchClause Clause, WhereClause? WhereClause = null) : PipelineStage;
    public sealed record Unwind(UnwindClause Clause) : PipelineStage;
    public sealed record With(WithClause Clause) : PipelineStage;
}

public sealed record WithClause(bool Distinct, IReadOnlyList<ReturnItem> Items, WhereClause? WhereClause = null,
    OrderByClause? OrderBy = null, SkipClause? Skip = null, LimitClause? Limit = null);

public abstract record PipelineTerminal
{
    private PipelineTerminal() { }

    public sealed record Return(ReturnClause Clause, OrderByClause? OrderBy = null,
        SkipClause? Skip = null, LimitClause? Limit = null) : PipelineTerminal;
    public sealed record Set(SetClause Clause) : PipelineTerminal;
    public sealed record Create(CreateClause Clause) : PipelineTerminal;
    public sealed record Delete(DeleteClause Clause) : PipelineTerminal;
}

public sealed record CallStatement(string? Namespace, string Procedure, IReadOnlyList<Expr> Args, string YieldCol,
    UnwindClause? Unwind, ReturnClause? ReturnClause);
