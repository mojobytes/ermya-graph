namespace Ermya.Graph;

internal enum PatternOperationKind : byte
{
    Node = 1,
    Edge,
    EdgeVar,
    Label,
    NodeProperty,
    EdgeProperty,
}

internal readonly record struct PatternOperation(
    PatternOperationKind Kind, string Text, Direction Direction = default, Property? Value = null);

public sealed class PatternBuilder
{
    private readonly IGraphReadAccess graph;
    private readonly PatternOperation[] operations;
    private readonly string[]? projection;

    public PatternBuilder(IGraphReadAccess graph) : this(graph ?? throw new ArgumentNullException(nameof(graph)), [], null) { }

    private PatternBuilder(IGraphReadAccess graph, PatternOperation[] operations, string[]? projection)
    {
        this.graph = graph;
        this.operations = operations;
        this.projection = projection;
    }

    public PatternBuilder Node(string variable) => Append(PatternOperationKind.Node, variable);
    public PatternBuilder Edge(Direction direction) => Append(PatternOperationKind.Edge, "", direction);
    public PatternBuilder EdgeVar(string variable, Direction direction) =>
        Append(PatternOperationKind.EdgeVar, variable, direction);
    public PatternBuilder Label(string label) => Append(PatternOperationKind.Label, label);
    public PatternBuilder WhereProp(string key, Property value) =>
        Append(PatternOperationKind.NodeProperty, key, value: value ?? throw new ArgumentNullException(nameof(value)));
    public PatternBuilder WhereEdgeProp(string key, Property value) =>
        Append(PatternOperationKind.EdgeProperty, key, value: value ?? throw new ArgumentNullException(nameof(value)));

    public PatternBuilder Project(IReadOnlyList<string> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        return new(graph, operations, keys.ToArray());
    }

    /// <summary>Returns copied bindings that remain readable after the graph is disposed.</summary>
    public IReadOnlyList<PatternMatch> Execute() =>
        graph is Graph native ? native.MatchPattern(operations, projection) : Graph.PatternWithAccess(graph, operations, projection);

    private PatternBuilder Append(PatternOperationKind kind, string text, Direction direction = default,
        Property? value = null)
    {
        ArgumentNullException.ThrowIfNull(text);
        return new(graph, [..operations, new PatternOperation(kind, text, direction, value)], projection);
    }
}
