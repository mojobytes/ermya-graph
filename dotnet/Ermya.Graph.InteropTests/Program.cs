using Ermya.Graph;
using static TestAssertions;
using System.Text;

if (args is ["--verify-inventory", var inventory])
{
    ApiInventoryTests.Verify(inventory);
    return;
}

using var graph = Graph.New();
if (graph.NodeCount != 0 || graph.EdgeCount != 0)
    throw new InvalidOperationException("A new in-memory graph must be empty.");

foreach (string label in new[] { "", "Planta\0雪 🌱" })
{
    NodeId id = graph.AddNode(label);
    if (graph.NodeLabel(id) != label)
        throw new InvalidOperationException("The graph did not preserve the UTF-8 label.");
}
if (graph.NodeCount != 2 || graph.EdgeCount != 0)
    throw new InvalidOperationException("The graph did not retain both nodes.");

Expect<EncoderFallbackException>(() => graph.AddNode("\uD800"));
Expect<ErmyaException>(() => graph.NodeLabel(new NodeId(ulong.MaxValue)));

double nan = BitConverter.Int64BitsToDouble(unchecked((long)0x7ff8_0000_0000_0007UL));
byte[] bytes = [0, 0xff, 0xc3, 0, 0x80];
var properties = new Dictionary<string, Property>
{
    ["質\0"] = new Property.Text("🌱\0雪"),
    ["min"] = new Property.Integer(long.MinValue),
    ["max"] = new Property.Integer(long.MaxValue),
    ["negativeZero"] = new Property.Float(-0.0),
    ["nan"] = new Property.Float(nan),
    ["yes"] = new Property.Boolean(true),
    ["no"] = new Property.Boolean(false),
    ["binary"] = new Property.Bytes(bytes),
    ["empty"] = new Property.Bytes(ReadOnlyMemory<byte>.Empty),
};
NodeId typedId = graph.AddNode("Typed", properties);
Node snapshot = graph.Node(typedId);
if (snapshot.Properties["質\0"].AsStr() != "🌱\0雪" || snapshot.Properties["質\0"].ApproxHeapSize() != 8
    || snapshot.Properties["min"].AsI64() != long.MinValue || snapshot.Properties["min"].ApproxHeapSize() != 0
    || !double.IsNaN(snapshot.Properties["nan"].AsF64()!.Value) || snapshot.Properties["yes"].AsBool() != true
    || snapshot.Properties["binary"].AsBytes()?.Length != bytes.Length || snapshot.Properties["binary"].ApproxHeapSize() != (nuint)bytes.Length
    || snapshot.Properties["yes"].AsBytes() is not null || snapshot.Properties["yes"].AsI64() is not null
    || snapshot.Properties["yes"].AsStr() is not null || snapshot.Properties["yes"].AsF64() is not null
    || snapshot.Properties["min"].AsBool() is not null)
    throw new InvalidOperationException("The property accessors changed the variant or native payload size.");
bytes[0] = 123;
if (graph.Node(typedId).Properties["binary"] is not Property.Bytes stored
    || stored.Value.Span[0] != 0)
    throw new InvalidOperationException("The graph retained the caller's property buffer.");
if (snapshot.Id != typedId || snapshot.Label != "Typed" || snapshot.Properties.Count != properties.Count
    || snapshot.Properties["質\0"] is not Property.Text { Value: "🌱\0雪" }
    || snapshot.Properties["min"] is not Property.Integer { Value: long.MinValue }
    || snapshot.Properties["max"] is not Property.Integer { Value: long.MaxValue }
    || snapshot.Properties["yes"] is not Property.Boolean { Value: true }
    || snapshot.Properties["no"] is not Property.Boolean { Value: false }
    || snapshot.Properties["binary"] is not Property.Bytes binary
    || !binary.Value.Span.SequenceEqual(new byte[] { 0, 0xff, 0xc3, 0, 0x80 })
    || snapshot.Properties["empty"] is not Property.Bytes { Value.IsEmpty: true }
    || snapshot.Properties["negativeZero"] is not Property.Float negativeZero
    || BitConverter.DoubleToInt64Bits(negativeZero.Value) != long.MinValue
    || snapshot.Properties["nan"] is not Property.Float returnedNaN
    || BitConverter.DoubleToInt64Bits(returnedNaN.Value) != BitConverter.DoubleToInt64Bits(nan))
    throw new InvalidOperationException("The graph lost the type, bits or ownership of a property.");

