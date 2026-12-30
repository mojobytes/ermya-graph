using System.Collections;
using Ermya.Graph;

internal static class GqlAstTests
{
    internal static void Run()
    {
        VerifyExecutionSemantics();
        Expr integer = new Expr.Literal(new Literal.Integer(long.MinValue));
        Expr text = new Expr.Literal(new Literal.Text("値\0🌱"));
        Expr variable = new Expr.Var("n");
        Expr property = new Expr.PropAccess("n", "value");
        Expr named = new Expr.ParamRef(new ParamRef.Named("map"));
        Expr positional = new Expr.ParamRef(new ParamRef.Positional(uint.MaxValue));
        var properties = new[] { new PropertyExpression("value", text) };
        var node = new NodePattern("n", ["First"], properties);
        var target = new NodePattern("t", ["End"], []);
        var path = new PathPattern(node, [
            new(new EdgePattern("e", ["LINK"], properties, AstDirection.Incoming, new EdgeLength.Variable(2, 15)), target),
            new(new EdgePattern(null, [], [], AstDirection.Both, new EdgeLength.Fixed()), node),
            new(new EdgePattern("v", ["ALT"], [], AstDirection.Outgoing, new EdgeLength.Variable(null, null)), target),
        ]);
        var match = new MatchClause([path], "p");
        var items = new[] { new ReturnItem(property, "alias"), new ReturnItem(text) };
        var returns = new ReturnClause(true, items);
        var where = new WhereClause(new Expr.IsNull(property, true));
        var unwind = new UnwindClause(new Expr.ListLit([integer, text]), "x");
        var order = new OrderByClause([new OrderItem(property, false)]);
        var limit = new LimitClause(7);
        var skip = new SkipClause(3);

        Expr[] expressions = [
            integer, text, variable, property, named, positional,
            new Expr.Literal(new Literal.List([new Literal.Null(), new Literal.Float(-0.25), new Literal.Boolean(true)])),
            new Expr.FunctionCall("size", [property, text]), new Expr.Subscript(property, integer), new Expr.ShortestPath(path),
            new Expr.ListLit([variable, property]), where.Predicate,
            .. Enum.GetValues<UnaryOp>().Select(op => new Expr.UnaryOp(op, property)),
            .. Enum.GetValues<BinOp>().Select(op => new Expr.BinaryOp(property, op, integer)),
            .. Enum.GetValues<AggFunc>().Select(op => new Expr.Aggregate(op, property)),
            new Expr.Aggregate(AggFunc.Count, null),
            .. Enum.GetValues<ListPredKind>().Select(kind => new Expr.ListPredicate(kind, "x", unwind.Expr, where.Predicate)),
        ];
        var query = new GqlQuery(match, new ReturnClause(true, expressions.Select(expr => new ReturnItem(expr)).ToArray()))
        {
            WhereClause = where, UnwindClause = unwind, GroupBy = new GroupByClause([property]), OrderBy = order, Limit = limit,
        };
        using (GqlStatement statement = GqlStatement.FromAst(query))
        {
            Same(query, statement.QueryAst(), "query");
            Same(query, statement.IntoQuery(), "consumed query");
            TestAssertions.Expect<ObjectDisposedException>(() => statement.QueryAst());
        }
        var constant = new ConstReturnQuery(items, true, integer, property);
        using (GqlStatement statement = GqlStatement.FromAst(constant))
        {
            Same(constant, statement.ConstReturnAst(), "constant return");
            if (statement.IntoQuery() is not null)
                throw new InvalidOperationException("Consuming a non-query returned a query AST.");
            TestAssertions.Expect<ObjectDisposedException>(() => statement.ConstReturnAst());
        }
        var call = new CallStatement("fixture", "procedure", [integer, text], "yield", unwind, returns);
        using (GqlStatement statement = GqlStatement.FromAst(call))
            Same(call, statement.CallAst(), "procedure call");

        var create = new CreateClause([new CreatePattern.Node("n", "New", properties, named),
            new CreatePattern.Edge("n", "LINK", properties, "t")]);
        var set = new SetClause([new SetAssignment.Property("n", "value", integer),
            new SetAssignment.EntityOverwrite("n", named), new SetAssignment.EntityMerge("t", positional)]);
        var delete = new DeleteClause(true, ["n", "t"]);
        var merge = new MergeClause("n", "Merge", properties, set, new SetClause([new SetAssignment.Property("n", "p", text)]), "n");
        MutationClause[] mutations = [new MutationClause.Create(create), new MutationClause.Set(set),
            new MutationClause.Delete(delete), new MutationClause.Merge(merge)];
        foreach (MutationClause mutation in mutations)
        {
            var value = new MutationStatement(unwind, match, where, mutation, set, returns);
            using GqlStatement statement = GqlStatement.FromAst(value);
            Same(value, statement.MutationAst(), mutation.GetType().Name);
            Same(value, statement.IntoMutation(), $"consumed {mutation.GetType().Name}");
            TestAssertions.Expect<ObjectDisposedException>(() => statement.MutationAst());
        }

        PipelineStage[] stages = [new PipelineStage.Match(match, where), new PipelineStage.Unwind(unwind),
            new PipelineStage.With(new WithClause(true, items, where, order, skip, limit))];
        PipelineTerminal[] terminals = [new PipelineTerminal.Return(returns, order, skip, limit),
            new PipelineTerminal.Set(set), new PipelineTerminal.Create(create), new PipelineTerminal.Delete(delete)];
        foreach (PipelineTerminal terminal in terminals)
        {
            var pipeline = new PipelineQuery(stages, terminal);
            using GqlStatement statement = GqlStatement.FromAst(pipeline);
            Same(pipeline, statement.PipelineAst(), terminal.GetType().Name);
        }

        DdlStatement[] ddl = [new DdlStatement.CreateIndexLegacy("Label", "prop"), new DdlStatement.CreateIndexFor("L", "p"),
            new DdlStatement.DropIndex("L", "p"), new DdlStatement.CreateUniqueConstraint("L", "p"),
            new DdlStatement.DropConstraint("L", "p"), new DdlStatement.ShowIndexInfo(), new DdlStatement.ShowConstraintInfo(),
            new DdlStatement.SetLabelAppendOnly("L", true), new DdlStatement.ShowAppendOnlyInfo()];
        foreach (DdlStatement value in ddl)
        {
            using GqlStatement statement = GqlStatement.FromAst(value);
            Same(value, statement.DdlAst(), value.GetType().Name);
        }

        var secret = new SecretPlainPassword([0, 255, 66]);
        AdminStatement[] admin = [new AdminStatement.CreateUser("fixture", secret), new AdminStatement.DropUser("fixture"),
            new AdminStatement.AlterUserPassword("fixture", secret), new AdminStatement.AlterUserStatus("fixture", true),
            new AdminStatement.AlterUserAdmin("fixture", true), new AdminStatement.ShowUsers(),
            new AdminStatement.CreateDatabase("db", true, new DatabaseOptions(ulong.MaxValue, 42)),
            new AdminStatement.DropDatabase("db", true), new AdminStatement.ShowDatabases(),
            new AdminStatement.Grant("fixture", new GrantTargetAst.Named("db"), AccessLevelAst.Read),
            new AdminStatement.Grant("fixture", new GrantTargetAst.Wildcard(), AccessLevelAst.ReadWrite),
            new AdminStatement.Revoke("fixture", new GrantTargetAst.Wildcard()),
            new AdminStatement.ShowGrants("fixture")];
        foreach (AdminStatement value in admin)
        {
            using GqlStatement statement = GqlStatement.FromAst(value);
            Same(value, statement.AdminAst(), value.GetType().Name);
        }
        byte[] copy = secret.CopyBytes();
        copy[0] = 128;
        if (!secret.IntoBytes().SequenceEqual(new byte[] { 0, 255, 66 }))
            throw new InvalidOperationException("The GQL password transfer lost ownership of the original bytes.");
        TestAssertions.Expect<ObjectDisposedException>(() => secret.CopyBytes());
    }

