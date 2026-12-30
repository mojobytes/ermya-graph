using System.Runtime.InteropServices;

namespace Ermya.Graph;

public static class SchemaCodec
{
    public static ReadOnlyMemory<byte> SchemaMagic => ReadInfo().Magic;
    public static ushort SchemaVersion => ReadInfo().Version;

    public static byte[] Serialize(SchemaCatalog catalog)
    {
        ArgumentNullException.ThrowIfNull(catalog);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        SchemaEntryView Encode(uint kind, string label, string? property, ulong since) =>
            new(kind, inputs.Pin(NativeUtf8.Encode(label)),
                property is null ? default : inputs.Pin(NativeUtf8.Encode(property)), since);
        SchemaEntryView[] entries = catalog.Indexes.Select(entry => Encode(0, entry.Label, entry.Property, 0))
            .Concat(catalog.Constraints.Select(entry => Encode(1, entry.Label, entry.Property, 0)))
            .Concat(catalog.AppendOnlyLabels.Select(entry => Encode(2, entry.Label, null, entry.SinceNodeId)))
            .ToArray();
        var result = new NativeResult<byte[]>();
        ErmyaErrorCode status = NativeMethods.SerializeSchema(inputs.PinArray(entries), (nuint)entries.Length,
            bytes => result.Capture(bytes.Copy));
        return result.Read(status);
    }

    public static SchemaCatalog Deserialize(ReadOnlySpan<byte> bytes)
    {
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        ByteView encoded = inputs.Pin(bytes.ToArray());
        return Graph.ReadSchemaCatalog(receive => NativeMethods.DeserializeSchema(encoded, receive));
    }

    private static (ushort Version, byte[] Magic) ReadInfo()
    {
        Graph.EnsureCompatibleAbi();
        var result = new NativeResult<(ushort, byte[])>();
        ErmyaErrorCode status = NativeMethods.ReadSchemaInfo((version, magic) =>
            result.Capture(() => (version, magic.Copy())));
        return result.Read(status);
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct SchemaEntryView(uint kind, ByteView label, ByteView property, ulong since)
{
    private readonly uint kind = kind;
    private readonly ByteView label = label;
    private readonly ByteView property = property;
    private readonly ulong since = since;
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint SchemaInfoReceiver(ushort version, ByteView magic);

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint SchemaBytesReceiver(ByteView bytes);

    [DllImport(Library, EntryPoint = "ermya_schema_codec_info", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadSchemaInfo(SchemaInfoReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_schema_serialize", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode SerializeSchema(nint entries, nuint count, SchemaBytesReceiver receive);

    [DllImport(Library, EntryPoint = "ermya_schema_deserialize", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode DeserializeSchema(ByteView bytes, SchemaReceiver receive);
}
