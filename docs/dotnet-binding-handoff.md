# Embedded C# binding handoff (2026-12-30)

The .NET 10 binding uses P/Invoke to run Ermya Graph 0.15.0 in process. The
validated consumer is Linux x64 and uses a project reference and the local
native library. The engine baseline is
`a4f5288b3cffa540e79eda6cd9a03f4796ab81ac` on
`fix/issue-27-private-store-gc`. Bolt is a separate interface consumed through
the Neo4j driver.

## Verified behavior

| Surface | Evidence |
| --- | --- |
| Graph lifetime, CRUD, properties, persistence, batches, shared guards and private storage | [Integration entry point](../dotnet/Ermya.Graph.InteropTests/Program.cs) |
| Neighbor and path queries, weighted callback failures, BFS/DFS and materialized patterns | [Queries](../dotnet/Ermya.Graph.InteropTests/QueryTests.cs) |
| Compiled statements, named and positional parameters, editable ASTs, native query and mutation phases | [GQL execution](../dotnet/Ermya.Graph.InteropTests/GqlTests.cs) and [AST case round-trips](../dotnet/Ermya.Graph.InteropTests/GqlAstTests.cs) |
| Transaction snapshot isolation, read/write guards, expiry and reentry | [Scoped transaction views](../dotnet/Ermya.Graph.InteropTests/TxnViewTests.cs) |
| Scoped schema edits, legacy format, and persistence with extended constraints | [Schema regression](../dotnet/Ermya.Graph.InteropTests/SchemaTests.cs) |
| Managed providers, registered indexes, quota and WAL observers | [Graph access](../dotnet/Ermya.Graph.InteropTests/GraphAccessTests.cs), [secondary indexes](../dotnet/Ermya.Graph.InteropTests/SecondaryIndexTests.cs) and [hooks](../dotnet/Ermya.Graph.InteropTests/HookTests.cs) |
| Typed WAL records, file durability and iteration, backup and restore, failed recovery and reconciliation | [WAL](../dotnet/Ermya.Graph.InteropTests/WalTests.cs) and [recovery](../dotnet/Ermya.Graph.InteropTests/RecoveryTests.cs) |
| Property indexes, native error payloads and conditional pool instrumentation | [Property indexes](../dotnet/Ermya.Graph.InteropTests/PropertyIndexTests.cs) and [diagnostics](../dotnet/Ermya.Graph.InteropTests/GraphDiagnosticsTests.cs) |

The rustdoc inventories cover 974 default and 989 all-feature paths. The
[public matrix](dotnet-api-inventory.tsv) has evidence for every in-scope
path and classifies 12 hidden or benchmark paths. The reflection check resolves
977 managed mappings. Paths include Rust aliases and fields. Multiple paths
can point to one C# member and one test.

Five rare diagnostic variants use constructed native errors to validate the
same exported ABI receiver that handles actual failures. The inventory check
verifies the associated C# discriminants. A native recovery test drives the
failed rollback helper, the FFI test checks status 27, and the managed
assembly checks that it exposes that status. The C# recovery suite exercises
successful restore, copy failure, validation failure with rollback and
reconciliation. It does not force the filesystem to fail during rollback.

## Verification and review

The QR follow-up closed the original findings through these contract checks.

| Changes | Regression evidence |
| --- | --- |
| Bound maps, editable MATCH clauses, shared native AST validation and protocol codes | [GQL execution](../dotnet/Ermya.Graph.InteropTests/GqlTests.cs) and [parser and AST tests](../dotnet/Ermya.Graph.InteropTests/GqlAstTests.cs) |
| Independent read capability, float predicate parity and validated adjacency cache | [Read-only provider](../dotnet/Ermya.Graph.InteropTests/GraphAccessTests.cs) and [native graph integration](../dotnet/Ermya.Graph.InteropTests/Program.cs) |
| Catalog edits preceding exceptions, removal of the final declaration and durable retry | [Managed schema tests](../dotnet/Ermya.Graph.InteropTests/SchemaTests.cs) and [storage retry test](../crates/ermya-graph/src/storage/file.rs) |
| Strict inventory classification and CI integration | [Inventory checker](../scripts/check_dotnet_api_inventory.py) and [CI workflow](../.github/workflows/ci.yml) |

