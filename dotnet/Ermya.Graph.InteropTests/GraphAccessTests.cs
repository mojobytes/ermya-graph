using Ermya.Graph;

internal static class GraphAccessTests
{
    internal static void Run()
    {
        VerifyFloatPredicates();
        VerifyAccess(new MemoryGraph());
        using (var graph = Graph.New())
            VerifyAccess(graph);

        NodeId first = new(0);
        NodeId second = new(1);
        EdgeId edge = new(0);
        var substitute = new SnapshotGraph(
            [new Node(first, "Source", Properties.Create()),
             new Node(second, "Target", Properties.Create(("state", new Property.Text("ready"))))],
            [new Edge(edge, "ARC", first, second, Properties.Create())]);
        IGraphReadAccess access = substitute;
        using var query = GqlStatement.Compile("MATCH (a:Source)-[r:ARC]->(b:Target) RETURN b.state AS state, r AS edge");
        GqlResult result = Graph.ExecuteWithAccess(access, query);
        if (result.Rows.Single()["state"] is not GqlValue.Text("ready")
            || result.Rows.Single()["edge"] is not GqlValue.Relationship(var matched)
            || matched.Id != unchecked((long)edge.Value))
            throw new InvalidOperationException("The GQL compiler did not use the substitute graph's entities.");
        if (!new NeighborQuery(access, first).Direction(Direction.Outgoing).Label("ARC").NodeIds().SequenceEqual([second])
            || new NeighborQuery(access, first).Collect().Single().Id != edge
            || new SubgraphQuery(access, first).Direction(Direction.Outgoing).MaxDepth(1).Extract().Edges.Single().Id != edge
            || !new TraversalBuilder(access, first).Direction(Direction.Outgoing).Dfs().Collect().SequenceEqual([first, second])
            || new TraversalBuilder(access, first).CollectPaths().Last().Edges.Single() != edge
            || new PatternBuilder(access).Node("a").Label("Source").EdgeVar("r", Direction.Outgoing)
                .Node("b").Execute().Single().GetEdge("r").Id != edge)
            throw new InvalidOperationException("A native query builder bypassed the substitute graph.");

        substitute.Fail = true;
        try
        {
            Graph.ExecuteWithAccess(substitute, query);
            throw new InvalidOperationException("The substitute graph's callback failure was hidden.");
        }
        catch (FormatException error) when (error.Message == "access callback")
        {
        }
        substitute.Fail = false;
        if (Graph.ExecuteWithAccess(substitute, query).Rows.Count != 1)
            throw new InvalidOperationException("A failing GraphAccess call leaked state into the next call.");
        substitute.FailAsMissing = true;
        try
        {
            Graph.ExecuteWithAccess(substitute, query);
            throw new InvalidOperationException("An infallible GraphAccess call hid a missing-entity exception.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.NodeNotFound)
        {
        }

        using var native = Graph.New();
        using var write = GqlStatement.Compile("CREATE (:Forbidden)");
        try
        {
            Graph.ExecuteWithAccess(native, write);
            throw new InvalidOperationException("The read-only native graph route accepted a mutation.");
        }
        catch (ErmyaException error) when (error.Code == ErmyaErrorCode.GqlUnsupported
            && error.Diagnostic?.Kind == ErmyaErrorKind.GqlUnsupported)
        {
        }
        if (native.NodeCount != 0)
            throw new InvalidOperationException("The read-only native graph route wrote data.");
    }

    private static void VerifyFloatPredicates()
    {
        using var graph = Graph.New();
        var positive = new Property.Float(0.0);
        var negative = new Property.Float(-0.0);
        var nan = new Property.Float(double.NaN);
        NodeId first = graph.AddNode("Number", Properties.Create(("value", positive)));
        NodeId second = graph.AddNode("Number", Properties.Create(("value", negative)));
        NodeId third = graph.AddNode("Number", Properties.Create(("value", nan)));
        var snapshot = new SnapshotGraph([graph.Node(first), graph.Node(second), graph.Node(third)], []);
        foreach (Property.Float value in new[] { positive, negative, nan })
        {
            NodeId[] expected = double.IsNaN(value.Value) ? [] : [first, second];
            foreach (IGraphReadAccess provider in new IGraphReadAccess[] { graph, snapshot })
            {
                if (!provider.NodesByLabelAndProperty("Number", "value", value).ToHashSet().SetEquals(expected)
                    || !new PatternBuilder(provider).Node("n").Label("Number").WhereProp("value", value)
                        .Execute().Select(match => match.GetNode("n").Id).ToHashSet().SetEquals(expected))
                    throw new InvalidOperationException("The graph providers disagree on float predicate equality.");
            }
        }
    }

    private static void VerifyAccess(IGraphAccess graph)
    {
        NodeId first = graph.AddNode("Source", Properties.Create(("rank", new Property.Integer(10))));
        NodeId second = graph.AddNode("Target", Properties.Create());
        EdgeId edge = graph.AddEdge("ARC", first, second, null);
        if (graph.NodeCount != 2 || graph.EdgeCount != 1
            || !graph.NodeIds().ToHashSet().SetEquals([first, second])
            || !graph.NodeExists(first) || !graph.NodeVisible(second)
            || graph.NodeLabel(first) != "Source" || graph.Node(first).Id != first
            || graph.NodeProjected(first, ["rank"]).Properties["rank"].AsI64() != 10
            || !graph.NodesByLabelAndProperty("Source", "rank", new Property.Integer(10)).SequenceEqual([first])
            || !graph.NodesByLabelAndPropertyRange("Source", "rank", 10, 11).SequenceEqual([first])
            || !graph.NodesByLabelWithoutProperty("Target", "rank").SequenceEqual([second])
            || graph.MaxNodeByProperty("Source", "rank") != first
            || !graph.EdgesByLabel("ARC").SequenceEqual([edge]) || graph.Edge(edge).Target != second
            || graph.IncomingEdges(second).Single().Id != edge || graph.IncomingEdgesByLabel(second, "ARC").Single().Id != edge
            || graph.OutgoingEdges(first).Single().Id != edge || graph.OutgoingEdgesByLabel(first, "ARC").Single().Id != edge)
            throw new InvalidOperationException("The graph provider changed the read contract.");
        graph.UpdateNode(graph.Node(first) with { Label = "Changed" });
        graph.UpdateEdge(graph.Edge(edge) with { Label = "UPDATED" });
        if (graph.RemoveEdge(edge).Label != "UPDATED" || graph.EdgeCount != 0
            || graph.RemoveNode(first).Label != "Changed" || graph.NodeCount != 1 || graph.NodeVisible(first))
            throw new InvalidOperationException("The graph provider changed the write contract.");
    }

    private class SnapshotGraph(IEnumerable<Node> initialNodes, IEnumerable<Edge> initialEdges) : IGraphReadAccess
    {
        protected readonly Dictionary<NodeId, Node> nodes = initialNodes.ToDictionary(node => node.Id);
        protected readonly Dictionary<EdgeId, Edge> edges = initialEdges.ToDictionary(edge => edge.Id);

        public bool Fail { get; set; }
        public bool FailAsMissing { get; set; }
        public IReadOnlyList<NodeId> NodeIds() => nodes.Keys.ToArray();

        public IReadOnlyList<NodeId> NodesByLabel(string label) =>
            Fail ? throw new FormatException("access callback")
            : FailAsMissing ? throw new ErmyaException("missing inside an infallible callback", ErmyaErrorCode.NodeNotFound)
            : nodes.Values.Where(node => node.Label == label).Select(node => node.Id).ToArray();

        public Node Node(NodeId id) => nodes.GetValueOrDefault(id)
            ?? throw new ErmyaException($"Unknown node {id.Value}.", ErmyaErrorCode.NodeNotFound);

        public Node NodeProjected(NodeId id, IReadOnlyList<string> keys)
        {
            Node node = Node(id);
            return node with { Properties = node.Properties.Where(property => keys.Contains(property.Key))
                .ToDictionary(StringComparer.Ordinal) };
        }

        public bool NodeExists(NodeId id) => nodes.ContainsKey(id);
        public nuint NodeCount => (nuint)nodes.Count;
        public IReadOnlyList<EdgeId> EdgesByLabel(string label) =>
            edges.Values.Where(edge => edge.Label == label).Select(edge => edge.Id).ToArray();

        public Edge Edge(EdgeId id) => edges.GetValueOrDefault(id)
            ?? throw new ErmyaException($"Unknown edge {id.Value}.", ErmyaErrorCode.EdgeNotFound);

        public nuint EdgeCount => (nuint)edges.Count;
        public IReadOnlyList<Edge> OutgoingEdges(NodeId id)
        {
            _ = Node(id);
            return edges.Values.Where(edge => edge.Source == id).ToArray();
        }

        public IReadOnlyList<Edge> IncomingEdges(NodeId id)
        {
            _ = Node(id);
            return edges.Values.Where(edge => edge.Target == id).ToArray();
        }

    }

    private sealed class MemoryGraph() : SnapshotGraph([], []), IGraphAccess
    {
        private ulong nextNode;
        private ulong nextEdge;

        public NodeId AddNode(string label, IReadOnlyDictionary<string, Property> properties)
        {
            var id = new NodeId(nextNode++);
            nodes.Add(id, new Node(id, label, properties));
            return id;
        }

        public EdgeId AddEdge(string label, NodeId source, NodeId target, IReadOnlyDictionary<string, Property>? properties)
        {
            _ = Node(source);
            _ = Node(target);
            var id = new EdgeId(nextEdge++);
            edges.Add(id, new Edge(id, label, source, target, properties ?? new Dictionary<string, Property>()));
            return id;
        }

        public void UpdateNode(Node node)
        {
            _ = Node(node.Id);
            nodes[node.Id] = node;
        }

        public void UpdateEdge(Edge edge)
        {
            _ = Edge(edge.Id);
            edges[edge.Id] = edge;
        }

        public Node RemoveNode(NodeId id)
        {
            Node node = Node(id);
            foreach (Edge edge in OutgoingEdges(id).Concat(IncomingEdges(id)))
                edges.Remove(edge.Id);
            nodes.Remove(id);
            return node;
        }

        public Edge RemoveEdge(EdgeId id)
        {
            Edge edge = Edge(id);
            edges.Remove(id);
            return edge;
        }
    }
}
