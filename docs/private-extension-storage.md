# Private extension storage (0.14.0)

Each `Graph` owns a private key/value store. Trusted extension code registers a
stable namespace with `Graph::register_private_namespace` and retains the
returned `PrivateNamespace` capability for that graph instance. A reopened
graph requires a new registration. A capability from another graph is rejected.
Namespace names start with an ASCII letter and contain only ASCII letters,
digits, `.`, `_` or `-` (at most 63 bytes).

`private_put_in_txn` and `private_delete_in_txn` stage changes in an active
engine transaction. `private_get_in_txn` sees that transaction's own changes
and its start snapshot; `private_get` sees the latest commit. A private key is
1–1024 bytes and a value is at most 1 MiB. Concurrent writes to the same key
use the engine's first-committer-wins conflict rule. Rollback discards staged
changes. A commit writes graph and private redo records before one WAL commit
marker and sync, so crash recovery applies both sides of the transaction.
Persistent graphs require WAL to register a private namespace; in-memory
graphs support it without WAL.

The checkpoint stores records in `private.bin` with a checksum. `graph.meta`
records whether this file is required; opening a database with a missing or
corrupt required file fails. Physical backup and restore include `private.bin`.
The records are separate from graph nodes, edges and properties, and the Bolt
query accessor exposes no private-storage operation. Trusted host code must
authorize access to its own namespace before calling these APIs.
