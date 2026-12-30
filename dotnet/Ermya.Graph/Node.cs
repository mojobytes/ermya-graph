namespace Ermya.Graph;

/// <summary>A managed snapshot of a node and its properties.</summary>
public sealed record Node(NodeId Id, string Label, IReadOnlyDictionary<string, Property> Properties);