graph.Dispose();
graph.Dispose();
Expect<ObjectDisposedException>(() => _ = graph.NodeCount);
Expect<ObjectDisposedException>(() => graph.AddNode("closed"));
if (snapshot.Properties["binary"] is not Property.Bytes retained || retained.Value.Span[0] != 0)
    throw new InvalidOperationException("A managed snapshot cannot depend on the released graph.");

using var shared = Graph.New();
Parallel.For(0, 64, index =>
{
    string label = $"node-{index}";
    NodeId id = shared.AddNode(label);
    if (shared.NodeLabel(id) != label)
        throw new InvalidOperationException("Concurrent calls mixed labels between nodes.");
});
if (shared.NodeCount != 64)
    throw new InvalidOperationException("Concurrent insertion lost nodes.");

using var single = Graph.New();
using SharedGraph guarded = single.Share();
Expect<ObjectDisposedException>(() => _ = single.NodeCount);
GraphReadView? expiredRead = null;
Graph? expiredWrite = null;
NodeId guardedId = guarded.Write(view =>
{
    expiredWrite = view;
    return view.AddNode("Guarded");
});
if (guarded.Read(view =>
    {
        expiredRead = view;
        return view.Node(guardedId).Label;
    }) != "Guarded")
    throw new InvalidOperationException("The read guard did not see the write guard's changes.");
Expect<ObjectDisposedException>(() => _ = expiredRead!.NodeCount);
Expect<ObjectDisposedException>(() => expiredWrite!.AddNode("expired"));
Expect<InvalidOperationException>(() => guarded.Read(_ => guarded.Read(view => view.NodeCount)));
Expect<FormatException>(() => guarded.Write<int>(_ => throw new FormatException("callback")));
guarded.Read(view =>
{
    Task.Run(() => Expect<InvalidOperationException>(() => _ = view.NodeCount)).GetAwaiter().GetResult();
    using var read = GqlStatement.Compile("MATCH (n) RETURN n");
    if (Graph.ExecuteWithAccess(view, read).Rows.Count != 1)
        throw new InvalidOperationException("The read guard did not satisfy the query provider contract.");
    return 0;
});

