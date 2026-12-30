using System.Collections;
using System.Globalization;

namespace Ermya.Graph;

internal static partial class NativeGqlAst
{
    internal static GqlValue Encode(object? value, int depth = 0)
    {
        if (depth >= NativeGqlValues.MaxDepth)
            throw new ArgumentException($"GQL AST nesting exceeds {NativeGqlValues.MaxDepth} levels.", nameof(value));

        return value switch
        {
            null => new GqlValue.Null(),
            string text => new GqlValue.Text(text),
            bool flag => new GqlValue.Boolean(flag),
            long number => new GqlValue.Integer(number),
            int number => new GqlValue.Integer(number),
            uint number => new GqlValue.Integer(number),
            byte number => new GqlValue.Integer(number),
            nuint number => new GqlValue.Integer(unchecked((long)number)),
            ulong number => new GqlValue.Integer(unchecked((long)number)),
            double number => new GqlValue.Float(number),
            Enum code => new GqlValue.Integer(Convert.ToInt64(code, CultureInfo.InvariantCulture)),
            IEnumerable items => List(depth, items),

            GqlQuery q => Fields(depth, q.UnwindClause, q.MatchClause, q.WhereClause, q.ReturnClause,
                q.GroupBy, q.OrderBy, q.Limit),
            MatchClause m => Fields(depth, m.Patterns, m.PathVar),
            PathPattern p => Fields(depth, p.Start, p.Hops),
            PathHop hop => Fields(depth, hop.Edge, hop.Node),
            NodePattern n => Fields(depth, n.Var, n.Labels, n.Props),
            EdgePattern e => Fields(depth, e.Var, e.Labels, e.Props, e.Direction, e.Length),
            PropertyExpression p => Fields(depth, p.Key, p.Expression),
            WhereClause w => Fields(depth, w.Predicate),
            ReturnClause r => Fields(depth, r.Distinct, r.Items),
            ReturnItem r => Fields(depth, r.Expr, r.Alias),
            UnwindClause u => Fields(depth, u.Expr, u.Var),
            GroupByClause g => Fields(depth, g.Keys),
            OrderByClause o => Fields(depth, o.Items),
            OrderItem o => Fields(depth, o.Expr, o.Ascending),
            LimitClause l => Fields(depth, l.Count),
            SkipClause s => Fields(depth, s.Count),
            ConstReturnQuery c => Fields(depth, c.Items, c.Distinct, c.Limit, c.Skip),

            EdgeLength.Fixed => Fields(depth, 0),
            EdgeLength.Variable e => Fields(depth, 1, e.Min, e.Max),
            Literal.Integer l => Fields(depth, 0, l.Value),
            Literal.Float l => Fields(depth, 1, l.Value),
            Literal.Text l => Fields(depth, 2, l.Value),
            Literal.Boolean l => Fields(depth, 3, l.Value),
            Literal.Null => Fields(depth, 4),
            Literal.List l => Fields(depth, 5, l.Items),
            ParamRef.Named p => Fields(depth, 0, p.Name),
            ParamRef.Positional p => Fields(depth, 1, p.Position),

            Expr.Literal e => Fields(depth, 0, e.Value),
            Expr.Var e => Fields(depth, 1, e.Name),
            Expr.PropAccess e => Fields(depth, 2, e.Variable, e.Prop),
            Expr.BinaryOp e => Fields(depth, 3, e.Left, e.Op, e.Right),
            Expr.UnaryOp e => Fields(depth, 4, e.Op, e.Operand),
            Expr.IsNull e => Fields(depth, 5, e.Operand, e.Negated),
            Expr.Aggregate e => Fields(depth, 6, e.Func, e.Arg),
            Expr.FunctionCall e => Fields(depth, 7, e.Name, e.Args),
            Expr.ListPredicate e => Fields(depth, 8, e.Kind, e.Variable, e.List, e.Predicate),
            Expr.ShortestPath e => Fields(depth, 9, e.Pattern),
            Expr.Subscript e => Fields(depth, 10, e.List, e.Index),
            Expr.ListLit e => Fields(depth, 11, e.Items),
            Expr.ParamRef e => Fields(depth, 12, e.Reference),

            MutationStatement m => Fields(depth, m.UnwindClause, m.MatchClause, m.WhereClause, m.Mutation,
                m.SetClause, m.ReturnClause),
            MutationClause.Create m => Fields(depth, 0, m.Clause),
            MutationClause.Set m => Fields(depth, 1, m.Clause),
            MutationClause.Delete m => Fields(depth, 2, m.Clause),
            MutationClause.Merge m => Fields(depth, 3, m.Clause),
            CreateClause c => Fields(depth, c.Patterns),
            CreatePattern.Node c => Fields(depth, 0, c.Variable, c.Label, c.Props, c.PropMap),
            CreatePattern.Edge c => Fields(depth, 1, c.SourceVar, c.RelLabel, c.RelProps, c.TargetVar),
            SetClause s => Fields(depth, s.Assignments),
            SetAssignment.Property s => Fields(depth, 0, s.Var, s.Prop, s.Value),
            SetAssignment.EntityOverwrite s => Fields(depth, 1, s.Var, s.MapExpr),
            SetAssignment.EntityMerge s => Fields(depth, 2, s.Var, s.MapExpr),
            DeleteClause d => Fields(depth, d.Detach, d.Vars),
            MergeClause m => Fields(depth, m.Var, m.Label, m.Props, m.OnCreate, m.OnMatch, m.ReturnVar),

            PipelineQuery p => Fields(depth, p.Stages, p.Terminal),
            PipelineStage.Match p => Fields(depth, 0, p.Clause, p.WhereClause),
            PipelineStage.Unwind p => Fields(depth, 1, p.Clause),
            PipelineStage.With p => Fields(depth, 2, p.Clause),
            WithClause w => Fields(depth, w.Distinct, w.Items, w.WhereClause, w.OrderBy, w.Skip, w.Limit),
            PipelineTerminal.Return p => Fields(depth, 0, p.Clause, p.OrderBy, p.Skip, p.Limit),
            PipelineTerminal.Set p => Fields(depth, 1, p.Clause),
            PipelineTerminal.Create p => Fields(depth, 2, p.Clause),
            PipelineTerminal.Delete p => Fields(depth, 3, p.Clause),

            CallStatement c => Fields(depth, c.Namespace, c.Procedure, c.Args, c.YieldCol, c.Unwind, c.ReturnClause),
            SecretPlainPassword secret => List(depth, secret.CopyBytes()),
            DatabaseOptions d => Fields(depth, d.MaxSizeBytes, d.MaxConnections),
            GrantTargetAst.Named g => Fields(depth, 0, g.Name),
            GrantTargetAst.Wildcard => Fields(depth, 1),
            AdminStatement.CreateUser a => Fields(depth, 0, a.Username, a.Password),
            AdminStatement.DropUser a => Fields(depth, 1, a.Username),
            AdminStatement.AlterUserPassword a => Fields(depth, 2, a.Username, a.Password),
            AdminStatement.AlterUserStatus a => Fields(depth, 3, a.Username, a.Enabled),
            AdminStatement.AlterUserAdmin a => Fields(depth, 4, a.Username, a.IsAdmin),
            AdminStatement.ShowUsers => Fields(depth, 5),
            AdminStatement.CreateDatabase a => Fields(depth, 6, a.Name, a.IfNotExists, a.Options),
            AdminStatement.DropDatabase a => Fields(depth, 7, a.Name, a.IfExists),
            AdminStatement.ShowDatabases => Fields(depth, 8),
            AdminStatement.Grant a => Fields(depth, 9, a.Username, a.Target, a.Level),
            AdminStatement.Revoke a => Fields(depth, 10, a.Username, a.Target),
            AdminStatement.ShowGrants a => Fields(depth, 11, a.FilterUser),

            DdlStatement.CreateIndexLegacy d => Fields(depth, 0, d.Label, d.Prop),
            DdlStatement.CreateIndexFor d => Fields(depth, 1, d.Label, d.Prop),
            DdlStatement.DropIndex d => Fields(depth, 2, d.Label, d.Prop),
            DdlStatement.CreateUniqueConstraint d => Fields(depth, 3, d.Label, d.Prop),
            DdlStatement.DropConstraint d => Fields(depth, 4, d.Label, d.Prop),
            DdlStatement.ShowIndexInfo => Fields(depth, 5),
            DdlStatement.ShowConstraintInfo => Fields(depth, 6),
            DdlStatement.SetLabelAppendOnly d => Fields(depth, 7, d.Label, d.On),
            DdlStatement.ShowAppendOnlyInfo => Fields(depth, 8),

            _ => throw new ArgumentException("Expected a supported GQL AST field.", nameof(value)),
        };
    }

    private static GqlValue Fields(int depth, params object?[] items) => List(depth, items);

    private static GqlValue List(int depth, IEnumerable items) =>
        new GqlValue.List(items.Cast<object?>().Select(item => Encode(item, depth + 1)).ToArray());
}
