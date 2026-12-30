using Ermya.Graph;

internal static class PropertyIndexTests
{
    internal static void Run()
    {
        using var index = new PropertyIndex();
        Property low = new Property.Integer(long.MinValue);
        Property high = new Property.Integer(long.MaxValue);
        index.Insert("Plant", "capacity", low, ulong.MaxValue);
        index.Insert("Plant", "capacity", low, ulong.MaxValue);
        index.InsertNode("Plant", new Dictionary<string, Property>
        {
            ["capacity"] = high, ["payload"] = new Property.Bytes(new byte[] { 0, 255 }),
        }, 42);
        if (!index.Lookup("Plant", "capacity", low).SequenceEqual([ulong.MaxValue])
            || index.LookupSet("Plant", "capacity", new Property.Integer(0)) is not null
            || index.LookupSet("Plant", "payload", new Property.Bytes(new byte[] { 0, 255 }))?.SetEquals([42]) != true
            || !index.RangeI64("Plant", "capacity", null, 0).SequenceEqual([ulong.MaxValue])
            || !index.IdsWithProperty("Plant", "capacity").SetEquals([42, ulong.MaxValue]))
            throw new InvalidOperationException("The standalone index did not preserve typed keys, ID widths or ranges.");
        var ordered = index.IterI64Desc("Plant", "capacity");
        if (ordered.Count != 2 || ordered[0].Value != long.MaxValue || ordered[1].Value != long.MinValue
            || !ordered[0].Ids.SetEquals([42]))
            throw new InvalidOperationException("The native index did not return integer groups in descending order.");
        TestAssertions.Expect<ErmyaException>(() => index.RangeI64("Plant", "capacity", 50, 0));
        index.Remove("Plant", "capacity", low, ulong.MaxValue);
        index.RemoveNode("Plant", new Dictionary<string, Property> { ["payload"] = new Property.Bytes(new byte[] { 0, 255 }) }, 42);
        if (index.LookupSet("Plant", "capacity", low) is not null || index.IdsWithProperty("Plant", "payload").Count != 0)
            throw new InvalidOperationException("Removing property entries left stale keys.");
        index.Clear();
        if (index.IterI64Desc("Plant", "capacity").Count != 0)
            throw new InvalidOperationException("Clear left ordered property entries.");
        index.Dispose();
        TestAssertions.Expect<ObjectDisposedException>(() => index.Lookup("Plant", "capacity", low));
    }
}
