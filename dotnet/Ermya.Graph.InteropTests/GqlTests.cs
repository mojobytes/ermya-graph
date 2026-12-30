using Ermya.Graph;
using static TestAssertions;

internal static class GqlTests
{
    internal static void Run()
    {
        VerifyBoundMaps();
        using var gqlGraph = Graph.New();
        if (GqlValue.FromProperty(new Property.Bytes(new byte[] { 0, 255 })) is not GqlValue.Null
            || GqlValue.FromProperty(new Property.Float(-1.25)) is not GqlValue.Float(-1.25)
            || GqlValue.FromProperty(new Property.Integer(long.MaxValue)) is not GqlValue.Integer(long.MaxValue)
            || GqlValue.FromProperty(new Property.Text("雪")) is not GqlValue.Text("雪")
            || GqlValue.FromProperty(new Property.Boolean(true)) is not GqlValue.Boolean(true)
            || new GqlValue.Boolean(false).ToProperty() is not Property.Boolean(false)
            || new GqlValue.Integer(long.MinValue).ToProperty() is not Property.Integer(long.MinValue)
            || new GqlValue.Float(9.125).ToProperty() is not Property.Float(9.125)
            || new GqlValue.Text("雪\0").ToProperty() is not Property.Text("雪\0")
            || new GqlValue.Null().ToProperty() is not null
            || new GqlValue.List([new GqlValue.Integer(3)]).ToProperty() is not null)
            throw new InvalidOperationException("GQL property conversion differed from the engine.");

        using var scalarStatement = GqlStatement.Compile("RETURN $value AS v, $1 AS n, true AS t, null AS z");
        var gqlParameters = new Dictionary<string, GqlValue>
        {
            ["value"] = new GqlValue.List([new GqlValue.Text("雪\0"), new GqlValue.Float(-0.25)]),
            ["1"] = new GqlValue.Integer(long.MinValue),
        };
        var scalarRow = gqlGraph.Execute(scalarStatement, gqlParameters).Rows.Single();
        if (scalarRow["n"] is not GqlValue.Integer(long.MinValue)
            || scalarRow["t"] is not GqlValue.Boolean(true) || scalarRow["z"] is not GqlValue.Null
            || scalarRow["v"] is not GqlValue.List { Values: [GqlValue.Text("雪\0"), GqlValue.Float(-0.25)] })
            throw new InvalidOperationException("GQL scalar or list parameters lost information.");

        try
        {
            gqlGraph.Execute(scalarStatement);
            throw new InvalidOperationException("Missing GQL parameters were accepted.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlParameterError
            && error.Message.Contains("$value", StringComparison.Ordinal)
            && error.Diagnostic is { Kind: ErmyaErrorKind.MissingParameter } diagnostic
            && diagnostic.Fields["name"] is ErmyaDiagnosticValue.Text("value"))
        {
        }
        try
        {
            scalarStatement.Bind(new Dictionary<string, GqlValue> { ["value"] = new GqlValue.Integer(1) });
            throw new InvalidOperationException("The binder accepted a missing positional parameter.");
        }
        catch (ErmyaException error) when (error.Diagnostic is { Kind: ErmyaErrorKind.MissingPositionalParameter } diagnostic
            && diagnostic.Fields["index"] is ErmyaDiagnosticValue.Unsigned(1)) { }
        try
        {
            scalarStatement.Bind(new Dictionary<string, GqlValue> { ["value"] = new GqlValue.Map(new Dictionary<string, GqlValue>()) });
            throw new InvalidOperationException("The binder accepted a map where a scalar value is required.");
        }
        catch (ErmyaException error) when (error.Diagnostic is { Kind: ErmyaErrorKind.UnsupportedParameterValue } diagnostic
            && diagnostic.Fields["name"] is ErmyaDiagnosticValue.Text("value")
            && diagnostic.Fields["got"] is ErmyaDiagnosticValue.Text("Map")) { }
        gqlParameters["1"] = new GqlValue.Integer(42);
        if (gqlGraph.Execute(scalarStatement, gqlParameters).Rows.Single()["n"] is not GqlValue.Integer(42))
            throw new InvalidOperationException("A repeated execution reused previous parameters.");
        using var boundScalar = scalarStatement.Bind(gqlParameters);
        if (boundScalar.ConstReturnAst()?.Items is not [_, ReturnItem { Expr: Expr.Literal(Literal.Integer(42)) }, _, _]
            || scalarStatement.ConstReturnAst()?.Items is not [_, ReturnItem { Expr: Expr.ParamRef(ParamRef.Positional(1)) }, _, _]
            || gqlGraph.Execute(boundScalar).Rows.Single()["n"] is not GqlValue.Integer(42))
            throw new InvalidOperationException("Native parameter substitution did not preserve the source statement.");

        CallStatement callProjection = new("ermya", "vertex_labels", [], "labels",
            new UnwindClause(new Expr.Var("labels"), "label"),
            new ReturnClause(false, [new ReturnItem(new Expr.Var("label"), "result")]));
        if (gqlGraph.ExecuteCallResult(callProjection, new GqlValue.List([new GqlValue.Text("雪")])).Single()["result"]
                is not GqlValue.Text("雪"))
            throw new InvalidOperationException("The GQL call helper failed to apply the editable UNWIND and RETURN clauses.");

        try
        {
            using GqlStatement invalidStatement = GqlStatement.Compile("MATCH (");
            throw new InvalidOperationException("Malformed GQL was compiled.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlSyntaxError && error.Line == 1 && error.Column >= 1)
        {
        }

        using var createStatement = GqlStatement.Compile("CREATE (n:Item $props) RETURN n");
        var entityParameters = new Dictionary<string, GqlValue>
        {
            ["props"] = new GqlValue.Map(new Dictionary<string, GqlValue> { ["name"] = new GqlValue.Text("in txn") }),
        };
        gqlGraph.EnableMvcc();
        ulong gqlTxn = gqlGraph.BeginTransaction();
        GqlResult creation = gqlGraph.Execute(createStatement, entityParameters, transaction: gqlTxn);
        using var itemQuery = GqlStatement.Compile("MATCH (n:Item) RETURN n");
        if (creation.Mutation is not { NodesCreated: 1, PropertiesSet: 1, ContainsUpdates: true }
            || creation.Rows.Single()["n"] is not GqlValue.Map(var createdProps)
            || createdProps["name"] is not GqlValue.Text("in txn")
            || gqlGraph.Execute(itemQuery).Rows.Count != 0
            || gqlGraph.Execute(itemQuery, transaction: gqlTxn).Rows.Count != 1)
            throw new InvalidOperationException("GQL create or query did not preserve transaction visibility.");
        gqlGraph.CommitTransaction(gqlTxn);
        if (gqlGraph.Execute(itemQuery).Rows.Single()["n"] is not GqlValue.Node(var committedItem)
            || !committedItem.Labels.SequenceEqual(["Item"]) || committedItem.Props["name"] is not GqlValue.Text("in txn"))
            throw new InvalidOperationException("The GQL write was not visible after commit.");

        itemQuery.Dispose();
        Expect<ObjectDisposedException>(() => gqlGraph.Execute(itemQuery));

        NodeId matchStart = gqlGraph.AddNode("Source");
        NodeId matchEnd = gqlGraph.AddNode("Target");
        EdgeId matchedEdge = gqlGraph.AddEdge("ARC", matchStart, matchEnd,
            new Dictionary<string, Property> { ["region"] = new Property.Text("eu") });
        using var boundPath = GqlStatement.Compile(
            "MATCH p = (a:Source)-[r:ARC]->(b:Target) RETURN p, r");
        using var readOnlyParsed = GqlStatement.ParseQuery("MATCH (a:Source) RETURN a");
        if (readOnlyParsed.Kind != GqlStatementKind.Query || gqlGraph.Execute(readOnlyParsed).Rows.Count != 1
            || boundPath.Kind != GqlStatementKind.Query || createStatement.Kind != GqlStatementKind.Mutation
            || scalarStatement.Kind != GqlStatementKind.ConstReturn)
            throw new InvalidOperationException("The GQL handle changed the engine's parsed statement kind.");
        Expect<ErmyaException>(() => GqlStatement.ParseQuery("CREATE (n:Source)"));
        GqlQuery queryAst = readOnlyParsed.QueryAst() ?? throw new InvalidOperationException("Expected a query AST.");
        if (queryAst.MatchClause.Patterns.Single().Start is not { Var: "a", Labels: ["Source"] }
            || queryAst.ReturnClause.Items.Single().Expr is not Expr.Var("a")
            || createStatement.QueryAst() is not null)
            throw new InvalidOperationException("The GQL handle did not materialize the native query AST.");

        queryAst.WhereClause = new WhereClause(new Expr.BinaryOp(
            new Expr.FunctionCall("id", [new Expr.Var("a")]), BinOp.Eq,
            new Expr.Literal(new Literal.Integer(unchecked((long)matchStart.Value)))));
        queryAst.ReturnClause = new ReturnClause(false,
            [new ReturnItem(new Expr.BinaryOp(new Expr.Literal(new Literal.Integer(5)), BinOp.Add,
                new Expr.Literal(new Literal.Integer(7))), "edited")]);
        using var editedStatement = GqlStatement.FromAst(queryAst);
        if (gqlGraph.Execute(editedStatement).Rows.Single()["edited"] is not GqlValue.Integer(12)
            || !gqlGraph.Execute(readOnlyParsed).Rows.Single().ContainsKey("a")
            || gqlGraph.ExecuteExpr(new Expr.BinaryOp(new Expr.Literal(new Literal.Integer(6)), BinOp.Mul,
                new Expr.Literal(new Literal.Integer(7)))) is not GqlValue.Integer(42))
            throw new InvalidOperationException("Edited expressions did not compile or evaluate through Rust.");

        using var editedMutation = GqlStatement.FromAst(new MutationStatement(null, null, null,
            new MutationClause.Create(new CreateClause([new CreatePattern.Node("before", "AstNode", [], null)])),
            null, null));
        if (editedMutation.MutationAst()?.Mutation is not MutationClause.Create { Clause.Patterns: [CreatePattern.Node { Variable: "before" }] }
            || gqlGraph.Execute(editedMutation).Mutation is not { NodesCreated: 1 })
            throw new InvalidOperationException("An edited mutation AST did not round-trip through Rust.");

        using var ddlTree = GqlStatement.FromAst(new DdlStatement.SetLabelAppendOnly("AstNode", true));
        using var adminTree = GqlStatement.FromAst(new AdminStatement.CreateUser("fixture",
            new SecretPlainPassword(new byte[] { 0, 255 })));
        if (ddlTree.DdlAst() is not DdlStatement.SetLabelAppendOnly("AstNode", true)
            || adminTree.AdminAst() is not AdminStatement.CreateUser("fixture", var fixtureSecret)
            || !fixtureSecret.CopyBytes().SequenceEqual(new byte[] { 0, 255 }))
            throw new InvalidOperationException("A host statement AST or opaque byte payload changed during transfer.");
        var pathRow = gqlGraph.Execute(boundPath).Rows.Single();
        if (pathRow["p"] is not GqlValue.Path(var gqlPath) || gqlPath.Nodes.Count != 2 || gqlPath.Rels.Count != 1
            || pathRow["r"] is not GqlValue.Relationship(var gqlEdge)
            || gqlPath.Rels[0].Id != gqlEdge.Id || gqlEdge.Id != unchecked((long)matchedEdge.Value)
            || gqlEdge.StartId != unchecked((long)matchStart.Value) || gqlEdge.EndId != unchecked((long)matchEnd.Value)
            || gqlEdge.RelType != "ARC" || gqlEdge.Props["region"] is not GqlValue.Text("eu"))
            throw new InvalidOperationException("GQL path and relationship results changed native IDs.");

        using var filterBindings = GqlStatement.Compile(
            "MATCH (a:Source)-[r:ARC]->(b:Target) WHERE $keep = true SET b.flag = true");
        var editable = filterBindings.MutationAst()!;
        var clause = editable.MatchClause!;
        IReadOnlyDictionary<string, GqlValue> keep = new Dictionary<string, GqlValue> { ["keep"] = new GqlValue.Boolean(true) };
        if (gqlGraph.CompileMatchBindings(clause).Single()["b"] != matchEnd
            || gqlGraph.CompileMatchRows(clause).Single().Edges["r"] != matchedEdge
            || !gqlGraph.CompileMatchForMutation(clause).SequenceEqual(
                [new KeyValuePair<string, NodeId>("a", matchStart), new("b", matchEnd)])
            || gqlGraph.CompileMatchRowsForMutation(clause, editable.WhereClause, keep).Single().Edges["r"] != matchedEdge
            || gqlGraph.CompileMatchRowsForMutation(clause, new WhereClause(new Expr.Literal(new Literal.Boolean(false)))).Count != 0)
            throw new InvalidOperationException("The standalone MATCH helpers lost the editable clauses.");
        var bound = gqlGraph.CompileMatchRows(filterBindings).Single();
        if (bound.Nodes["a"] != matchStart || bound.Nodes["b"] != matchEnd || bound.Edges["r"] != matchedEdge
            || gqlGraph.CompileMatchBindings(boundPath).Single()["b"] != matchEnd
            || !gqlGraph.CompileMatchForMutation(boundPath).SequenceEqual(
                [new KeyValuePair<string, NodeId>("a", matchStart), new("b", matchEnd)])
            || gqlGraph.CompileMatchRowsForMutation(filterBindings,
                new Dictionary<string, GqlValue> { ["keep"] = new GqlValue.Boolean(false) }).Count != 0
            || gqlGraph.CompileMatchRowsForMutation(filterBindings,
                new Dictionary<string, GqlValue> { ["keep"] = new GqlValue.Boolean(true) }).Single().Edges["r"] != matchedEdge)
            throw new InvalidOperationException("Native MATCH binding compilation lost IDs or WHERE semantics.");

        try
        {
            gqlGraph.ExecuteExpr(new Expr.ParamRef(new ParamRef.Named("unbound")));
            throw new InvalidOperationException("An unresolved editable expression was evaluated.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlParameterError)
        {
        }
        if (gqlGraph.Node(matchStart).Label != "Source")
            throw new InvalidOperationException("A rejected editable expression poisoned the graph.");

        ulong rollbackGql = gqlGraph.BeginTransaction();
        var setParameters = new Dictionary<string, GqlValue> { ["keep"] = new GqlValue.Boolean(true) };
        if (gqlGraph.Execute(filterBindings, setParameters, rollbackGql).Mutation?.PropertiesSet != 1
            || gqlGraph.NodeInTransaction(rollbackGql, matchEnd).Properties["flag"] is not Property.Boolean(true)
            || gqlGraph.Node(matchEnd).Properties.ContainsKey("flag"))
            throw new InvalidOperationException("GQL MATCH mutation did not remain inside the transaction.");
        gqlGraph.RollbackTransaction(rollbackGql);
        if (gqlGraph.Node(matchEnd).Properties.ContainsKey("flag"))
            throw new InvalidOperationException("GQL mutation persisted after rollback.");

        using var pipeline = GqlStatement.Compile(
            "MATCH (a:Source)-[:ARC]->(b:Target) WITH b AS target RETURN target");
        if (pipeline.Kind != GqlStatementKind.Pipeline
            || gqlGraph.Execute(pipeline).Rows.Single()["target"] is not GqlValue.Node(var pipelineTarget)
            || pipelineTarget.Id != unchecked((long)matchEnd.Value))
            throw new InvalidOperationException("A parsed GQL pipeline did not execute with its native bindings.");
        using var unboundWrite = GqlStatement.Compile("MATCH (a:Source) WITH 1 AS keep DELETE keep");
        ExpectDiagnostic(ErmyaErrorKind.GqlMutationError, () => gqlGraph.Execute(unboundWrite));

        using var capped = GqlStatement.Compile("MATCH (n) RETURN n");
        try
        {
            gqlGraph.Execute(capped, maxRows: 1);
            throw new InvalidOperationException("The GQL result cap was not passed to the native compiler.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlCompileError
            && error.Diagnostic?.Fields["message"] is ErmyaDiagnosticValue.Text(var message)
            && message.StartsWith(GqlStatement.ResultCapMsgPrefix, StringComparison.Ordinal)
            && error.Message.Contains("exceeds max_result_rows=1", StringComparison.Ordinal))
        {
        }
        try
        {
            gqlGraph.Execute(capped, timeout: TimeSpan.Zero);
            throw new InvalidOperationException("The zero GQL execution budget was ignored.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlCompileError
            && error.Diagnostic?.Fields["message"] is ErmyaDiagnosticValue.Text(var message)
            && message.StartsWith(GqlStatement.TimeoutMsgPrefix, StringComparison.Ordinal)) { }

        using var unwindCreate = GqlStatement.Compile("UNWIND [10, 20, 30] AS x CREATE (:Inventory {value: x})");
        using var pipelineDelete = GqlStatement.Compile("MATCH (n:Inventory) WITH n DELETE n");
        GqlMutationResult? unwindStats = gqlGraph.Execute(unwindCreate).Mutation;
        GqlMutationResult? deleteStats = gqlGraph.Execute(pipelineDelete).Mutation;
        int remainingInventory = gqlGraph.NodesByLabel("Inventory").Count(gqlGraph.NodeVisible);
        if (unwindStats is not { NodesCreated: 3, ContainsUpdates: true }
            || deleteStats is not { NodesDeleted: 3, ContainsUpdates: true } || remainingInventory != 0)
            throw new InvalidOperationException($"Unexpected UNWIND and pipeline mutations. {unwindStats}, {deleteStats}, remaining: {remainingInventory}.");

        using var createEdge = GqlStatement.Compile("MATCH (a:Source), (b:Target) CREATE (a)-[:TEMP]->(b)");
        using var deleteEdge = GqlStatement.Compile("MATCH (:Source)-[r:TEMP]->(:Target) DELETE r");
        if (gqlGraph.Execute(createEdge).Mutation is not { EdgesCreated: 1, NodesCreated: 0, ElementsChanged: 0 })
            throw new InvalidOperationException("The GQL result lost the native edge creation counters.");

        using var connectedDelete = GqlStatement.Compile("MATCH (a:Source) DELETE a");
        var rejected = ExpectDiagnostic(ErmyaErrorKind.DeleteConnectedNode, () => gqlGraph.Execute(connectedDelete));
        if (rejected.Fields["node"] is not ErmyaDiagnosticValue.Unsigned(var connected) || connected != matchStart.Value
            || rejected.Fields["relationships"] is not ErmyaDiagnosticValue.Unsigned(2)
            || gqlGraph.Execute(deleteEdge).Mutation is not { EdgesDeleted: 1, NodesDeleted: 0, ElementsChanged: 0 })
            throw new InvalidOperationException("The GQL result lost the native edge mutation counters.");

        using var bareMerge = GqlStatement.Compile("MERGE (n:Marker {name: 'seed'}) RETURN n");
        if (gqlGraph.Execute(bareMerge).Mutation is not { NodesCreated: 1, LabelsAdded: 1 }
            || gqlGraph.Execute(bareMerge).Mutation is not { ContainsUpdates: false }
            || gqlGraph.NodesByLabel("Marker").Count != 1)
            throw new InvalidOperationException("Repeated GQL MERGE changed the native mutation semantics.");

        var marker = new MergeClause("n", "Marker", [new PropertyExpression("name", new Expr.Literal(new Literal.Text("seed")))],
            OnMatch: new SetClause([new SetAssignment.Property("n", "count", new Expr.Literal(new Literal.Integer(1)))]));
        MergeLookup lookup = gqlGraph.MergeLookup(marker);
        if (lookup.ExistingId is not NodeId markerId || lookup.LookupProps.Single().Value is not Property.Text("seed")
            || gqlGraph.ApplyMergeWrite(marker, lookup).Mutation?.PropertiesSet != 1
            || gqlGraph.Node(markerId).Properties["count"] is not Property.Integer(1))
            throw new InvalidOperationException("The GQL MERGE lookup and write helpers lost their independent inputs.");
        gqlGraph.ApplyMapToNodeMerge(markerId, new Dictionary<string, GqlValue> { ["region"] = new GqlValue.Text("eu") });
        if (!gqlGraph.Node(markerId).Properties.ContainsKey("name"))
            throw new InvalidOperationException("A GQL property merge removed an existing key.");
        gqlGraph.ApplyMapToNodeOverwrite(markerId, new Dictionary<string, GqlValue> { ["count"] = new GqlValue.Integer(2) });
        if (gqlGraph.Node(markerId).Properties.Count != 1 || gqlGraph.Node(markerId).Properties["count"] is not Property.Integer(2))
            throw new InvalidOperationException("A GQL property overwrite did not replace the property set.");

        MutationStatement unwindAst = unwindCreate.MutationAst()!;
        UnwindReadPhase unwindRead = gqlGraph.EvalUnwindAndMatch(unwindAst, unwindAst.UnwindClause!);
        if (unwindRead.Elements.Count != 3 || unwindRead.Rows.Count != 1
            || unwindAst.Mutation is not MutationClause.Create(var createAst)
            || gqlGraph.ApplyUnwindCreateBody(unwindAst.UnwindClause!, createAst, unwindRead.Elements, unwindRead.Rows).NodesCreated != 3)
            throw new InvalidOperationException("The separate GQL UNWIND phases did not preserve their bindings.");
        using var inventoryQuery = GqlStatement.Compile("MATCH (n:Inventory) RETURN n");
        var inventoryRows = gqlGraph.CompileMatchBindings(inventoryQuery);
        if (gqlGraph.ApplyUnwindDeleteBody(inventoryRows, new DeleteClause(false, ["n"])).NodesDeleted != 3)
            throw new InvalidOperationException("The GQL UNWIND delete phase did not consume the supplied rows.");

        MutationStatement boundMutation = filterBindings.MutationAst()!;
        if (gqlGraph.ApplyMatchMutationBody(boundMutation, [bound]).Mutation?.PropertiesSet != 1
            || gqlGraph.Node(matchEnd).Properties["flag"] is not Property.Boolean(true))
            throw new InvalidOperationException("The GQL match write phase did not consume the supplied external binding.");

        Parallel.For(0, 8, index =>
        {
            var parameters = new Dictionary<string, GqlValue>(gqlParameters) { ["1"] = new GqlValue.Integer(index) };
            if (gqlGraph.Execute(scalarStatement, parameters).Rows.Single()["n"] is not GqlValue.Integer(var number)
                || number != index)
                throw new InvalidOperationException("Concurrent execution shared a bound GQL parameter.");
        });
    }

    private static void VerifyBoundMaps()
    {
        using var graph = Graph.New();
        using var create = GqlStatement.Compile("CREATE (n:MapBound $props) RETURN n");
        var properties = new Dictionary<string, GqlValue> { ["state"] = new GqlValue.Text("bound") };
        var parameters = new Dictionary<string, GqlValue> { ["props"] = new GqlValue.Map(properties) };
        using var bound = create.Bind(parameters);
        properties["state"] = new GqlValue.Text("changed");

        if (graph.Execute(bound).Rows.Single()["n"] is not GqlValue.Map(var created)
            || created["state"] is not GqlValue.Text("bound"))
            throw new InvalidOperationException("The GQL handle did not retain an owned map parameter.");

        using var set = GqlStatement.Compile("MATCH (n:MapBound) SET n += $props RETURN n");
        using var boundSet = set.Bind(parameters);
        using var rebound = boundSet.Bind(new Dictionary<string, GqlValue>());
        if (graph.Execute(rebound).Rows.Single()["n"] is not GqlValue.Map(var updated)
            || updated["state"] is not GqlValue.Text("changed"))
            throw new InvalidOperationException("Rebinding lost the whole-entity SET map.");
    }
}
