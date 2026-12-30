# Ermya Graph embedded .NET binding

The .NET binding and native bridge use the
[MIT license](https://github.com/mojobytes/ermya-graph/blob/main/crates/ermya-graph/LICENSE).

The .NET 10 library loads `libermya_graph_ffi.so` in process and checks for
ABI version 3. Run the integration suite from the repository root on Linux x64.

```sh
cargo build --offline -p ermya-graph-ffi
LD_LIBRARY_PATH="$PWD/target/debug${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" dotnet run \
  --project dotnet/Ermya.Graph.InteropTests --artifacts-path target/dotnet
```

The suite exercises the native runtime through the public .NET APIs for
storage, MVCC, GQL, schema, extensions and recovery.

The example consumes the binding through `ProjectReference` and loads the
local release build of the native library.

```sh
cargo build --offline --release -p ermya-graph-ffi
LD_LIBRARY_PATH="$PWD/target/release${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" dotnet run \
  --project dotnet/Ermya.Graph.Example --configuration Release --artifacts-path target/dotnet
```

```csharp
using Ermya.Graph;

using var graph = Graph.New();
var properties = new Dictionary<string, Property>
{
    ["name"] = new Property.Text("Planta A"),
    ["capacity"] = new Property.Integer(42),
};
NodeId id = graph.AddNode("Plant", properties);
Console.WriteLine(graph.NodeLabel(id));
```

`Graph.Share()` transfers ownership to a `SharedGraph`. Its synchronous
`Read` callback holds a native read guard and receives a read-only view.
`Write` holds an exclusive guard and receives a graph view. Use each view
on the callback thread before the callback returns. Entity snapshots and
copied buffers can outlive the view. `WithTxnReadView` and `WithTxnView` scope
access to an active transaction. Commit or roll back through the owner after
the callback. The transaction view follows Rust metadata semantics:
`EdgeCount` reports the committed count and `EdgesByLabel` filters the
committed label index.

`GqlStatement` owns the native compiled statement. `Bind` returns a new
statement with an owned snapshot of bound map values. AST accessors return
editable managed data. Pass an edited tree to `GqlStatement.FromAst` or to a
helper that accepts AST types. The MATCH helpers accept `MatchClause` and
`CompileMatchRowsForMutation` also accepts an optional `WhereClause`.
Administrative and DDL ASTs are available as data for host integrations.

Managed providers implement `IGraphReadAccess` for queries and present a stable
snapshot throughout the call. `IGraphAccess` adds mutations and adjacency
administration. Registered indexes, quota policies and WAL observers run
synchronously and cannot reenter the same graph. Observer exceptions reach the error
receiver after the WAL notification. `SchemaCatalogMut` changes the catalog
under a native guard. An exception leaves any completed edits in the live
catalog. Call `PersistSchema` or `Flush` to persist edits with
the graph's existing extended constraints. The standalone `SchemaCodec`
uses the native legacy DDL format.

Open a standalone `WalWriter` only with exclusive access to its path. Call
`Sync` when writes must be durable. Dispose writers and readers to release
their native handles. A reader's record iterator is valid until the reader
is disposed.

## NuGet releases

`Ermya.Graph` targets .NET 10 on Linux x64 with glibc. The release build uses
Ubuntu 22.04. A `PackageReference` restores the managed assembly and native
library together.

Run `bash scripts/build-dotnet-package.sh` with the .NET 10 SDK, Rust 1.88,
and a nightly Rust toolchain for the rustdoc inventory. It derives the package
version from Cargo and writes the verified package to
`target/dotnet/package/release/`. It restores the integration suite from that
local feed, publishes it and runs it against the package.

CI uploads the tested package. The release workflow builds it from the
release tag, publishes it to NuGet.org, and waits for the package to become
downloadable before publishing the Rust crate. The GitHub release attaches
the tested package. A failure in verification, publishing, or availability
blocks Rust publication.

Configure [NuGet.org Trusted Publishing](https://learn.microsoft.com/en-us/nuget/nuget-org/trusted-publishing)
for `mojobytes/ermya-graph`, workflow `release.yml`, environment `release`,
and package ID `Ermya.Graph`. Set the `NUGET_USER` secret in that GitHub
environment to the NuGet.org profile name associated with the policy. Include
permission to create the package for its first release. If a later release
job fails after NuGet succeeds, re-run the failed jobs for that workflow run.

The [API inventory](https://github.com/mojobytes/ermya-graph/blob/main/docs/dotnet-api-inventory.md)
records implemented and verified behavior and tracks the rest of the Rust surface.
