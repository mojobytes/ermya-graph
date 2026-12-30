using Ermya.Graph;

internal static class SchemaTests
{
    internal static void Run()
    {
        VerifyLastRemoval(persistImmediately: true);
        VerifyLastRemoval(persistImmediately: false);
        SchemaCatalog empty = new([], [], []);
        if (SchemaCodec.Serialize(empty).Length != 0)
            throw new InvalidOperationException("The graph codec changed the empty catalog representation.");
        TestAssertions.ExpectDiagnostic(ErmyaErrorKind.CorruptIndex, () => SchemaCodec.Deserialize([]));
        var oversized = new SchemaCatalog([new IndexDecl(new string('x', 65_536), "value")], [], []);
        var sizeError = TestAssertions.ExpectDiagnostic(ErmyaErrorKind.RecordTooLarge, () => SchemaCodec.Serialize(oversized));
        if (sizeError.Fields["size"] is not ErmyaDiagnosticValue.Unsigned(65_536))
            throw new InvalidOperationException("The graph lost the oversized record length.");
        var catalog = new SchemaCatalog([new IndexDecl("設備", "name")],
            [new ConstraintDecl("Person", "email")], [new AppendOnlyDecl("Event", ulong.MaxValue)]);
        byte[] bytes = SchemaCodec.Serialize(catalog);
        SchemaCatalog copy = SchemaCodec.Deserialize(bytes);
        if (!bytes.AsSpan().StartsWith(SchemaCodec.SchemaMagic.Span) || SchemaCodec.SchemaVersion < 1
            || !copy.Indexes.SequenceEqual(catalog.Indexes) || !copy.Constraints.SequenceEqual(catalog.Constraints)
            || !copy.AppendOnlyLabels.SequenceEqual(catalog.AppendOnlyLabels)
            || copy.AppendOnlySince("Event") != ulong.MaxValue || !copy.IsLabelAppendOnly("Event")
            || copy.AppendOnlySince("Missing") is not null || copy.IsLabelAppendOnly("Missing"))
            throw new InvalidOperationException("The schema codec changed typed catalog declarations.");
        TestAssertions.Expect<ErmyaException>(() => SchemaCodec.Deserialize(bytes.AsSpan(0, 3)));

        string path = Path.Combine(AppContext.BaseDirectory, $"schema-{Guid.NewGuid():N}");
        try
        {
            SchemaCatalogEditor? expired = null;
            using (var graph = Graph.Open(path))
            {
                graph.DeclareUniqueEdgeType("LINK");
                graph.DeclareCompositeNodeKey("Keyed", ["tenant", "id"]);
                TestAssertions.Expect<FormatException>(() => graph.SchemaCatalogMut(editor =>
                {
                    editor.AddIndex("BeforeFailure", "id");
                    throw new FormatException("fixture");
                }));
                if (!graph.HasIndex("BeforeFailure", "id"))
                    throw new InvalidOperationException("The catalog lost the edit preceding a callback exception.");
                graph.SchemaCatalogMut(editor =>
                {
                    expired = editor;
                    editor.AddIndex("Plant", "capacity");
                    editor.AddIndex("Device", "id");
                    editor.AddUniqueConstraint("Plant", "name");
                    editor.MarkLabelAppendOnly("Event", 10);
                    editor.MarkLabelAppendOnly("Event", 99);
                    editor.AddIndex("Discarded", "value");
                    editor.AddUniqueConstraint("Discarded", "value");
                    editor.MarkLabelAppendOnly("Discarded", 0);
                    editor.RemoveIndex("Discarded", "value");
                    editor.RemoveUniqueConstraint("Discarded", "value");
                    editor.UnmarkLabelAppendOnly("Discarded");
                    if (editor.Snapshot().AppendOnlyLabels.Single().SinceNodeId != 10)
                        throw new InvalidOperationException("The mutable catalog moved a duplicate declaration's boundary.");
                    TestAssertions.Expect<InvalidOperationException>(() =>
                        Task.Run(editor.Snapshot).GetAwaiter().GetResult());
                    TestAssertions.Expect<InvalidOperationException>(() => _ = graph.NodeCount);
                });
                TestAssertions.Expect<ObjectDisposedException>(() => expired!.Snapshot());
                graph.PersistSchema();
            }
            string schemaFile = Path.Combine(path, "schema.bin");
            TestAssertions.ExpectDiagnostic(ErmyaErrorKind.IncompatibleVersion,
                () => SchemaCodec.Deserialize(File.ReadAllBytes(schemaFile)));
            using var reopened = Graph.Open(path);
            if (!reopened.HasIndex("Plant", "capacity") || !reopened.HasUniqueConstraint("Plant", "name")
                || reopened.SchemaCatalog().AppendOnlyLabels.Single().SinceNodeId != 10
                || reopened.HasIndex("Discarded", "value") || reopened.HasUniqueConstraint("Discarded", "value")
                || reopened.SchemaCatalog().IsLabelAppendOnly("Discarded") || !reopened.HasIndex("Device", "id")
                || !reopened.HasIndex("BeforeFailure", "id"))
                throw new InvalidOperationException("Catalog edits did not persist through the native graph's schema path.");
            NodeId first = reopened.AddNode("Keyed", Properties.Create(("tenant", new Property.Text("A")), ("id", new Property.Integer(1))));
            NodeId last = reopened.AddNode("Other");
            TestAssertions.ExpectDiagnostic(ErmyaErrorKind.ConstraintViolation, () => reopened.AddNode("Keyed", reopened.Node(first).Properties));
            if (reopened.AddEdge("LINK", first, last) != reopened.AddEdge("LINK", first, last))
                throw new InvalidOperationException("The schema codec lost the unique edge type.");
        }
        finally
        {
            if (Directory.Exists(path))
                Directory.Delete(path, recursive: true);
        }
    }

    private static void VerifyLastRemoval(bool persistImmediately)
    {
        string path = Path.Combine(AppContext.BaseDirectory, $"schema-removal-{Guid.NewGuid():N}");
        try
        {
            using (var graph = Graph.Open(path))
            {
                graph.AddUniqueConstraint("Person", "email");
                graph.PersistSchema();
            }
            using (var graph = Graph.Open(path))
            {
                graph.SchemaCatalogMut(editor => editor.RemoveUniqueConstraint("Person", "email"));
                if (persistImmediately)
                    graph.PersistSchema();
                else
                    graph.Flush();
            }
            using var reopened = Graph.Open(path);
            if (reopened.HasUniqueConstraint("Person", "email"))
                throw new InvalidOperationException("The final removed declaration reappeared after reopening.");
        }
        finally
        {
            if (Directory.Exists(path))
                Directory.Delete(path, recursive: true);
        }
    }
}
