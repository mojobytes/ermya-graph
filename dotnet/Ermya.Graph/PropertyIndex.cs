using Microsoft.Win32.SafeHandles;
using System.Collections.Frozen;
using System.Runtime.InteropServices;

namespace Ermya.Graph;

public sealed record IntegerIndexGroup(long Value, IReadOnlySet<ulong> Ids);

/// <summary>A standalone native property index.</summary>
public sealed class PropertyIndex : IDisposable
{
    private readonly PropertyIndexHandle handle;

    public PropertyIndex()
    {
        Graph.EnsureCompatibleAbi();
        handle = NativeMethods.NewPropertyIndex();
        if (handle.IsInvalid)
        {
            handle.Dispose();
            throw new ErmyaException("The graph engine could not create a property index.");
        }
    }

    public void Insert(string label, string key, Property value, ulong id) => ChangeValue(0, label, key, value, id);
    public void Remove(string label, string key, Property value, ulong id) => ChangeValue(1, label, key, value, id);

    public void InsertNode(string label, IReadOnlyDictionary<string, Property> properties, ulong id) =>
        ChangeNode(2, label, properties, id);

    public void RemoveNode(string label, IReadOnlyDictionary<string, Property> properties, ulong id) =>
        ChangeNode(3, label, properties, id);

    public void Clear()
    {
        EnsureUsable();
        NativeMethods.CheckStatus(NativeMethods.ChangePropertyIndex(handle, 4, default));
    }

    public IReadOnlyList<ulong> Lookup(string label, string key, Property value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return Read(0, label, key, value, null, null).Single().Ids;
    }

    public IReadOnlySet<ulong>? LookupSet(string label, string key, Property value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return Read(1, label, key, value, null, null).SingleOrDefault().Ids?.ToFrozenSet();
    }

    public IReadOnlyList<ulong> RangeI64(string label, string key, long? low, long? high) =>
        Read(2, label, key, null, low, high).Single().Ids;

    public IReadOnlySet<ulong> IdsWithProperty(string label, string key) =>
        Read(3, label, key, null, null, null).Single().Ids.ToFrozenSet();

    public IReadOnlyList<IntegerIndexGroup> IterI64Desc(string label, string key) =>
        Read(4, label, key, null, null, null)
            .Select(group => new IntegerIndexGroup(group.Value, group.Ids.ToFrozenSet())).ToList().AsReadOnly();

    private void ChangeValue(byte operation, string label, string key, Property value, ulong id)
    {
        ArgumentNullException.ThrowIfNull(value);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        ByteView encodedKey = inputs.Pin(NativeUtf8.Encode(key));
        PropertyView[] properties = [inputs.EncodeValue(encodedKey, value)];
        var input = new PropertyIndexInput(inputs.Pin(NativeUtf8.Encode(label)), encodedKey,
            inputs.PinArray(properties), 1, id);
        NativeMethods.CheckStatus(NativeMethods.ChangePropertyIndex(handle, operation, input));
    }

    private void ChangeNode(byte operation, string label, IReadOnlyDictionary<string, Property> properties, ulong id)
    {
        ArgumentNullException.ThrowIfNull(properties);
        EnsureUsable();
        using var inputs = new PinnedInputs();
        PropertyView[] views = inputs.Encode(properties);
        var input = new PropertyIndexInput(inputs.Pin(NativeUtf8.Encode(label)), default,
            inputs.PinArray(views), (nuint)views.Length, id);
        NativeMethods.CheckStatus(NativeMethods.ChangePropertyIndex(handle, operation, input));
    }

    private List<(long Value, IReadOnlyList<ulong> Ids)> Read(byte operation, string label, string key,
        Property? property, long? low, long? high)
    {
        EnsureUsable();
        using var inputs = new PinnedInputs();
        ByteView encodedKey = inputs.Pin(NativeUtf8.Encode(key));
        var input = new PropertyIndexInput(inputs.Pin(NativeUtf8.Encode(label)), encodedKey,
            property is null ? 0 : inputs.PinArray(new[] { inputs.EncodeValue(encodedKey, property) }),
            property is null ? 0u : 1u, low: low, high: high);
        var groups = new List<(long, IReadOnlyList<ulong>)>();
        var result = new NativeResult<List<(long, IReadOnlyList<ulong>)>>();
        ErmyaErrorCode status = NativeMethods.ReadPropertyIndex(handle, operation, input, (value, ids, count) =>
            result.Capture(() =>
            {
                groups.Add((value, Array.AsReadOnly(Graph.CopyIds(ids, count, static id => id))));
                return groups;
            }));
        result.Check(status);
        return groups;
    }

    private void EnsureUsable() => ObjectDisposedException.ThrowIf(handle.IsClosed, this);
    public void Dispose() => handle.Dispose();
}

internal sealed class PropertyIndexHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private PropertyIndexHandle() : base(ownsHandle: true) { }

    protected override bool ReleaseHandle()
    {
        NativeMethods.FreePropertyIndex(handle);
        return true;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal readonly struct PropertyIndexInput(ByteView label, ByteView key, nint properties, nuint count, ulong id = 0,
    long? low = null, long? high = null)
{
    private readonly ByteView label = label;
    private readonly ByteView key = key;
    private readonly nint properties = properties;
    private readonly nuint count = count;
    private readonly ulong id = id;
    private readonly long low = low.GetValueOrDefault();
    private readonly long high = high.GetValueOrDefault();
    private readonly byte flags = (byte)((low.HasValue ? 1 : 0) | (high.HasValue ? 2 : 0));
}

internal static partial class NativeMethods
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    internal delegate uint PropertyIndexReceiver(long value, nint ids, nuint count);

    [DllImport(Library, EntryPoint = "ermya_property_index_new", CallingConvention = CallingConvention.Cdecl)]
    internal static extern PropertyIndexHandle NewPropertyIndex();

    [DllImport(Library, EntryPoint = "ermya_property_index_free", CallingConvention = CallingConvention.Cdecl)]
    internal static extern void FreePropertyIndex(nint index);

    [DllImport(Library, EntryPoint = "ermya_property_index_mutate", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ChangePropertyIndex(PropertyIndexHandle index, byte operation, PropertyIndexInput input);

    [DllImport(Library, EntryPoint = "ermya_property_index_read", CallingConvention = CallingConvention.Cdecl)]
    internal static extern ErmyaErrorCode ReadPropertyIndex(PropertyIndexHandle index, byte operation,
        PropertyIndexInput input, PropertyIndexReceiver receive);
}
