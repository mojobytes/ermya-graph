namespace Ermya.Graph;

public sealed record IndexDecl(string Label, string Property);
public sealed record ConstraintDecl(string Label, string Property);
public sealed record AppendOnlyDecl(string Label, ulong SinceNodeId);

/// <summary>A snapshot of the native graph's schema catalog.</summary>
public sealed record SchemaCatalog(
    IReadOnlyList<IndexDecl> Indexes,
    IReadOnlyList<ConstraintDecl> Constraints,
    IReadOnlyList<AppendOnlyDecl> AppendOnlyLabels)
{
    public ulong? AppendOnlySince(string label)
    {
        ArgumentNullException.ThrowIfNull(label);
        return AppendOnlyLabels.FirstOrDefault(declaration => declaration.Label == label)?.SinceNodeId;
    }

    public bool IsLabelAppendOnly(string label) => AppendOnlySince(label).HasValue;
}
