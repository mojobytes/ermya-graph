using System.Collections.ObjectModel;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

[StructLayout(LayoutKind.Sequential)]
internal readonly struct ByteView(nint data, nuint length)
{
    internal readonly nint Data = data;
    internal readonly nuint Length = length;

    internal byte[] Copy()
    {
        if (Length == 0)
            return [];

        var bytes = new byte[checked((int)Length)];
        Marshal.Copy(Data, bytes, 0, bytes.Length);
        return bytes;
    }
}

internal enum PropertyTag : uint
{
    Text = 1,
    Integer = 2,
    Float = 3,
    Boolean = 4,
    Bytes = 5,
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct PropertyView(ByteView key, ByteView payload, ulong scalar, PropertyTag tag)
{
    internal readonly ByteView Key = key;
    internal readonly ByteView Payload = payload;
    internal readonly ulong Scalar = scalar;
    internal readonly PropertyTag Tag = tag;

    internal Property Decode() => Tag switch
    {
        PropertyTag.Text => new Property.Text(NativeUtf8.Decode(Payload)),
        PropertyTag.Integer => new Property.Integer(unchecked((long)Scalar)),
        PropertyTag.Float => new Property.Float(BitConverter.UInt64BitsToDouble(Scalar)),
        PropertyTag.Boolean when Scalar <= 1 => new Property.Boolean(Scalar == 1),
        PropertyTag.Bytes => new Property.Bytes(Payload.Copy()),
        _ => throw new ErmyaException($"Invalid native property tag or scalar ({Tag})."),
    };
}

internal sealed class PinnedInputs : IDisposable
{
    private readonly List<GCHandle> pins = [];

    internal PropertyView[] Encode(IReadOnlyDictionary<string, Property> properties)
    {
        var views = new List<PropertyView>(properties.Count);
        foreach (var (name, value) in properties)
        {
            ByteView key = Pin(NativeUtf8.Encode(name));
            views.Add(EncodeValue(key, value));
        }
        return views.ToArray();
    }

    internal PropertyView EncodeValue(ByteView key, Property value) => value switch
    {
        Property.Text text => new(key, Pin(NativeUtf8.Encode(text.Value)), 0, PropertyTag.Text),
        Property.Integer number => new(key, default, unchecked((ulong)number.Value), PropertyTag.Integer),
        Property.Float number => new(key, default, BitConverter.DoubleToUInt64Bits(number.Value), PropertyTag.Float),
        Property.Boolean flag => new(key, default, flag.Value ? 1UL : 0UL, PropertyTag.Boolean),
        Property.Bytes bytes => new(key, Pin(bytes.Value.ToArray()), 0, PropertyTag.Bytes),
        _ => throw new ArgumentException("Expected a supported property value.", nameof(value)),
    };

    internal ByteView Pin(byte[] bytes) => new(PinArray(bytes), (nuint)bytes.Length);

    internal nint PinArray<T>(T[] values) where T : unmanaged
    {
        if (values.Length == 0)
            return 0;

        GCHandle handle = GCHandle.Alloc(values, GCHandleType.Pinned);
        pins.Add(handle);
        return handle.AddrOfPinnedObject();
    }

    public void Dispose()
    {
        foreach (GCHandle pin in pins)
            pin.Free();
        pins.Clear();
    }
}

internal static class NativeProperties
{
    internal static IReadOnlyList<KeyValuePair<string, Property>> CopyEntries(nint address, nuint count)
    {
        var properties = new KeyValuePair<string, Property>[checked((int)count)];
        int stride = Marshal.SizeOf<PropertyView>();
        for (int index = 0; index < properties.Length; index++)
        {
            var property = Marshal.PtrToStructure<PropertyView>(address + checked(index * stride));
            properties[index] = new(NativeUtf8.Decode(property.Key), property.Decode());
        }
        return Array.AsReadOnly(properties);
    }

    internal static IReadOnlyDictionary<string, Property> Copy(nint address, nuint count)
    {
        int length = checked((int)count);
        var properties = new Dictionary<string, Property>(length, StringComparer.Ordinal);
        int stride = Marshal.SizeOf<PropertyView>();
        for (int index = 0; index < length; index++)
        {
            var property = Marshal.PtrToStructure<PropertyView>(address + checked(index * stride));
            properties.Add(NativeUtf8.Decode(property.Key), property.Decode());
        }
        return new ReadOnlyDictionary<string, Property>(properties);
    }
}