ABI version 3 covers the compiled handle and read callback changes. The
indexed graph query and the managed scan apply the same float predicate.
Uniqueness checks continue to use exact property keys. The new GitHub Actions
job runs both instrumentation modes and the Rust and managed inventory checks.
The [first GitHub Actions run](https://github.com/mojobytes/ermya-graph/actions/runs/52739878125)
passed all jobs for commit `cb115a4` on [draft PR #33](https://github.com/mojobytes/ermya-graph/pull/33).

- Rust engine unit suite passed 1,140 tests with four ignored. Issue #14 and
  issue #30 integration suites passed 32 tests. The native FFI suite passed
  eight tests.
- The .NET integration suite passed against the Rust library with and without
  `pool-instrumentation`. The independent release consumer built with
  SDK 10.0.405 and printed `Planta A has capacity 42.`
- `cargo fmt`, FFI Clippy with all targets and features, and `git diff --check`
  passed. The rustdoc inventory passed with upstream documentation warnings.
- Independent quality reviews checked borrow scopes, callback failures, native
  ownership and provider substitution. Regression tests cover shared-owner
  reentry from tasks, index ownership and rebuild, and finalization when
  persistent callbacks capture their graph. Native diagnostic tests cover
  thread-local ownership and consumption.
- Kripteia scored the eight Rust FFI tests 94/100 and flagged the unsafe FFI
  boundary. It misclassified the receiver-failure and invalid-argument tests
  that call native exports directly. The C# analyzer reported zero tests and
  15 partial syntax trees. The executed .NET integration harness provides
  the managed behavior evidence above.

The schema catalog editor preserves extended constraints when persisting
through Graph. The standalone codec has the public Rust legacy DDL contract.
The regression suite verifies that it rejects a graph's extended catalog and
that the graph editor preserves composite node keys and unique edge types
through reopen.

Itálica was consulted using `mojobytes/ermya-graph`. Local `origin` points to a
Cargo checkout and the repository identity is corroborated by the `github`
remote. Automatic review rejected evidence registration, treating the path,
fingerprint and technical summary as external disclosure. No pattern was
registered.

## Previous session closure

Build outputs in this checkout's `target/dotnet` and `target/tmp` were
inventoried with a cutoff of 2026-12-24 22:37:10 UTC. No files met the five-day
cutoff. The 48 newer files, totaling 729,863 bytes, were preserved.
`cargo-sweep-sweep 0.8.0` reported nothing eligible in both
`cargo sweep --dry-run --time 5` and `cargo sweep --time 5` against this exact
Cargo workspace. No bytes were reclaimed. No active Cargo or .NET test process
was visible at closure.

No staging, commits, branch changes or remote Git actions were made.
Pre-existing edits to `.gitignore`, release material, and the untracked
`AGENTS.md`, `SESSION_HANDOFF.md`, `compose.yaml`, and
`docs/issue-30-handoff.md` were preserved. The older session handoff and
unrelated project history were outside this reconciliation.

## Coordinated release 0.15.1

The owner authorized publishing version 0.15.1 to NuGet.org, crates.io and
GitHub after integrating the release changes through develop and main.
Version 0.15.0 was already published without the embedded bridge.

| Requirement | Status and evidence | Remaining action |
| --- | --- | --- |
| MIT bridge licensing and lockstep package version | Implemented in LICENSE, the bridge project and scripts/build-dotnet-package.sh | Verify packaged consumer for 0.15.1 |
| Publish NuGet before the matching Rust release | Implemented in .github/workflows/release.yml | Run tagged release and verify public package availability |
| Trusted Publishing identity | Owner configured NuGet policy and release environment contains NUGET_USER | Verify live OIDC exchange during publication |
| Release from main | Authorized for 0.15.1 | Integrate PRs, create tag on main and monitor release |
