# Embedded .NET API inventory

Baseline: `a4f5288b3cffa540e79eda6cd9a03f4796ab81ac`, embedded engine version
0.15.0. The [inventory](dotnet-api-inventory.tsv) maps publicly reachable Rust
API paths to intended C# equivalents and acceptance criteria. Re-exports can
share one C# equivalent and one test. C# names are provisional until the
corresponding contract tests pass. Tuple variant payloads are covered by their
variant row. Standard Rust trait implementations use the applicable C#
language, runtime or collection contract. The two engine-defined extension
traits have explicit member rows.

The default inventory comes from rustdoc JSON. The all-feature pass also
categorizes hidden entries and the feature-gated instrumentation methods.
Hidden modules are classified at their public entry point. The hidden,
deprecated helpers are `ermya_graph::eval_set_value` and
`ermya_graph::gql::eval_set_value`. Public, documented deprecated methods
retain their acceptance criteria. Bolt clients connect separately through
the Neo4j driver.

Run the inventory checks from the workspace root:

```sh
cargo +nightly rustdoc --offline -p ermya-graph --lib -- -Z unstable-options --output-format json
python3 scripts/check_dotnet_api_inventory.py --require-verified target/doc/ermya_graph.json docs/dotnet-api-inventory.tsv
cargo +nightly rustdoc --offline -p ermya-graph --lib --all-features -- -Z unstable-options --output-format json --document-hidden-items
python3 scripts/check_dotnet_api_inventory.py --all-features --require-verified target/doc/ermya_graph.json docs/dotnet-api-inventory.tsv
dotnet run --project dotnet/Ermya.Graph.InteropTests --artifacts-path target/dotnet -- --verify-inventory docs/dotnet-api-inventory.tsv
```
