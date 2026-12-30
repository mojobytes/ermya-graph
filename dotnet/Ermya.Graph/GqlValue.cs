namespace Ermya.Graph;

public abstract record GqlValue
{
    private GqlValue() { }

    public sealed record Null : GqlValue;
    public sealed record Boolean(bool Value) : GqlValue;
    public sealed record Integer(long Value) : GqlValue;
    public sealed record Float(double Value) : GqlValue;
    public sealed record Text(string Value) : GqlValue;
    public sealed record List(IReadOnlyList<GqlValue> Values) : GqlValue;
    public sealed record Map(IReadOnlyDictionary<string, GqlValue> Values) : GqlValue;
    public sealed record Node(GqlNode Value) : GqlValue;
    public sealed record Relationship(GqlRelationship Value) : GqlValue;
    public sealed record Path(GqlPath Value) : GqlValue;

    public static GqlValue FromProperty(Property property) => NativeGqlValues.FromProperty(property);

    public Property? ToProperty() => NativeGqlValues.ToProperty(this);
}

public sealed record GqlNode(long Id, IReadOnlyList<string> Labels, IReadOnlyDictionary<string, GqlValue> Props);

public sealed record GqlRelationship(
    long Id, long StartId, long EndId, string RelType, IReadOnlyDictionary<string, GqlValue> Props);

public sealed record GqlPath(IReadOnlyList<GqlNode> Nodes, IReadOnlyList<GqlRelationship> Rels);

public sealed record GqlMutationResult(
    ulong NodesCreated, ulong EdgesCreated, ulong NodesDeleted, ulong EdgesDeleted,
    ulong PropertiesSet, ulong LabelsAdded, ulong ElementsChanged)
{
    public bool ContainsUpdates =>
        (NodesCreated | EdgesCreated | NodesDeleted | EdgesDeleted | PropertiesSet | LabelsAdded | ElementsChanged) != 0;
}

public sealed record GqlResult(
    IReadOnlyList<IReadOnlyDictionary<string, GqlValue>> Rows, GqlMutationResult? Mutation);
