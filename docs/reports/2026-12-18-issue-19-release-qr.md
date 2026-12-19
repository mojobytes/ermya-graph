# QR fase 6 — issue #19 / candidata 0.14.0

## Resumen ejecutivo

Alcance: `github/develop` (`ed94f73`) frente a `develop_santi` (`78df43a`),
más los ajustes locales de lockfile, versión, documentación, un comentario y
una prueba externa. Los cambios ajenos sin commit en `.gitignore` y
`ermya-graph-server` se excluyen del diff de la entrega. Dos revisiones
independientes terminaron sin defectos funcionales confirmados. Un comentario
inexacto se corrigió y se añadió cobertura para aristas en snapshots antiguos.
No quedan hallazgos abiertos de este QR.

## Contratos y evidencia

| Contrato | Fuente y evidencia | Estado |
| --- | --- | --- |
| Registro por base y reconstrucción antes de consultar | `graph.rs:325`, `registration.rs:8`, `registration.rs:437` | Demostrado |
| Visibilidad transaccional, commit y snapshots antiguos de nodos y aristas | `graph.rs:378`, `graph.rs:1041`, `registration.rs:136`, `registration.rs:386`, nueva prueba `old_snapshot_finds_edge_deleted_by_newer_transaction` | Demostrado; nueva prueba ejecutada con Rust 1.88 |
| Invalidación tras fallo y recuperación por reapertura | `secondary_index.rs:77`, `registration.rs:253`, `registration.rs:504` | Demostrado; comentario corregido |
| Release 0.14.0 | `Cargo.lock`, `pyproject.toml:7`, `CHANGELOG.md:75` | Audit 0 vulnerabilidades; formato, Clippy, suite Rust, `cargo package` y 165 tests Python pasan |

La prueba añadida discrimina la lectura de la versión antigua de una arista
después de que otra transacción la elimina y se ejecuta vacuum. Terminó con
`1 passed`. El resto de la suite Rust pasó antes de esa adición; el cambio
posterior fue esa prueba y un comentario. `cargo audit` conserva cuatro avisos
no bloqueantes: `rustix` y `tokio` (unsound), `clipboard-win` y
`pin-project-lite` (yanked).

Referencias SHA-256: `Cargo.lock`
`5a6d2854183fddec6436c1c34a1b07ef55eb60b84425a8f6ab4e6216f10df234`;
`graph.rs` `b5a3cefcdd4a6b8bf18f61afb56b29f1a0a7af908e0f21a6d8869b5da90b968f`;
`secondary_index.rs`
`c44819f59c26ff0cf65fae5c1ceb140b50a0e6421b8d418dbe89e2986843f673`;
`registration.rs`
`8d5763b1bc56c54a1a14ef4a127905804ff6e15f3212cf270e1e5c0cd4`.

## Arquitectura: SOLID y Clean Architecture

- **SRP:** `secondary_index.rs:84` conserva registro y validez; `graph.rs:333`
  coordina reconstrucción y `graph.rs:1041` coordina commit. No se demostró
  mezcla adicional de responsabilidades.
- **OCP y DIP:** `SecondaryIndex` (`secondary_index.rs:44`) permite añadir una
  implementación externa sin cambiar el motor; `NameIndex` del crate de
  ejemplo verifica la sustitución. `Graph` depende del trait, no del ejemplo.
- **LSP e ISP:** el trait exige `clear`, `apply`, `lookup` y `keys`; el
  consumidor transaccional llama `keys` sobre el snapshot visible
  (`graph.rs:391`). El ejemplo implementa los cuatro métodos; los errores
  invalidan el índice y deniegan consultas (`secondary_index.rs:109`). No se
  halló una implementación requerida incapaz de cumplirlos.
- **Dirección:** contrato y política en `ermya-graph`; implementación en
  `ermya-graph-index-example`, que depende del primero. El commit actualiza
  primero WAL y visibilidad y después el índice externo (`graph.rs:1041`).

`graph.rs` creció de 10 275 a 10 548 líneas en la rama. La revisión de
mantenibilidad comprobó que mover las llamadas externas a `reconcile_*`
alteraría rollback y reconstrucción, que reutilizan esos métodos; no confirmó
una simplificación equivalente que preserve los contratos.

## Hallazgos

1. **Comentario de recuperación inexacto, corregido:**
   `secondary_index.rs:79` mencionaba una reconstrucción satisfactoria en la
   instancia abierta, pero `graph.rs:338` rechaza el registro duplicado. Ahora
   describe la reapertura y el registro de un índice nuevo. Detectado por
   `thermo_code_quality`.

## Calidad de Tests (Kripteia)

`kripteia analyze --language rust crates/ermya-graph`: puntuación 96,
1539 tests, 77 archivos. `graph.rs`: 228 tests, puntuación 98. El informe
marca en otros tests usos de `unwrap`, aserciones sin mensaje y dos archivos
con puntuación 65 (`query/pattern.rs`, `storage/backend.rs`); no demuestra
una falta en el contrato de índices. Sobre el crate de ejemplo tras la nueva
prueba: puntuación 100, 20 tests, 1 archivo; sus avisos de `unwrap` son
diagnósticos de estilo en los tests.

## Análisis de Seguridad (Kripteia Security)

`kripteia security` sobre ambos crates: `No security issues found.` La
revisión manual confirmó que fallos de `apply` invalidan consultas y que un
commit con WAL durable no pierde el índice silenciosamente. La herramienta
no sustituye la revisión de semántica transaccional.

## Métricas

- Archivos del diff de la rama: 13; ajustes locales revisados: 6.
- Hallazgos confirmados: 1, corregido; pendientes: 0.
- Revisores: `/root/thermo_review` (corrección y seguridad) y
  `/root/thermo_code_quality` (mantenibilidad), ambos sobre `78df43a` más
  los ajustes locales declarados.
- Antislop: reglas de UI no aplicables a una librería Rust; texto y comentarios
  revisados sin relleno ni afirmaciones de producto sin evidencia. Se corrigió
  el comentario concreto citado arriba.
- Código de producto modificado durante QR: solo el comentario de
  `secondary_index.rs`; se añadió una prueba externa.
