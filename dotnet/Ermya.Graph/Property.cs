namespace Ermya.Graph;

/// <summary>A value accepted by the embedded engine as a node or edge property.</summary>
public abstract record Property
{
    private Property() { }

    public sealed record Text(string Value) : Property;
    public sealed record Integer(long Value) : Property;
    public sealed record Float(double Value) : Property;
    public sealed record Boolean(bool Value) : Property;
    public sealed record Bytes(ReadOnlyMemory<byte> Value) : Property;

    public string? AsStr() => (this as Text)?.Value;
    public long? AsI64() => (this as Integer)?.Value;
    public double? AsF64() => (this as Float)?.Value;
    public bool? AsBool() => (this as Boolean)?.Value;
    public ReadOnlyMemory<byte>? AsBytes() => (this as Bytes)?.Value;

    /// <summary>The payload size used by the native transaction memory estimate.</summary>
    public nuint ApproxHeapSize() => this switch
    {
        Text(var text) => (nuint)NativeUtf8.ByteCount(text),
        Bytes(var bytes) => (nuint)bytes.Length,
        _ => 0,
    };
}

public static class Properties
{
    /// <summary>Builds a property map, with the last value winning for duplicate keys.</summary>
    public static Dictionary<string, Property> Create(params (string Key, Property Value)[] entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        var properties = new Dictionary<string, Property>(entries.Length, StringComparer.Ordinal);
        foreach (var (key, value) in entries)
            properties[key] = value;
        return properties;
    }
}