    private static void VerifyExecutionSemantics()
    {
        VerifyParsedDiscriminants();
        using var graph = Graph.New();
        graph.AddNode("First");
        var node = new NodePattern("n", ["First", "Second"], []);
        var ret = new ReturnClause(false, [new ReturnItem(new Expr.Var("n"), "n")]);
        foreach (EdgeLength? length in new EdgeLength?[] { null, new EdgeLength.Variable(1, 2) })
        {
            IReadOnlyList<PathHop> hops = length is null ? [] :
                [new PathHop(new EdgePattern(null, [], [], AstDirection.Outgoing, length), new NodePattern(null, [], []))];
            TestAssertions.ExpectDiagnostic(ErmyaErrorKind.GqlUnsupported,
                () => GqlStatement.FromAst(new GqlQuery(new MatchClause([new PathPattern(node, hops)]), ret)));
        }
        var shortest = new Expr.ShortestPath(new PathPattern(node,
            [new PathHop(new EdgePattern(null, [], [], AstDirection.Outgoing, new EdgeLength.Variable(1, 2)),
                new NodePattern("m", [], []))]));
        TestAssertions.ExpectDiagnostic(ErmyaErrorKind.GqlUnsupported,
            () => GqlStatement.FromAst(new ConstReturnQuery([new ReturnItem(shortest)], false, null, null)));
        TestAssertions.ExpectDiagnostic(ErmyaErrorKind.GqlUnsupported,
            () => GqlStatement.Compile("MATCH (n:First:Second) RETURN n"));

        var left = new Expr.Literal(new Literal.Integer(12));
        var right = new Expr.Literal(new Literal.Integer(3));
        using var edited = GqlStatement.FromAst(new ConstReturnQuery(
            [new ReturnItem(new Expr.BinaryOp(left, BinOp.Sub, right), "difference"),
             new ReturnItem(new Expr.BinaryOp(left, BinOp.Div, right), "quotient"),
             new ReturnItem(new Expr.UnaryOp(UnaryOp.Neg, right), "negative")], false, null, null));
        using var parsed = GqlStatement.Compile("RETURN 12 - 3 AS difference, 12 / 3 AS quotient, -3 AS negative");
        var actual = graph.Execute(edited).Rows.Single();
        var expected = graph.Execute(parsed).Rows.Single();
        if (actual.Count != expected.Count || expected.Any(field => !Equals(field.Value, actual[field.Key])))
            throw new InvalidOperationException("The GQL discriminants changed expression semantics across the ABI.");
    }

