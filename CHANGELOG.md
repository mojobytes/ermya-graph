# Changelog

All notable changes to ErmyaGraph Community are recorded here. The format is
based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

## [0.15.0] - 2026-12-25

### Added

- Add opt-in uniqueness for directed relationship tuples. Retries reuse the
  relationship ID and original properties. Concurrent explicit transactions
  report a conflict to the losing writer, which can retry in a fresh transaction.
- Add composite node keys per label, with checks on writes and at commit.
  Both rules are configured through the embedded Rust API.

### Compatibility

- Activating either rule in a file-backed graph upgrades `graph.meta` to v5 and
  requires `schema.bin` v2. Earlier binaries cannot open upgraded graphs.
  Physical snapshots of upgraded graphs require the catalog and a checkpointed
  WAL. ([#30](https://github.com/mojobytes/ermya-graph/issues/30))

## [0.14.2]

### Fixed

- Avoid scanning private extension records on commits with no versions eligible
  for reclamation, including empty commits and public graph mutations. Reclaim
  eligible private versions by candidate key while preserving snapshot
  visibility, write conflicts, and WAL recovery. ([#27](https://github.com/mojobytes/ermya-graph/issues/27))

## [0.14.1] - 2026-12-19

### Added

- Added a public secondary index extension API with registration, transactional
  lookup and WAL recovery support.
- Added an external example crate and regression tests for index lifecycle,
  transactions, persistence and recovery.
- Added per-database private extension records with transaction, WAL, backup
  and restore support. Bolt queries cannot access these records.
- Added an extension listener hook that receives the server authentication and
  database registry contracts, reports readiness and drains on shutdown.

### Fixed

- Corrected the GQL statement size assertion after the MATCH mutation WHERE
  extension.

## [0.13.4] - 2026-11-16

- Preserve committed MVCC versions through checkpoints, failed flushes and shutdown.
- Preserve old-reader property blobs and reject inconsistent free-list references.
- Rebuild label indexes after WAL recovery and retain sparse record IDs on reopen.
- Report missing property blobs and propagate shutdown persistence errors.
- Add bounded offline recovery with provenance and explicit historical-data decisions.
- Test acknowledged writes across graceful shutdown, process death and repeated reopen.

## [0.13.3] - 2026-11-16

- Bind and authorize databases on Bolt BEGIN, including the Community default.
- Support parameters in node and relationship MATCH property maps for reads and mutations.
- Reject database switches during transactions and preserve rollback state.
- Test official sync/async drivers and Python 3.15.2 in CI.

## [0.13.2] - 2026-11-16

- Enforce UNIQUE and write/write conflicts atomically at transaction commit.
- Fix MVCC deletion before materialization and historical-index vacuum cleanup.
- Return explicit Bolt constraint/conflict errors and release rejected transactions.
- Update TLS dependencies and add official-driver concurrency regressions.
- Provide a versioned Community container build with source revision metadata.

## [0.13.1] - 2026-08-23

### Changed

- Completed the rebrand from Tessera to ErmyaGraph across code, packages,
  documentation, automation and published metadata.

## [0.13.0] - 2026-08-09

### Changed

- Split licensing by deliverable: the embeddable core and Python bindings use
  MIT; the server-side Community components use BSL 1.1 and convert to
  Apache-2.0 after four years.
- Updated the minimum supported Rust version to 1.88.
- Migrated the Python bindings to PyO3 0.29.
- Replaced absolute-duration performance assertions with relative baselines.

### Security

- Updated vulnerable transitive dependencies reported by `cargo audit`.
- Replaced the deprecated `rustls-pemfile` parser with rustls PKI types.

### Operations

- Added Rust, Python, security-audit and container CI gates.
- Added reproducible Python wheel builds and tagged GitHub release automation.

[Unreleased]: https://github.com/mojobytes/ermya-graph/compare/v0.15.0...HEAD
[0.15.0]: https://github.com/mojobytes/ermya-graph/compare/v0.14.2...v0.15.0
[0.14.2]: https://github.com/mojobytes/ermya-graph/compare/v0.14.1...v0.14.2
[0.14.1]: https://github.com/mojobytes/ermya-graph/compare/v0.13.1...v0.14.1
[0.13.4]: https://github.com/mojobytes/ermya-graph/compare/v0.13.3...v0.13.4
[0.13.3]: https://github.com/mojobytes/ermya-graph/compare/v0.13.2...v0.13.3
[0.13.2]: https://github.com/mojobytes/ermya-graph/compare/v0.13.1...v0.13.2
[0.13.1]: https://github.com/mojobytes/ermya-graph/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/mojobytes/ermya-graph/releases/tag/v0.13.0
