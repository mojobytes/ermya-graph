# ErmyaGraph Community

An embeddable graph database with a Bolt server.

This repository contains the **Community** edition: the graph engine, the full
query interpreter (reads, writes, and transactions), local username and
password authentication, a TLS-enabled Bolt server, cold backups, and basic
auditing.

## Status

Functional. The server and administration tool build and run, and the test
suite passes.

| Package | Description |
| --- | --- |
| `ermya-graph` | Graph engine: storage, indexes, and transactions |
| `ermya-graph-cypher` | Query language interpreter |
| `ermya-graph-protocol` | Bolt protocol encoding |
| `ermya-graph-server` | Bolt server (`ermya-graph-server` binary) |
| `ermya-graph-cli` | Administration tool (`ermya-graph-cli` binary) |
| `ermya-graph-config` | Configuration loader |
| `ermya-graph-python` | Python bindings |

Requirements: Rust 1.88 or later, edition 2024.

## Quick start

The server **requires TLS** and will not start without a certificate. This is
intentional: a database server that accepts plaintext connections by default
is a security flaw, not a convenience.

Generate a self-signed certificate for local testing:

```bash
openssl req -x509 -newkey rsa:4096 -nodes -days 365 \
  -keyout server.key -out server.crt \
  -subj "/CN=localhost"
```

Start the server:

```bash
export ERMYA_TLS_CERT=$PWD/server.crt
export ERMYA_TLS_KEY=$PWD/server.key
export ERMYA_DATA_DIR=$PWD/data
export ERMYA_BIND=127.0.0.1:7687
export ERMYA_PASSWORD='a-long-password'

cargo run --release --bin ermya-graph-server
```

Connect with any Bolt 4.4 client, such as the official Neo4j Python driver:

```python
from neo4j import GraphDatabase

driver = GraphDatabase.driver(
    "bolt+ssc://127.0.0.1:7687",  # +ssc accepts a self-signed certificate
    auth=("ermya", "a-long-password"),
)

with driver.session(database="neo4j") as session:
    session.run("CREATE (:Person {name: 'Ada'})")
    for record in session.run("MATCH (p:Person) RETURN p.name AS name"):
        print(record["name"])
```

## Differences from Neo4j

The server speaks Bolt 4.4 and works with the official Neo4j driver without
adapters, but the query interpreter is not a clone. It follows the GQL standard
more closely and requires some constructs that Neo4j infers to be explicit.
The behavior below has been verified against a running server rather than
derived from documentation.

### The database must be named when opening a session

Neo4j selects a default database; ErmyaGraph rejects the first query if no
database is specified. The Community edition serves one database named
`neo4j`.

```python
driver.session(database="neo4j")  # required
```

### One write clause per query

Chaining multiple write clauses in one statement is a syntax error. Send them
as separate queries, or create relationships after matching the nodes.

```cypher
-- Not supported
CREATE (:Person {name: 'Ada'}) CREATE (:Person {name: 'Alan'})

-- Supported equivalent: two queries, with MATCH before relationship creation
CREATE (:Person {name: 'Ada'})
CREATE (:Person {name: 'Alan'})
MATCH (p:Person), (f:Field) CREATE (p)-[:WORKED_IN]->(f)
```

### Grouping requires an explicit `GROUP BY`

When a grouping value is mixed with an aggregate function, Neo4j infers the
grouping. ErmyaGraph requires it to be written explicitly.

```cypher
-- Not supported
MATCH (p:Person)-[:WORKED_IN]->(f:Field) RETURN f.name, count(p)

-- Supported
MATCH (p:Person)-[:WORKED_IN]->(f:Field)
RETURN f.name AS field, count(p) AS total GROUP BY f.name
```

A standalone aggregate needs no additional syntax:
`MATCH (n) RETURN count(*)` works as written.

### Other interpreter restrictions

| Case | Behavior |
| --- | --- |
| `CREATE (:A:B)` | Multiple labels per node are not supported; use one label per node |
| `CREATE (a)<-[:R]-(b)` | `CREATE` only supports outgoing relationships (`-[:R]->`); reverse the pattern |
| `MATCH … CREATE … RETURN` | Not supported: nodes created this way are unavailable for projection. A standalone `CREATE (n) RETURN n` does work |
| `UNWIND` without a preceding scope | Requires a preceding construct: `UNWIND range(1,3) AS i CREATE (…)` works; a standalone `UNWIND [1,2,3] AS x RETURN x` does not |
| `SKIP` | Not recognized; `ORDER BY` and `LIMIT` are supported |
| `SHOW INDEXES`, `EXPLAIN` | Not recognized by the query interpreter |
| `CALL proc()` without `YIELD` | Procedure calls require `YIELD <column>` |

For parameter names, avoid reserved words. `$min` fails to parse because `min`
is an aggregate function; `$threshold` with the same value works. Both named
parameters (`$threshold`) and positional parameters (`$1`, numbered from one)
are supported in equality and inequality expressions.

### Behavior compatible with Neo4j

Variable-length traversals (`-[:R*1..2]->`), `OPTIONAL MATCH`, `WITH` pipelines,
`MERGE`, `SET`, `DETACH DELETE`, `ORDER BY … LIMIT`, `STARTS WITH`, list
predicates (`ALL`, `ANY`, `NONE`, and `SINGLE`), functions such as `toLower`
and `coalesce`, index creation, and explicit commit and rollback transactions
behave as they do in Neo4j.

