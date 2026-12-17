# Secondary index extension example

`NameIndex` is implemented in this crate, outside `ermya-graph`. It indexes the
UTF-8 bytes of a string `name` property on nodes and edges. The key is the raw
string (`b"Alice"`), with no type or locale conversion.

```rust
use ermya_graph::{Graph, GraphConfig, IndexEntityId};
use ermya_graph_index_example::NameIndex;

let mut graph = Graph::open_with_secondary_indexes(
    "database",
    &GraphConfig::default(),
    vec![Box::new(NameIndex::new())],
)?;
let matches: Vec<IndexEntityId> = graph.lookup_secondary_index("example.name", b"Alice")?;
# Ok::<(), ermya_graph::Error>(())
```

The host registers indexes **for each graph instance**. Existing `Graph::open`
and `Graph::new` keep their behavior; an index may also be registered afterward
with `register_secondary_index`. A name cannot be registered twice on one graph.

The engine stores graph data and WAL as before. On open, it rebuilds each supplied
index from recovered graph data before returning the graph. Index materialization
is **not** persisted by this contract, and an external index file is not part of
the engine's backup. Backup and restore copy the graph files; opening the restored
graph with the indexes rebuilds them before lookup. This requires a full entity
scan at open and does not change the database format. A graph opened without an
index rejects lookup by that index name.

Auto-commit writes update registered indexes. Explicit transactions update them
on commit; rollback leaves them unchanged. A lookup inside an explicit transaction
scans its visible snapshot, including its own writes and older versions, and costs
O(visible entities). `SecondaryIndex::keys` must use the same key semantics as
`apply` and `lookup`. If an index's `apply` fails, the graph mutation remains
committed and lookups on that index fail until a fresh graph is opened and the
index is rebuilt. A rebuild error prevents `open_with_secondary_indexes` from
returning a graph.
