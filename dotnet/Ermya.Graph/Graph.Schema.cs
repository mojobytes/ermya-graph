using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal enum SchemaEntryKind : uint
{
    Index,
    UniqueConstraint,
}

internal static partial class NativeMethods
{
    [DllImport(Library, EntryPoint = "ermya_graph_declare_unique_edge_type", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode DeclareUniqueEdgeType(GraphHandle handle, byte[] label, nuint length);

    [DllImport(Library, EntryPoint = "ermya_graph_declare_composite_node_key", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode DeclareCompositeNodeKey(
        GraphHandle handle, byte[] label, nuint length, [In] ByteView[] names, nuint count);

    [DllImport(Library, EntryPoint = "ermya_graph_persist_schema", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode PersistSchema(GraphHandle handle);
    [DllImport(Library, EntryPoint = "ermya_graph_change_schema_entry", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ChangeSchemaEntry(
        GraphHandle handle, SchemaEntryKind kind, byte add,
        byte[] label, nuint labelLength, byte[] property, nuint propertyLength);

    [DllImport(Library, EntryPoint = "ermya_graph_has_schema_entry", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode HasSchemaEntry(
        GraphHandle handle, SchemaEntryKind kind,
        byte[] label, nuint labelLength, byte[] property, nuint propertyLength, out byte exists);

    [DllImport(Library, EntryPoint = "ermya_graph_set_label_append_only", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SetLabelAppendOnly(GraphHandle handle, byte[] label, nuint length, byte enabled);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint SchemaReceiver(uint kind, ByteView label, ByteView property, ulong since);

    [DllImport(Library, EntryPoint = "ermya_graph_schema_catalog", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SchemaCatalog(GraphHandle handle, SchemaReceiver receive);

}

public sealed partial class Graph
{
    public void DeclareUniqueEdgeType(string label)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(label);
        NativeMethods.CheckStatus(NativeMethods.DeclareUniqueEdgeType(handle, utf8, (nuint)utf8.Length));
    }

    public void DeclareCompositeNodeKey(string label, IReadOnlyList<string> properties)
    {
        EnsureUsable();
        ArgumentNullException.ThrowIfNull(properties);
        byte[] utf8 = NativeUtf8.Encode(label);
        using var buffers = new PinnedInputs();
        ByteView[] names = properties.Select(name => buffers.Pin(NativeUtf8.Encode(name))).ToArray();
        NativeMethods.CheckStatus(NativeMethods.DeclareCompositeNodeKey(
            handle, utf8, (nuint)utf8.Length, names, (nuint)names.Length));
    }

    public void PersistSchema()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.PersistSchema(handle));
    }

    public void AddIndex(string label, string property) =>
        ChangeSchemaEntry(SchemaEntryKind.Index, true, label, property);

    public void RemoveIndex(string label, string property) =>
        ChangeSchemaEntry(SchemaEntryKind.Index, false, label, property);

    public bool HasIndex(string label, string property) =>
        HasSchemaEntry(SchemaEntryKind.Index, label, property);

    public void AddUniqueConstraint(string label, string property) =>
        ChangeSchemaEntry(SchemaEntryKind.UniqueConstraint, true, label, property);

    public void RemoveUniqueConstraint(string label, string property) =>
        ChangeSchemaEntry(SchemaEntryKind.UniqueConstraint, false, label, property);

    public bool HasUniqueConstraint(string label, string property) =>
        HasSchemaEntry(SchemaEntryKind.UniqueConstraint, label, property);

    private void ChangeSchemaEntry(SchemaEntryKind kind, bool add, string label, string property)
    {
        EnsureUsable();
        byte[] labelBytes = NativeUtf8.Encode(label);
        byte[] propertyBytes = NativeUtf8.Encode(property);
        NativeMethods.CheckStatus(NativeMethods.ChangeSchemaEntry(
            handle, kind, add ? (byte)1 : (byte)0,
            labelBytes, (nuint)labelBytes.Length, propertyBytes, (nuint)propertyBytes.Length));
    }

    private bool HasSchemaEntry(SchemaEntryKind kind, string label, string property)
    {
        EnsureUsable();
        byte[] labelBytes = NativeUtf8.Encode(label);
        byte[] propertyBytes = NativeUtf8.Encode(property);
        NativeMethods.CheckStatus(NativeMethods.HasSchemaEntry(
            handle, kind, labelBytes, (nuint)labelBytes.Length, propertyBytes, (nuint)propertyBytes.Length, out byte exists));
        return exists != 0;
    }

    public void SetLabelAppendOnly(string label, bool enabled)
    {
        EnsureUsable();
        byte[] utf8 = NativeUtf8.Encode(label);
        NativeMethods.CheckStatus(NativeMethods.SetLabelAppendOnly(
            handle, utf8, (nuint)utf8.Length, enabled ? (byte)1 : (byte)0));
    }

    public SchemaCatalog SchemaCatalog()
    {
        EnsureUsable();
        return ReadSchemaCatalog(receive => NativeMethods.SchemaCatalog(handle, receive));
    }

    internal static SchemaCatalog ReadSchemaCatalog(Func<NativeMethods.SchemaReceiver, ErmyaErrorCode> read)
    {
        var indexes = new List<IndexDecl>();
        var constraints = new List<ConstraintDecl>();
        var appendOnly = new List<AppendOnlyDecl>();
        var snapshot = new SchemaCatalog(indexes.AsReadOnly(), constraints.AsReadOnly(), appendOnly.AsReadOnly());
        var result = new NativeResult<SchemaCatalog>();
        ErmyaErrorCode status = read((kind, label, property, since) => result.Capture(() =>
        {
            string name = NativeUtf8.Decode(label);
            switch (kind)
            {
                case 0:
                    indexes.Add(new IndexDecl(name, NativeUtf8.Decode(property)));
                    break;
                case 1:
                    constraints.Add(new ConstraintDecl(name, NativeUtf8.Decode(property)));
                    break;
                case 2:
                    appendOnly.Add(new AppendOnlyDecl(name, since));
                    break;
                default:
                    throw new ErmyaException($"Unknown schema declaration kind {kind}.");
            }
            return snapshot;
        }));
        result.Check(status);
        return snapshot;
    }
}
