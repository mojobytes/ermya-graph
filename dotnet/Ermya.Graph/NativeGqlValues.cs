using System.Collections.ObjectModel;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

internal enum GqlValueTag : uint
{
    Null, Boolean, Integer, Float, Text, List, Map, Node, Relationship, Path,
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct GqlValueView(
    ByteView key, ByteView text, nint children, nuint count, ulong scalar, GqlValueTag tag)
{
    internal readonly ByteView Key = key;
    internal readonly ByteView Text = text;
    internal readonly nint Children = children;
    internal readonly nuint Count = count;
    internal readonly ulong Scalar = scalar;
    internal readonly GqlValueTag Tag = tag;
}

internal static class NativeGqlValues
{
    internal const int MaxDepth = 512;
    private static readonly int Stride = Marshal.SizeOf<GqlValueView>();

    internal static GqlValue FromProperty(Property property)
    {
        ArgumentNullException.ThrowIfNull(property);
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        var view = inputs.EncodeValue(default, property);
        var result = new NativeResult<GqlValue>();
        ErmyaErrorCode status = NativeMethods.GqlFromProperty(in view,
            data => result.Capture(() => Copy(ReadView(data, 0))));
        return result.Read(status);
    }

    internal static Property? ToProperty(GqlValue value)
    {
        Graph.EnsureCompatibleAbi();
        using var inputs = new PinnedInputs();
        GqlValueView view = Encode(inputs, default, value, 0);
        var result = new NativeResult<Property>();
        ErmyaErrorCode status = NativeMethods.GqlToProperty(in view,
            data => result.Capture(() => Marshal.PtrToStructure<PropertyView>(data).Decode()));
        return result.TryRead(status, out var property) ? property : null;
    }

    internal static GqlValueView[] EncodeParameters(
        PinnedInputs inputs, IReadOnlyDictionary<string, GqlValue>? parameters) =>
        parameters is null ? [] : EncodeMap(inputs, parameters, 0);

    private static GqlValueView[] EncodeMap(
        PinnedInputs inputs, IReadOnlyDictionary<string, GqlValue> values, int depth) =>
        values.Select(entry =>
            Encode(inputs, inputs.Pin(NativeUtf8.Encode(entry.Key)), entry.Value, depth)).ToArray();

    internal static GqlValueView Encode(PinnedInputs inputs, ByteView key, GqlValue value, int depth)
    {
        if (depth >= MaxDepth)
            throw new ArgumentException($"GQL value nesting exceeds {MaxDepth} levels.", nameof(value));

        return value switch
        {
            GqlValue.Null => Scalar(key, GqlValueTag.Null, 0),
            GqlValue.Boolean boolean => Scalar(key, GqlValueTag.Boolean, boolean.Value ? 1UL : 0UL),
            GqlValue.Integer integer => Scalar(key, GqlValueTag.Integer, unchecked((ulong)integer.Value)),
            GqlValue.Float number => Scalar(key, GqlValueTag.Float, BitConverter.DoubleToUInt64Bits(number.Value)),
            GqlValue.Text text => new(key, inputs.Pin(NativeUtf8.Encode(text.Value)), 0, 0, 0, GqlValueTag.Text),
            GqlValue.List list => Collection(inputs, key, GqlValueTag.List,
                list.Values.Select(item => Encode(inputs, default, item, depth + 1)).ToArray()),
            GqlValue.Map map => Collection(inputs, key, GqlValueTag.Map, EncodeMap(inputs, map.Values, depth + 1)),
            GqlValue.Node(var node) => Entity(inputs, key, GqlValueTag.Node, node.Id, default, depth,
                new GqlValue.List(node.Labels.Select(label => (GqlValue)new GqlValue.Text(label)).ToArray()),
                new GqlValue.Map(node.Props)),
            GqlValue.Relationship(var edge) => Entity(inputs, key, GqlValueTag.Relationship, edge.Id,
                inputs.Pin(NativeUtf8.Encode(edge.RelType)), depth, new GqlValue.Integer(edge.StartId),
                new GqlValue.Integer(edge.EndId), new GqlValue.Map(edge.Props)),
            GqlValue.Path(var path) => Entity(inputs, key, GqlValueTag.Path, 0, default, depth,
                new GqlValue.List(path.Nodes.Select(node => (GqlValue)new GqlValue.Node(node)).ToArray()),
                new GqlValue.List(path.Rels.Select(edge => (GqlValue)new GqlValue.Relationship(edge)).ToArray())),
            _ => throw new ArgumentException("Expected a GQL parameter value.", nameof(value)),
        };
    }

