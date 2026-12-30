namespace Ermya.Graph;

/// <summary>A managed snapshot of a directed edge and its properties.</summary>
public sealed record Edge(
    EdgeId Id, string Label, NodeId Source, NodeId Target, IReadOnlyDictionary<string, Property> Properties);