using (var barrier = new Barrier(2))
{
    nuint ConcurrentRead(GraphReadView view)
    {
        if (!barrier.SignalAndWait(TimeSpan.FromSeconds(5)))
            throw new InvalidOperationException("Two read callbacks could not hold shared guards concurrently.");
        return view.NodeCount;
    }

    Task<nuint> firstRead = Task.Factory.StartNew(
        () => guarded.Read(ConcurrentRead), CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
    Task<nuint> secondRead = Task.Factory.StartNew(
        () => guarded.Read(ConcurrentRead), CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
    if (Task.WhenAll(firstRead, secondRead).GetAwaiter().GetResult().Any(count => count != 1))
        throw new InvalidOperationException("Parallel readers did not see the same graph.");
}
if (guarded.Read(view => view.NodeCount) != 1)
    throw new InvalidOperationException("A failing callback left the shared graph unavailable.");

Parallel.For(0, 32, _ => guarded.Write(view =>
{
    nuint count = view.NodeCount;
    view.AddNode("Exclusive");
    if (view.NodeCount != count + 1)
        throw new InvalidOperationException("A write callback did not hold an exclusive guard.");
    return 0;
}));
if (guarded.Read(view => view.NodeCount) != 33)
    throw new InvalidOperationException("Exclusive write guards lost updates.");

string store = Path.Combine(AppContext.BaseDirectory, $"graph-雪-{Guid.NewGuid():N}");
var config = GraphConfig.WithoutWal() with
{
    MemoryLimitBytes = 16 * 1024 * 1024,
    AdjCacheCapacity = 32,
    WalCheckpointThresholdBytes = null,
};
try
{
    ExpectDiagnostic(ErmyaErrorKind.NotPersisted, () => Graph.Open(store, config with { CreateIfMissing = false }));
    NodeId diskId;
    NodeId target;
    EdgeId edgeId;
    using (Graph disk = Graph.Open(store, config))
    {
        disk.DeclareUniqueEdgeType("UNIQUE");
        disk.DeclareCompositeNodeKey("Keyed", ["tenant", "external"]);
        disk.AddIndex("Persisted", "value");
        disk.AddUniqueConstraint("Standalone", "key");
        ExpectDiagnostic(ErmyaErrorKind.InvalidCompositeKey, () => disk.DeclareCompositeNodeKey("Bad", ["only"]));
        disk.PersistSchema();
        disk.BeginBatch();
        ExpectDiagnostic(ErmyaErrorKind.ConstraintActivationPending, () => disk.DeclareUniqueEdgeType("DuringBatch"));
        diskId = disk.AddNode("Persisted", Properties.Create(
            ("value", new Property.Integer(1)), ("value", new Property.Integer(42))));
        target = disk.AddNode("Target");
        edgeId = disk.AddEdge("REL", diskId, target, new Dictionary<string, Property> { ["cost"] = new Property.Float(1.25) });
        disk.UpdateNode(disk.Node(target) with { Label = "Updated" });
        disk.UpdateEdge(disk.Edge(edgeId) with
        {
            Label = "UPDATED_REL",
            Properties = new Dictionary<string, Property> { ["cost"] = new Property.Float(2.5) },
        });
        disk.EndBatch();
        disk.Flush();
    }

    using Graph reopened = Graph.Open(store, config with { CreateIfMissing = false });
    if (reopened.AdjPointer(diskId) is not { OutgoingPage: not null, IncomingPage: null } sourcePointer
        || reopened.AdjPointer(target) is not { OutgoingPage: null, IncomingPage: not null } targetPointer)
        throw new InvalidOperationException("The graph did not preserve the directional adjacency pointers.");
    reopened.SetAdjPointer(diskId, sourcePointer);
    reopened.SetAdjPointer(target, targetPointer);
    Expect<ErmyaException>(() => reopened.SetAdjPointer(diskId, targetPointer));
    if (reopened.AdjPointer(diskId) != sourcePointer)
        throw new InvalidOperationException("Rejecting a mismatched pointer changed the current adjacency.");
    Edge edge = reopened.Edge(edgeId);
    SchemaCatalog catalog = reopened.SchemaCatalog();
    if (reopened.NodeCount != 2 || reopened.EdgeCount != 1
        || !catalog.Indexes.Contains(new IndexDecl("Persisted", "value"))
        || !catalog.Constraints.Contains(new ConstraintDecl("Standalone", "key"))
        || !reopened.HasIndex("Persisted", "value")
        || !reopened.HasUniqueConstraint("Standalone", "key")
        || reopened.Node(diskId).Properties["value"] is not Property.Integer { Value: 42 }
        || reopened.NodeLabel(target) != "Updated"
        || edge.Id != edgeId || edge.Source != diskId || edge.Target != target || edge.Label != "UPDATED_REL"
        || edge.Properties["cost"] is not Property.Float { Value: 2.5 }
        || !reopened.NodeIds().ToHashSet().SetEquals([diskId, target])
        || !reopened.NodesByLabel("Updated").SequenceEqual([target])
        || !reopened.EdgesByLabel("UPDATED_REL").SequenceEqual([edgeId])
        || !reopened.OutgoingEdges(diskId).Select(value => value.Id).SequenceEqual([edgeId])
        || !reopened.IncomingEdges(target).Select(value => value.Id).SequenceEqual([edgeId])
        || !reopened.OutgoingEdgesByLabel(diskId, "UPDATED_REL").Select(value => value.Id).SequenceEqual([edgeId])
        || reopened.IncomingEdgesByLabel(target, "REL").Count != 0
        || !reopened.EdgesBetween(diskId, target, "UPDATED_REL").Select(value => value.Id).SequenceEqual([edgeId])
        || !reopened.HasEdge(diskId, target, "UPDATED_REL")
        || reopened.HasEdge(target, diskId, "UPDATED_REL")
        || !reopened.NodeLabels().SequenceEqual(["Persisted", "Updated"])
        || !reopened.EdgeTypes().SequenceEqual(["UPDATED_REL"])
        || !reopened.NodesByLabelAndProperty("Persisted", "value", new Property.Integer(42)).SequenceEqual([diskId])
        || !reopened.NodesByLabelAndPropertyRange("Persisted", "value", 42, 43).SequenceEqual([diskId])
        || reopened.NodesByLabelAndPropertyRange("Persisted", "value", null, 42).Count != 0
        || reopened.MaxNodeByProperty("Persisted", "value") != diskId
        || reopened.MaxNodeByProperty("Persisted", "missing") is not null
        || !reopened.NodesByLabelWithoutProperty("Updated", "value").SequenceEqual([target])
        || reopened.IncomingEdges(diskId).Count != 0
        || File.Exists(Path.Combine(store, "wal.log")))
        throw new InvalidOperationException("Reopening did not preserve the graph or WAL configuration.");

    Node projected = reopened.NodeProjected(diskId, ["missing", "value", "value"]);
    if (projected.Properties.Count != 1
        || projected.Properties["value"] is not Property.Integer { Value: 42 }
        || reopened.NodeProjected(diskId, []).Properties.Count != 0)
        throw new InvalidOperationException("Projection did not preserve the Rust key selection semantics.");

    ExpectDiagnostic(ErmyaErrorKind.InvalidEntityUpdate, () => reopened.UpdateEdge(edge with { Target = diskId }));
    if (reopened.Edge(edgeId).Target != target)
        throw new InvalidOperationException("An invalid update changed the edge endpoints.");
    Expect<ErmyaException>(() => reopened.AddEdge("BAD", diskId, new NodeId(ulong.MaxValue)));
    if (reopened.RemoveEdge(edgeId).Source != diskId || reopened.EdgeCount != 0)
        throw new InvalidOperationException("Removing the edge did not return the removed edge.");
    if (ExpectDiagnostic(ErmyaErrorKind.EdgeNotFound, () => reopened.Edge(edgeId)).Fields["edge_id"]
        is not ErmyaDiagnosticValue.Unsigned(var missingEdge) || missingEdge != edgeId.Value)
        throw new InvalidOperationException("The graph lost the missing edge ID.");
    if (!reopened.NodeExists(target) || reopened.RemoveNode(target).Id != target
        || reopened.NodeExists(target) || reopened.NodeCount != 1)
        throw new InvalidOperationException("Removing the node did not return the removed node.");

    var key = new Dictionary<string, Property>
    {
        ["tenant"] = new Property.Text("tenant-a"),
        ["external"] = new Property.Integer(42),
    };
    NodeId keyed = reopened.AddNode("Keyed", key);
    if (ExpectDiagnostic(ErmyaErrorKind.ConstraintViolation, () => reopened.AddNode("Keyed", key)).Fields["label"]
        is not ErmyaDiagnosticValue.Text("Keyed"))
        throw new InvalidOperationException("The graph lost the conflicting label.");
    var uniqueProperties = Properties.Create(("key", new Property.Integer(42)));
    reopened.AddNode("Standalone", uniqueProperties);
    var violation = ExpectDiagnostic(ErmyaErrorKind.ConstraintViolation, () => reopened.AddNode("Standalone", uniqueProperties));
    if (violation.Fields["prop"] is not ErmyaDiagnosticValue.Text("key")
        || violation.Fields["value"] is not ErmyaDiagnosticValue.Text(var conflictingValue)
        || !conflictingValue.Contains("42", StringComparison.Ordinal))
        throw new InvalidOperationException("The graph lost the conflicting property and value.");
    EdgeId unique = reopened.AddEdge("UNIQUE", diskId, keyed);
    if (reopened.AddEdge("UNIQUE", diskId, keyed) != unique || reopened.EdgeCount != 1)
        throw new InvalidOperationException("The persisted unique edge declaration was not applied.");
    reopened.RemoveIndex("Persisted", "value");
    reopened.RemoveUniqueConstraint("Standalone", "key");
    if (reopened.HasIndex("Persisted", "value") || reopened.HasUniqueConstraint("Standalone", "key"))
        throw new InvalidOperationException("Removing a schema declaration did not update the catalog.");
}
finally
{
    if (Directory.Exists(store))
        Directory.Delete(store, recursive: true);
}

using var mvcc = Graph.New();
Expect<ErmyaException>(() => mvcc.BeginTransaction());
mvcc.EnableMvcc();
if (!mvcc.MvccEnabled)
    throw new InvalidOperationException("The graph did not enable MVCC.");

ulong oldSnapshot = mvcc.BeginTransaction();
ulong writer = mvcc.BeginTransaction();
NodeId draft = mvcc.AddNodeInTransaction(writer, "Draft", properties);
if (mvcc.NodeInTransaction(writer, draft).Label != "Draft" || mvcc.NodeVisible(draft)
    || mvcc.NodeCountInTransaction(writer) != 1
    || !mvcc.NodeIdsInTransaction(writer).SequenceEqual([draft])
    || !mvcc.NodesByLabelInTransaction(writer, "Draft").SequenceEqual([draft])
    || mvcc.NodeCountInTransaction(oldSnapshot) != 0)
    throw new InvalidOperationException("Uncommitted writes did not respect transaction visibility.");
mvcc.CommitTransaction(writer);
if (mvcc.TransactionIsActive(writer) || !mvcc.NodeVisible(draft) || mvcc.NodeVisibleInTransaction(oldSnapshot, draft))
    throw new InvalidOperationException("Commit changed an older snapshot or failed to publish the write.");
mvcc.RollbackTransaction(oldSnapshot);

ulong discarded = mvcc.BeginTransaction();
NodeId rolledBack = mvcc.AddNodeInTransaction(discarded, "Discarded");
mvcc.RollbackTransaction(discarded);
_ = mvcc.VacuumOnce();
if (mvcc.TransactionIsActive(discarded) || mvcc.NodeVisible(rolledBack) || mvcc.Node(draft).Label != "Draft")
    throw new InvalidOperationException("Rollback or vacuum changed the committed graph.");

ulong winner = mvcc.BeginTransaction();
ulong loser = mvcc.BeginTransaction();
mvcc.UpdateNodeInTransaction(winner, mvcc.NodeInTransaction(winner, draft) with { Label = "Winner" });
mvcc.UpdateNodeInTransaction(loser, mvcc.NodeInTransaction(loser, draft) with { Label = "Loser" });
mvcc.CommitTransaction(winner);
try
{
    mvcc.CommitTransaction(loser);
    throw new InvalidOperationException("A stale writer committed.");
}
catch (ErmyaException error) when (error.Code == ErmyaErrorCode.WriteConflict
    && error.Diagnostic?.Kind == ErmyaErrorKind.WriteConflict)
{
    mvcc.RollbackTransaction(loser);
}
if (mvcc.Node(draft).Label != "Winner")
    throw new InvalidOperationException("The rejected transaction changed the winner's data.");

ulong edgeWriter = mvcc.BeginTransaction();
NodeId destination = mvcc.AddNodeInTransaction(edgeWriter, "Destination");
EdgeId transientEdge = mvcc.AddEdgeInTransaction(edgeWriter, "ARC", draft, destination);
mvcc.UpdateEdgeInTransaction(edgeWriter, mvcc.EdgeInTransaction(edgeWriter, transientEdge) with { Label = "Modified" });
if (mvcc.EdgeInTransaction(edgeWriter, transientEdge).Label != "Modified"
    || !mvcc.OutgoingEdgesInTransaction(edgeWriter, draft).Select(edge => edge.Id).SequenceEqual([transientEdge])
    || !mvcc.IncomingEdgesInTransaction(edgeWriter, destination).Select(edge => edge.Id).SequenceEqual([transientEdge])
    || mvcc.OutgoingEdgesByLabelInTransaction(edgeWriter, draft, "DOES_NOT_EXIST").Count != 0)
    throw new InvalidOperationException("The edge update was not visible inside its transaction.");
mvcc.CommitTransaction(edgeWriter);
ulong delete = mvcc.BeginTransaction();
mvcc.RemoveEdgeInTransaction(delete, transientEdge);
mvcc.RemoveNodeInTransaction(delete, destination);
mvcc.RollbackTransaction(delete);
if (mvcc.Edge(transientEdge).Target != destination || !mvcc.NodeVisible(destination))
    throw new InvalidOperationException("Rollback failed to restore the removed entities.");

using PrivateNamespace space = mvcc.RegisterPrivateNamespace("extension");
using PrivateNamespace foreign = shared.RegisterPrivateNamespace("extension");
if (space.Name != "extension")
    throw new InvalidOperationException("The private namespace lost its name.");
byte[] privateKey = [0, 0xff];
ExpectDiagnostic(ErmyaErrorKind.PrivateStorage, () => mvcc.PrivateGet(foreign, privateKey));
if (mvcc.PrivateGet(space, privateKey) is not null)
    throw new InvalidOperationException("An absent private record was reported as present.");
ulong privateWriter = mvcc.BeginTransaction();
mvcc.PrivatePutInTransaction(privateWriter, space, privateKey, bytes);
if (mvcc.PrivateGet(space, privateKey) is not null
    || mvcc.PrivateGetInTransaction(privateWriter, space, privateKey) is not byte[] ownValue
    || !ownValue.SequenceEqual(bytes))
    throw new InvalidOperationException("Private writes did not respect transaction visibility.");
mvcc.CommitTransaction(privateWriter);
ulong privateDelete = mvcc.BeginTransaction();
mvcc.PrivateDeleteInTransaction(privateDelete, space, privateKey);
mvcc.RollbackTransaction(privateDelete);
if (mvcc.PrivateGet(space, privateKey) is not byte[] committed || !committed.SequenceEqual(bytes))
    throw new InvalidOperationException("Private rollback removed a committed record.");

mvcc.SetTransactionMemoryCap(1);
ulong limited = mvcc.BeginTransaction();
try
{
    mvcc.AddNodeInTransaction(limited, "Limit");
    throw new InvalidOperationException("A transaction exceeded its memory cap.");
}
catch (ErmyaException error) when (error.Code == ErmyaErrorCode.TransactionMemoryCapExceeded
    && error.Diagnostic is { Kind: ErmyaErrorKind.TxnMemoryCapExceeded } diagnostic
    && diagnostic.Fields["txn_id"] is ErmyaDiagnosticValue.Unsigned(var id) && id == limited
    && diagnostic.Fields["used_bytes"] is ErmyaDiagnosticValue.Unsigned(var used) && used > 1
    && diagnostic.Fields["cap_bytes"] is ErmyaDiagnosticValue.Unsigned(1))
{
    if (mvcc.TransactionIsActive(limited))
        throw new InvalidOperationException("The graph retained a transaction after the cap was exceeded.");
}
mvcc.SetTransactionMemoryCap(null);

mvcc.SetLabelAppendOnly("Event", true);
ulong eventTxn = mvcc.BeginTransaction();
if (ExpectDiagnostic(ErmyaErrorKind.AppendOnlyLabelInTxn,
        () => mvcc.AddNodeInTransaction(eventTxn, "Event")).Fields["label"] is not ErmyaDiagnosticValue.Text("Event"))
    throw new InvalidOperationException("The graph lost the append-only label in the diagnostic.");
mvcc.SetLabelAppendOnly("Event", false);
_ = mvcc.AddNodeInTransaction(eventTxn, "Event");
mvcc.RollbackTransaction(eventTxn);

QueryTests.Run();
GqlTests.Run();
GqlAstTests.Run();
RecoveryTests.Run();
SecondaryIndexTests.Run();
WalTests.Run();
HookTests.Run();
GraphAccessTests.Run();
GraphDiagnosticsTests.Run(args.Contains("--pool-instrumentation", StringComparer.Ordinal));
SchemaTests.Run();
PropertyIndexTests.Run();
TxnViewTests.Run();

Console.WriteLine("Passed native graph lifetime, typed property, shared guard, persistence, MVCC, private storage, pattern and GQL checks.");
