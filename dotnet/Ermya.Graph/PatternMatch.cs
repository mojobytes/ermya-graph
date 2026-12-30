namespace Ermya.Graph;

public sealed class PatternMatch
{
    private readonly Dictionary<string, Node> nodes;
    private readonly Dictionary<string, Edge> edges;

    internal IReadOnlyDictionary<string, Node> Nodes => nodes;
    internal IReadOnlyDictionary<string, Edge> Edges => edges;

    internal PatternMatch(Dictionary<string, Node> nodes, Dictionary<string, Edge> edges)
    {
        this.nodes = nodes;
        this.edges = edges;
    }

    public static PatternMatch Empty() => new(new(StringComparer.Ordinal), new(StringComparer.Ordinal));

    public Node GetNode(string variable) => GetBinding(nodes, variable);
    public Edge GetEdge(string variable) => GetBinding(edges, variable);

    public PatternMatch Merge(PatternMatch other)
    {
        ArgumentNullException.ThrowIfNull(other);
        return new(MergeBindings(nodes, other.nodes), MergeBindings(edges, other.edges));
    }

    private static T GetBinding<T>(Dictionary<string, T> bindings, string variable) =>
        bindings.TryGetValue(variable, out T? value)
            ? value
            : throw new ErmyaException($"No binding for '{variable}'.", ErmyaErrorCode.PatternVariableNotFound);

    private static Dictionary<string, T> MergeBindings<T>(Dictionary<string, T> first, Dictionary<string, T> second)
    {
        var merged = new Dictionary<string, T>(first, StringComparer.Ordinal);
        foreach (var (key, value) in second)
            merged[key] = value;
        return merged;
    }
}
