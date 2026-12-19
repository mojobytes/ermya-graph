# Release 0.14.0 — entrega de #19, #20 y #21 (2026-12-18)

## Estado

La implementación y revisión de las tres issues está en `develop_santi`.
El PR [#22](https://github.com/mojobytes/ermya-graph/pull/22) apunta a `develop`
y sus seis checks de CI pasaron sobre `ceaabca`. No se ha integrado en `develop`
ni en `main`, creado el tag `v0.14.0` o publicado la release.

## Alcance y evidencia

| Requisito | Estado | Evidencia |
| --- | --- | --- |
| #19: índices secundarios y versión 0.14.0 | Demostrado | `docs/reports/2026-12-18-issue-19-release-qr.md`; commit `8f71b20` |
| Resolver `cargo audit` | Demostrado | Commit `5e9a23c`; cero vulnerabilidades, cuatro avisos no bloqueantes; `Cargo.lock` SHA-256 `5a6d2854183fddec6436c1c34a1b07ef55eb60b84425a8f6ab4e6216f10df234` |
| #20: almacenamiento privado transaccional | Demostrado en Community | `docs/reports/2026-12-18-issues-20-21-qr.md`; commit `f494409` |
| #21: hook de listener autenticado y ciclo de vida | Demostrado en Community | `docs/reports/2026-12-18-issues-20-21-qr.md`; commit `f494409` |
| Adaptador HTTP Enterprise con dos usuarios y dos bases sobre esta revisión Community | Pendiente de verificar | Hay test HTTP local en Enterprise, pero no se ejecutó sobre `ceaabca` |
| Integración, tag y publicación | Pendiente | PR #22 abierto; CI verde en `ceaabca` |

El commit `ceaabca` corrige el formato del test de restauración detectado por
CI. Pasaron `cargo +1.88 fmt --all -- --check`, Clippy del workspace sin
`plain-tcp`, Clippy de servidor y test de startup con `plain-tcp`, la suite Rust
completa con `plain-tcp`, el empaquetado del crate core y 165 tests Python.
CI del PR confirmó seis checks verdes. El QR de #20/#21 documenta los límites
del Clippy ampliado y de la integración Enterprise.

## Estado local ajeno a esta entrega

Se preservan sin tocar `.gitignore` (modificado) y `AGENTS.md`,
`SESSION_HANDOFF.md`, `compose.yaml` (no versionados). El trabajo previo de
contenedores permanece en `wip/local-container-docs-2026-12-17`.