Schema definition, procedure calls, and administration statements are not
allowed inside an explicit transaction. Commit or roll back the transaction
first.

### Concurrent writes

Explicit transactions read an MVCC snapshot and their own pending writes.
Before committing, the engine validates the final writes against current
committed versions. Two transactions that update or delete the same entity
from an old snapshot cannot both commit: the first commit wins; the other
receives `Neo.TransientError.Transaction.Outdated`. Retry the whole transaction
with a new snapshot. This is write-conflict detection, not a guarantee of
serializable predicate reads.

Declared `UNIQUE` constraints also apply at commit, including duplicates within
one transaction. A violation returns
`Neo.ClientError.Schema.ConstraintValidationFailed`; none of the rejected
transaction's writes become visible or durable. Bolt releases a rejected
transaction; send `RESET` before reusing the session. Embedded callers must
roll back a transaction whose commit was rejected.

Embedded Rust callers can opt in per graph with
`Graph::declare_unique_edge_type` and `Graph::declare_composite_node_key`.
For a declared edge type, inserting the same directed pair returns the existing
ID and preserves its properties. If concurrent transactions create the same
pair, the losing caller can retry in a fresh transaction. Composite keys apply
to nodes with all declared properties and are checked on writes and at commit.
Both declarations reject existing duplicates. File-backed graphs persist the
rules in `schema.bin` v2 after synchronizing the data. Activation requires a
closed write batch and committed MVCC versions must be materialized before
activation. Activation upgrades `graph.meta` to v5, which
prevents older binaries from opening the graph. Snapshots of activated graphs
must include `schema.bin` and require a checkpointed WAL.

Autocommit node updates and deletes participate in MVCC conflict detection.
Deleting a committed node does not require waiting for the background vacuum.

The isolated driver regression can be run with:

```bash
cargo build --locked -p ermya-graph-server --bin ermya-graph-server
uv run --no-project --with neo4j==4.4.11 python scripts/test_issue14_bolt.py target/debug/ermya-graph-server
```

## Configuration

Settings are read from `/etc/ermya/ermya.toml` by default. Environment
variables take precedence. The most commonly used variables are:

| Variable | Purpose |
| --- | --- |
| `ERMYA_BIND` | Listen address and port |
| `ERMYA_DATA_DIR` | Data directory |
| `ERMYA_TLS_CERT` / `ERMYA_TLS_KEY` | TLS certificate and key (required) |
| `ERMYA_PASSWORD` | Initial administrator password |
| `ERMYA_METRICS_ADDR` | Metrics listen address |
| `ERMYA_QUERY_TIMEOUT_MS` | Per-query timeout |
| `ERMYA_MAX_CONNECTIONS` | Maximum concurrent connections |
| `ERMYA_AUDIT_ENABLED` | Enables audit logging |

Around forty additional settings control resource limits, rate limiting, audit
log rotation, and background maintenance.

## Development

```bash
cargo check --workspace --all-targets
cargo test --workspace --exclude ermya-graph-python --features plain-tcp
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The `plain-tcp` feature enables an unencrypted channel **reserved for
integration tests**. Without it, test binaries that require a direct connection
compile without those tests, allowing the suite to pass without exercising
them. Published binaries never enable this feature.

The Python bindings are tested on Python 3.9 and 3.12. To build and test them in
a virtual environment:

```bash
python3 -m venv .venv
.venv/bin/pip install 'maturin>=1.7,<2.0' pytest
VIRTUAL_ENV=$PWD/.venv .venv/bin/maturin develop --locked \
  --manifest-path crates/ermya-graph-python/Cargo.toml
.venv/bin/python -m pytest crates/ermya-graph-python/tests -q
```

A reproducible, isolated build is also available through Docker:

```bash
docker build --target test \
  -f crates/ermya-graph-python/Dockerfile .
```

Before a release, the pipeline runs `scripts/check-release.sh`. A `vX.Y.Z` tag
matching the workspace version triggers Community binary builds, Python wheel
builds, and packaging of the MIT-licensed crate. The pipeline publishes the
crate to crates.io through OIDC trusted publishing and attaches all artifacts
to a GitHub release. Changes are documented in
[CHANGELOG.md](CHANGELOG.md).

## Licenses

The licensing split between components is part of the product design:

- **Engine** (`ermya-graph`) and Python bindings: MIT, published as an
  independent embeddable graph package.
- **Community server and network components**: BSL 1.1. Internal production use
  is permitted, but DBaaS, redistribution/OEM, and competing products require a
  commercial agreement. Each version converts to Apache-2.0 four years after
  its release.

Enterprise edition features (fine-grained authorization, multiple databases
and tenants, compliance auditing, enterprise identity providers, and hot
backups) live in a separate repository and are not part of this one.

---

[ermya.com](https://ermya.com)

Build the versioned Community image locally with `docker build --build-arg
SOURCE_REVISION=<git-commit> -t ermya-graph-community:0.13.4 .`. Validate it in an
isolated container using `uv run --no-project --with neo4j==4.4.11 python
scripts/test_issue14_bolt.py --image ermya-graph-community:0.13.4`. This does not
replace an existing container or publish to a remote registry.
