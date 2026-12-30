using Ermya.Graph;
using static TestAssertions;

internal static class QueryTests
{
    internal static void Run()
    {
        using var walks = Graph.New();
        NodeId start = walks.AddNode("Start");
        NodeId middle = walks.AddNode("Middle", new Dictionary<string, Property> { ["depth"] = new Property.Integer(1) });
        NodeId end = walks.AddNode("End");
        EdgeId first = walks.AddEdge("R", start, middle, new Dictionary<string, Property> { ["tag"] = new Property.Text("雪") });
        EdgeId second = walks.AddEdge("R", middle, end);
        EdgeId reverse = walks.AddEdge("", end, start);
        if (!walks.Neighbors(start).Direction(Direction.Outgoing).Label("R").NodeIds().SequenceEqual([middle])
            || !walks.Neighbors(start).Direction(Direction.Incoming).Label("").Collect().Select(edge => edge.Source).SequenceEqual([end])
            || walks.ShortestPath(start, end).Direction(Direction.Outgoing).Label("R").Find() is not GraphPath path
            || !path.Nodes.SequenceEqual([start, middle, end]) || !path.Edges.SequenceEqual([first, second])
            || walks.ShortestPath(start, end).Direction(Direction.Incoming).Label("R").Find() is not null
            || !walks.Traverse(start).Direction(Direction.Outgoing).Label("R").MaxDepth(1).Bfs().Collect().SequenceEqual([start, middle])
            || !walks.Traverse(start).Direction(Direction.Outgoing).Label("R").Dfs().CollectPaths().Last().Nodes.SequenceEqual([start, middle, end])
            || new NeighborQuery(walks, start).Direction(Direction.Both).NodeIds().ToHashSet().SetEquals([middle, end]) is false
            || walks.ShortestPath(start, end).Find()?.Edges.Single() != reverse)
            throw new InvalidOperationException("The graph query results differed from native direction, path or depth semantics.");

        GraphPath builtPath = new();
        if (!builtPath.IsEmpty || builtPath.Start is not null || builtPath.End is not null)
            throw new InvalidOperationException("A new path should have no endpoints.");
        builtPath.Push(start, second);
        builtPath.Push(middle, first);
        GraphPath singlePath = GraphPath.Single(start);
        if (builtPath.Start != start || builtPath.End != middle || builtPath.Length != 1
            || !builtPath.Edges.SequenceEqual([first]) || !singlePath.IsEmpty || singlePath.Start != start
            || singlePath.End != start || !walks.Traverse(start).Direction(Direction.Both).MaxDepth(0).Collect().SequenceEqual([start]))
            throw new InvalidOperationException("Path construction or zero-depth traversal differed from native semantics.");

        Subgraph subgraph = new SubgraphQuery(walks, start).Direction(Direction.Outgoing).Label("R").MaxDepth(1).Extract();
        Subgraph trivialSubgraph = walks.Subgraph(start).MaxDepth(0).Extract();
        if (subgraph.IsEmpty || subgraph.NodeCount != 2 || subgraph.EdgeCount != 1
            || !subgraph.Nodes.Select(node => node.Id).SequenceEqual([start, middle])
            || subgraph.Nodes[1].Label != "Middle" || subgraph.Nodes[1].Properties["depth"] is not Property.Integer(1)
            || subgraph.Edges[0].Id != first || subgraph.Edges[0].Properties["tag"] is not Property.Text("雪")
            || trivialSubgraph.NodeCount != 1 || trivialSubgraph.EdgeCount != 0)
            throw new InvalidOperationException("Subgraph snapshots differed from native extraction semantics.");

        NodeId missing = new(ulong.MaxValue);
        var weighted = walks.WeightedShortestPath(start, end).Direction(Direction.Outgoing).Label("R");
        if (weighted.Find() is not (2.0, GraphPath weightedPath)
            || !weightedPath.Nodes.SequenceEqual([start, middle, end])
            || !weightedPath.Edges.SequenceEqual([first, second])
            || weighted.Direction(Direction.Incoming).Find() is not null
            || walks.WeightedShortestPath(start, start).Find() is not (0.0, { Length: 0 }))
            throw new InvalidOperationException("Weighted paths with unit weights differed from native Dijkstra semantics.");

        using var costs = Graph.New();
        NodeId origin = costs.AddNode("Origin");
        NodeId via = costs.AddNode("Via");
        NodeId weightedDestination = costs.AddNode("Destination");
        EdgeId expensive = costs.AddEdge("R", origin, weightedDestination);
        EdgeId cheapFirst = costs.AddEdge("R", origin, via,
            new Dictionary<string, Property> { ["cost"] = new Property.Float(0.75) });
        EdgeId cheapSecond = costs.AddEdge("R", via, weightedDestination,
            new Dictionary<string, Property> { ["cost"] = new Property.Float(1.5) });
        var custom = costs.WeightedShortestPath(origin, weightedDestination).Direction(Direction.Outgoing);
        Edge? copiedEdge = null;
        if (custom.Find()?.Path.Edges.Single() != expensive
            || custom.Weight(edge =>
            {
                copiedEdge = edge;
                return edge.Properties.TryGetValue("cost", out Property? cost) && cost is Property.Float(var value) ? value : 10;
            }).Find() is not (2.25, GraphPath cheapPath)
            || !cheapPath.Edges.SequenceEqual([cheapFirst, cheapSecond])
            || copiedEdge?.Label != "R")
            throw new InvalidOperationException("The weight delegate did not receive a usable edge snapshot or affect the path.");

        Expect<FormatException>(() => custom.Weight(_ => throw new FormatException("weight")).Find());
        Expect<ArgumentOutOfRangeException>(() => custom.Weight(_ => double.NaN).Find());
        Expect<InvalidOperationException>(() => custom.Weight(_ => (double)costs.NodeCount).Find());
        Expect<InvalidOperationException>(() => custom.Weight(_ => (double)Task.Run(() => costs.NodeCount).GetAwaiter().GetResult()).Find());
        if (custom.Find()?.Cost != 1)
            throw new InvalidOperationException("A weight callback failure left the graph unusable.");

        using var weightedShared = costs.Share();
        weightedShared.Write(view =>
        {
            var sharedQuery = view.WeightedShortestPath(origin, weightedDestination);
            Expect<InvalidOperationException>(() => sharedQuery.Weight(_ => (double)Task.Run(
                () => weightedShared.Read(read => read.NodeCount)).GetAwaiter().GetResult()).Find());
            return sharedQuery.Find()?.Cost == 1
                ? true
                : throw new InvalidOperationException("A rejected shared callback invalidated the graph.");
        });

        try
        {
            walks.Subgraph(missing).Extract();
            throw new InvalidOperationException("Subgraph extraction accepted a missing root.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.NodeNotFound)
        {
        }

        NodeId branch = walks.AddNode("Branch");
        walks.AddEdge("R", middle, branch);
        walks.AddEdge("R", start, branch);
        var branching = new TraversalBuilder(walks, start).Direction(Direction.Outgoing).Label("R");
        var bfsBranch = branching.Dfs().Bfs().CollectPaths().Single(candidate => candidate.End == branch);
        if (bfsBranch.Length != 1 || branching.Dfs().Collect().Count != 4)
            throw new InvalidOperationException("Traversal strategy did not preserve the direct breadth-first path.");

        using var disposedQueries = Graph.New();
        TraversalBuilder expiredTraversal = disposedQueries.Traverse(disposedQueries.AddNode("Root"));
        disposedQueries.Dispose();
        Expect<ObjectDisposedException>(() => expiredTraversal.CollectPaths());

        if (Procedures.ResolveProcedure("ermya", "vertex_labels") != ProcedureKind.VertexLabels
            || Procedures.ResolveProcedure("mg", "edge_types") != ProcedureKind.EdgeTypes
            || Procedures.ResolveProcedure("ermya", "snapshot") != ProcedureKind.Snapshot
            || Procedures.ResolveProcedure("ermya", "restore") != ProcedureKind.Restore
            || Procedures.ResolveProcedure("mg", "snapshot") is not null
            || Procedures.ResolveProcedure("ERMYA", "vertex_labels") is not null
            || Procedures.ResolveProcedure(null, "vertex_labels") is not null
            || Procedures.ResolveProcedure("", "vertex_labels") is not null
            || Procedures.ResolveProcedure("ermya", "desconocido") is not null)
            throw new InvalidOperationException("Procedure resolution differed from the native registry.");

        IReadOnlyList<PatternMatch> matches;
        using (var patterns = Graph.New())
        {
            NodeId actor = patterns.AddNode("Actor", new Dictionary<string, Property>
            {
                ["name"] = new Property.Text("A"), ["extra"] = new Property.Integer(99),
            });
            NodeId film = patterns.AddNode("Film", new Dictionary<string, Property>
            {
                ["name"] = new Property.Text("B"), ["extra"] = new Property.Integer(100),
            });
            EdgeId part = patterns.AddEdge("IN", actor, film,
                new Dictionary<string, Property> { ["lead"] = new Property.Boolean(true) });
            patterns.AddEdge("IN", actor, film);
            matches = patterns.Pattern().Node("a").Label("Actor").WhereProp("name", new Property.Text("A"))
                .EdgeVar("role", Direction.Outgoing).Label("IN").WhereEdgeProp("lead", new Property.Boolean(true))
                .Node("f").Label("Film").Project(["name"]).Execute();
            if (matches.Count != 1 || matches[0].GetNode("a").Id != actor
                || matches[0].GetEdge("role").Id != part || matches[0].GetNode("f").Id != film
                || new PatternBuilder(patterns).Node("f").Label("Film").Edge(Direction.Incoming).Label("IN")
                    .Node("a").Execute().Count != 2 || patterns.Pattern().Execute().Count != 0)
                throw new InvalidOperationException("Pattern matches differed from native filter and binding semantics.");
            try
            {
                patterns.Pattern().Node("a").Node("b").Execute();
                throw new InvalidOperationException("Malformed pattern structure was accepted.");
            }
            catch (ErmyaException error) when (error.Code == ErmyaErrorCode.InvalidPattern)
            {
            }
        }
        PatternMatch savedMatch = PatternMatch.Empty().Merge(matches.Single());
        if (savedMatch.GetNode("f").Properties.Count != 1
            || savedMatch.GetNode("f").Properties["name"] is not Property.Text("B")
            || savedMatch.GetEdge("role").Properties["lead"] is not Property.Boolean(true))
            throw new InvalidOperationException("Projected pattern snapshots did not survive graph disposal.");
        using (var contextGraph = Graph.New())
        {
            Expr prop = new Expr.PropAccess("f", "name");
            if (contextGraph.ExecuteExpr(prop, savedMatch) is not GqlValue.Text("B")
                || GqlStatement.ExprSurfaceName(prop) != "f.name"
                || contextGraph.ResolveCreateProps([new PropertyExpression("fromMatch", prop),
                    new PropertyExpression("fromUnwind", new Expr.Var("x"))], savedMatch,
                    ("x", new GqlValue.Integer(7)))["fromUnwind"] is not Property.Integer(7))
                throw new InvalidOperationException("Expression helpers lost the caller's copied bindings or UNWIND variable.");
        }
        try
        {
            savedMatch.GetNode("missing");
            throw new InvalidOperationException("Access to a missing pattern binding succeeded.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.PatternVariableNotFound)
        {
        }
    }
}
