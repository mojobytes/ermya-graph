namespace Ermya.Graph;

public abstract record IndexEntityId
{
    private IndexEntityId() { }

    public sealed record Node(NodeId Value) : IndexEntityId;
    public sealed record Edge(EdgeId Value) : IndexEntityId;
}

public abstract record IndexEntity
{
    private IndexEntity() { }

    public sealed record Node(global::Ermya.Graph.Node Value) : IndexEntity;
    public sealed record Edge(global::Ermya.Graph.Edge Value) : IndexEntity;

    public IndexEntityId Id => this switch
    {
        Node node => new IndexEntityId.Node(node.Value.Id),
        Edge edge => new IndexEntityId.Edge(edge.Value.Id),
        _ => throw new InvalidOperationException("Unknown index entity type."),
    };
}

/// <summary>Callbacks run synchronously. An index callback cannot access its owning graph.</summary>
public interface ISecondaryIndex
{
    string Name { get; }
    void Clear();
    void Apply(IndexEntity? before, IndexEntity? after);
    IReadOnlyList<IndexEntityId> Lookup(ReadOnlyMemory<byte> key);
    IReadOnlyList<ReadOnlyMemory<byte>> Keys(IndexEntity entity);
}
