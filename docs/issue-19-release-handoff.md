# Issue #19 / release 0.14.0 — handoff (2026-12-17)

## Objetivo y estado

El usuario pidió implementar la issue #19 con SOLID y TDD, QR tras cada fase,
validación totalmente verde, commit, push y una nueva release. La API y las
pruebas están implementadas. La preparación de la 0.14.0 está **bloqueada** por
`cargo audit`; no se ha subido la rama de entrega, abierto PR, creado tag ni
publicado la release. El plan de iTerm está en la revisión 28: `p6` bloqueado;
`q6`, `p7` y `q7` pendientes.

## Código y repositorio

- Checkout: `community`, rama `develop_santi`, commit `fbc47b9`.
- `8f71b20`: API pública de índices secundarios, ciclo transaccional,
  reconstrucción tras WAL, crate de ejemplo y pruebas externas; versión 0.14.0.
- `fbc47b9`: merge de `github/develop` (`ed94f73`, versión 0.13.4) y adaptación de
  la prueba de escrituras concurrentes a `Error::WriteConflict`.
- Seis conflictos del merge se resolvieron preservando las validaciones de
  escritura y recuperación de 0.13.4 y la extensión de índices.
- El trabajo local previo en `.dockerignore`, `README.md` y `Dockerfile` quedó
  preservado en el commit `9dc45e8` de la rama remota
  `wip/local-container-docs-2026-12-17`, autorizada por el usuario. En este
  checkout permanecen sin tocar `.gitignore` (modificado) y `AGENTS.md`,
  `SESSION_HANDOFF.md`, `compose.yaml` (no versionados). El handoff
  `SESSION_HANDOFF.md` es previo y describe la sesión de 0.13.4; no se reescribió.

## Validación sobre el merge

- `cargo +1.88 fmt --all -- --check`: pasa.
- `cargo +1.88 clippy --workspace --all-targets --locked -- -D warnings`: pasa.
- `cargo +1.88 test --workspace --exclude ermya-graph-python --features plain-tcp --locked --quiet -- --test-threads=1`: pasa, incluidos 19 tests externos del índice. Cuatro tests de core y uno de integración permanecen ignorados según la suite.
- `cargo audit`: **falla**, cuatro vulnerabilidades: `serde_json` 1.0.149
  (`RUSTSEC-2026-0659`, `RUSTSEC-2026-0650`, `RUSTSEC-2026-0649`; mínimo
  corregido 1.0.157) y `url` 2.5.8 (`RUSTSEC-2026-0592`; mínimo corregido
  2.5.9). También informa cuatro avisos no bloqueantes de unsound/yanked.
- Aún pendientes: `cargo package -p ermya-graph --locked`, suite Python y QR
  del merge; no se iniciaron tras el fallo de audit y la orden de cerrar sesión.
- El QR de las fases 1–5 se completó antes del merge. Debe repetirse sobre las
  fuentes integradas cuando la fase 6 esté verde.

## Reanudación y cierre

Actualizar las dos dependencias del lockfile a versiones corregidas compatibles
con Rust 1.88, repetir `cargo audit`, formato, Clippy y la suite afectada, luego
empaquetado y Python. Tras QR de fase 6, subir la rama de entrega, integrar por
PR en `develop` y `main`, crear el tag `v0.14.0` en `main` y comprobar el
workflow de release y sus artefactos. No repetir el commit ni el merge.

## Limpieza de cierre

`cargo-sweep-sweep 0.8.0`: `cargo sweep --dry-run --time 5` y
`cargo sweep --time 5` sobre este workspace informaron que no había nada que
limpiar en `target` (0 bytes). No se creó zona auxiliar de trabajo ni se
inspeccionaron o borraron otros directorios temporales.