    private static void VerifyParsedDiscriminants()
    {
        (string Text, BinOp Expected)[] binary =
        [
            ("=", BinOp.Eq), ("<>", BinOp.NotEq), ("<", BinOp.Lt), (">", BinOp.Gt),
            ("<=", BinOp.LtEq), (">=", BinOp.GtEq), ("AND", BinOp.And), ("OR", BinOp.Or),
            ("+", BinOp.Add), ("-", BinOp.Sub), ("*", BinOp.Mul), ("/", BinOp.Div),
            ("STARTS WITH", BinOp.StartsWith), ("ENDS WITH", BinOp.EndsWith),
            ("CONTAINS", BinOp.Contains), ("IN", BinOp.In),
        ];
        foreach (var (text, expected) in binary)
        {
            string right = expected == BinOp.In ? "[1, 2]" : "n.y";
            if (ParseExpression($"n.x {text} {right}") is not Expr.BinaryOp(var left, var actual, _)
                || left is not Expr.PropAccess("n", "x") || actual != expected)
                throw new InvalidOperationException($"The AST ABI operator code for {text} differs from the native parser.");
        }

        if (ParseExpression("NOT n.x") is not Expr.UnaryOp(UnaryOp.Not, _)
            || ParseExpression("-n.x") is not Expr.UnaryOp(UnaryOp.Neg, _))
            throw new InvalidOperationException("The unary AST ABI codes differ from the native parser.");

        (string Text, AggFunc Expected)[] aggregates =
        [
            ("count", AggFunc.Count), ("sum", AggFunc.Sum), ("avg", AggFunc.Avg),
            ("min", AggFunc.Min), ("max", AggFunc.Max), ("collect", AggFunc.Collect),
        ];
        foreach (var (text, expected) in aggregates)
        {
            if (ParseExpression($"{text}(n.x)") is not Expr.Aggregate(var actual, _) || actual != expected)
                throw new InvalidOperationException($"The AST ABI aggregate code for {text} differs from the native parser.");
        }

        (string Text, ListPredKind Expected)[] predicates =
        [
            ("all", ListPredKind.All), ("any", ListPredKind.Any),
            ("none", ListPredKind.None), ("single", ListPredKind.Single),
        ];
        foreach (var (text, expected) in predicates)
        {
            if (ParseExpression($"{text}(x IN n.x WHERE x > 0)") is not Expr.ListPredicate(var actual, _, _, _)
                || actual != expected)
                throw new InvalidOperationException($"The AST ABI predicate code for {text} differs from the native parser.");
        }

        using var directions = GqlStatement.Compile("MATCH (a)-[:R]->(b)<-[:R]-(c)-[:R]-(d) RETURN a");
        var hops = directions.QueryAst()!.MatchClause.Patterns.Single().Hops;
        if (!hops.Select(hop => hop.Edge.Direction).SequenceEqual(
            [AstDirection.Outgoing, AstDirection.Incoming, AstDirection.Both]))
            throw new InvalidOperationException("The AST ABI direction codes differ from the native parser.");
    }

    private static Expr ParseExpression(string expression)
    {
        using var statement = GqlStatement.Compile($"MATCH (n) RETURN {expression} AS value");
        return statement.QueryAst()!.ReturnClause.Items.Single().Expr;
    }

    private static void Same(object? expected, object? actual, string field)
    {
        if (expected is SecretPlainPassword secret)
        {
            if (actual is not SecretPlainPassword copy || !secret.CopyBytes().SequenceEqual(copy.CopyBytes()))
                throw new InvalidOperationException($"AST secret changed at {field}.");
        }
        else if (expected is IEnumerable sequence && expected is not string)
        {
            if (actual is not IEnumerable other)
                throw new InvalidOperationException($"AST sequence missing at {field}.");
            object?[] values = sequence.Cast<object?>().ToArray();
            object?[] copies = other.Cast<object?>().ToArray();
            if (values.Length != copies.Length)
                throw new InvalidOperationException($"AST sequence length changed at {field}.");
            for (int i = 0; i < values.Length; i++)
                Same(values[i], copies[i], $"{field}[{i}]");
        }
        else if (expected is null || expected is string || expected.GetType().IsValueType)
        {
            if (!Equals(expected, actual))
                throw new InvalidOperationException($"AST value changed at {field}.");
        }
        else
        {
            Type type = expected.GetType();
            if (actual?.GetType() != type)
                throw new InvalidOperationException($"AST variant changed at {field}.");
            foreach (var property in type.GetProperties())
                Same(property.GetValue(expected), property.GetValue(actual), $"{field}.{property.Name}");
        }
    }
}
