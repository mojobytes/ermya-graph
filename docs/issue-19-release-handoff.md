# Issue #19 / release 0.14.0 — handoff (2026-12-17)

## Objetivo y estado

El usuario pidió implementar la issue #19 con SOLID y TDD, QR tras cada fase,
validación totalmente verde, commit, push y una nueva release. La API y las
pruebas están implementadas. La validación local de la fase 6 pasó. La rama
`develop_santi` se subió a GitHub; no se ha abierto PR, creado tag ni publicado
la release. Los tokens de `gh` están caducados y bloquean la gestión de PR y CI.
El QR de fase 6 está cerrado en `docs/reports/2026-12-18-issue-19-release-qr.md`.
Quedan pendientes las fases de publicación y cierre.

## Código y repositorio

- Checkout: `community`, rama `develop_santi`, commit de entrega `5e9a23c`.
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
- `Cargo.lock` actualizado a `serde_json` 1.0.157, `url` 2.5.9 y
  `form_urlencoded` 1.2.3. `cargo audit` pasa sin vulnerabilidades; informa
  cuatro avisos no bloqueantes de unsound/yanked.
- Sobre el lockfile actualizado pasan el formato, Clippy y la suite Rust
  indicados arriba, `cargo +1.88 package -p ermya-graph --locked --offline`
  y 165 tests Python con `uv run --no-project --with
  ./crates/ermya-graph-python --with pytest python -m pytest
  crates/ermya-graph-python/tests -q` bajo Rust 1.88.
- La versión del paquete Python se corrigió de 0.13.4 a 0.14.0 y el enlace del
  changelog compara 0.14.0 con 0.13.4.
- El QR de las fases 1–5 se completó antes del merge. El QR de fase 6 revisó
  las fuentes integradas y añadió una prueba de snapshot antiguo de arista.

## Reanudación y cierre

Con autenticación GitHub restaurada, abrir PR de `develop_santi` a `develop`,
integrar después en `main`, crear el tag `v0.14.0` en `main` y comprobar el
workflow de release y sus artefactos. No repetir el merge local.

## Limpieza de cierre

`cargo-sweep-sweep 0.8.0`: `cargo sweep --dry-run --time 5` y
`cargo sweep --time 5` sobre este workspace informaron que no había nada que
limpiar en `target` (0 bytes). No se creó zona auxiliar de trabajo ni se
inspeccionaron o borraron otros directorios temporales.