    private static GqlValueView Entity(PinnedInputs inputs, ByteView key, GqlValueTag tag,
        long id, ByteView text, int depth, params GqlValue[] fields)
    {
        GqlValueView[] items = fields.Select(field => Encode(inputs, default, field, depth + 1)).ToArray();
        return new(key, text, inputs.PinArray(items), (nuint)items.Length, unchecked((ulong)id), tag);
    }

    private static GqlValueView Scalar(ByteView key, GqlValueTag tag, ulong value) =>
        new(key, default, 0, 0, value, tag);

    private static GqlValueView Collection(PinnedInputs inputs, ByteView key, GqlValueTag tag, GqlValueView[] items) =>
        new(key, default, inputs.PinArray(items), (nuint)items.Length, 0, tag);

    internal static IReadOnlyDictionary<string, GqlValue> CopyRow(nint data, nuint count)
    {
        int length = checked((int)count);
        var row = new Dictionary<string, GqlValue>(length, StringComparer.Ordinal);
        for (int i = 0; i < length; i++)
        {
            var field = ReadView(data, i);
            row.Add(NativeUtf8.Decode(field.Key), Copy(field));
        }
        return new ReadOnlyDictionary<string, GqlValue>(row);
    }

    internal static GqlValue Copy(nint value) => Copy(ReadView(value, 0));

    private static GqlValue Copy(GqlValueView value) => value.Tag switch
    {
        GqlValueTag.Null => new GqlValue.Null(),
        GqlValueTag.Boolean when value.Scalar <= 1 => new GqlValue.Boolean(value.Scalar != 0),
        GqlValueTag.Integer => new GqlValue.Integer(unchecked((long)value.Scalar)),
        GqlValueTag.Float => new GqlValue.Float(BitConverter.UInt64BitsToDouble(value.Scalar)),
        GqlValueTag.Text => new GqlValue.Text(NativeUtf8.Decode(value.Text)),
        GqlValueTag.List => new GqlValue.List(CopyList(value)),
        GqlValueTag.Map => new GqlValue.Map(CopyRow(value.Children, value.Count)),
        GqlValueTag.Node when value.Count == 2 => new GqlValue.Node(new GqlNode(unchecked((long)value.Scalar),
            CopyList(Child(value, 0), Label), Map(Child(value, 1)))),
        GqlValueTag.Relationship when value.Count == 3 => new GqlValue.Relationship(new GqlRelationship(
            unchecked((long)value.Scalar), Id(Child(value, 0)), Id(Child(value, 1)), NativeUtf8.Decode(value.Text),
            Map(Child(value, 2)))),
        GqlValueTag.Path when value.Count == 2 => new GqlValue.Path(new GqlPath(
            CopyList(Child(value, 0), Node), CopyList(Child(value, 1), Relationship))),
        _ => throw InvalidValue(),
    };

    private static IReadOnlyList<GqlValue> CopyList(GqlValueView value) => CopyList(value, Copy);

    private static IReadOnlyList<T> CopyList<T>(GqlValueView view, Func<GqlValueView, T> convert)
    {
        if (view.Tag != GqlValueTag.List)
            throw InvalidValue();
        var values = new T[checked((int)view.Count)];
        for (int index = 0; index < values.Length; index++)
            values[index] = convert(Child(view, index));
        return Array.AsReadOnly(values);
    }

    private static IReadOnlyDictionary<string, GqlValue> Map(GqlValueView view) =>
        view.Tag == GqlValueTag.Map ? CopyRow(view.Children, view.Count) : throw InvalidValue();

    private static long Id(GqlValueView value) =>
        value.Tag == GqlValueTag.Integer ? unchecked((long)value.Scalar) : throw InvalidValue();

    private static string Label(GqlValueView value) =>
        value.Tag == GqlValueTag.Text ? NativeUtf8.Decode(value.Text) : throw InvalidValue();

    private static GqlNode Node(GqlValueView value) =>
        Copy(value) is GqlValue.Node(var node) ? node : throw InvalidValue();

    private static GqlRelationship Relationship(GqlValueView value) =>
        Copy(value) is GqlValue.Relationship(var relationship) ? relationship : throw InvalidValue();

    private static GqlValueView Child(GqlValueView value, int index) => ReadView(value.Children, index);

    private static GqlValueView ReadView(nint data, int index) =>
        Marshal.PtrToStructure<GqlValueView>(data + checked(index * Stride));

    private static ErmyaException InvalidValue() => new("The embedded engine returned an invalid GQL value.");
}
