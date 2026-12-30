using System.Runtime.InteropServices;

namespace Ermya.Graph;

[StructLayout(LayoutKind.Sequential)]
internal readonly struct BindingView
{
    private readonly ByteView name;
    private readonly ByteView label;
    private readonly nint properties;
    private readonly nuint count;
    private readonly ulong id;
    private readonly ulong source;
    private readonly ulong target;
    private readonly byte edge;

    internal BindingView(PinnedInputs inputs, string name, Node value)
        : this(inputs, name, value.Label, value.Properties, value.Id.Value, 0, 0, 0) { }

    internal BindingView(PinnedInputs inputs, string name, Edge value)
        : this(inputs, name, value.Label, value.Properties, value.Id.Value, value.Source.Value, value.Target.Value, 1) { }

    private BindingView(PinnedInputs inputs, string name, string label,
        IReadOnlyDictionary<string, Property> properties, ulong id, ulong source, ulong target, byte edge)
    {
        this.name = inputs.Pin(NativeUtf8.Encode(name));
        this.label = inputs.Pin(NativeUtf8.Encode(label));
        PropertyView[] encoded = inputs.Encode(properties);
        this.properties = inputs.PinArray(encoded);
        count = (nuint)encoded.Length;
        this.id = id;
        this.source = source;
        this.target = target;
        this.edge = edge;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct BindingsView
{
    private readonly nint values;
    private readonly nuint count;

    internal BindingsView(PinnedInputs inputs, PatternMatch? match)
    {
        if (match is null)
        {
            values = 0;
            count = 0;
            return;
        }
        BindingView[] views = match.Nodes.Select(item => new BindingView(inputs, item.Key, item.Value))
            .Concat(match.Edges.Select(item => new BindingView(inputs, item.Key, item.Value))).ToArray();
        values = inputs.PinArray(views);
        count = (nuint)views.Length;
    }
}
