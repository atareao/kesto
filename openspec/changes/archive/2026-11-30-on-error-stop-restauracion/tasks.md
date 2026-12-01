# Tasks — 2026-11-30-on-error-stop-restauracion

> Artifact: `tasks` (spec-driven). Dependencias: `proposal` (done), `specs/restauracion/spec.md` (delta), `design.md` (done).

## Implementation Checklist

- [x] **RED** — Escribir pruebas unitarias para `ejecutar_una` con `-v ON_ERROR_STOP=1` y verificar que el código de salida ≠ 0 ante un error de SQL dentro de una sección.
- [x] **RED** — Escribir un escenario e2e (vitest + `@testing-library/react`) donde un volcado global de PostgreSQL contiene un error de SQL en una sección; la restauración debe terminar en `failed` con motivo del contenedor.
- [x] **RED** — Escribir un escenario e2e donde `pg_dumpall --clean --if-exists` sobre un destino limpio restaura correctamente todas las secciones con `ON_ERROR_STOP=1` en las bases.
- [x] **GREEN** — Implementar los cambios mínimos en `src/engine/restauracion.rs`:
  - Detectar si el reparto es `Reparto::PorSeccionesDePostgres` y no es la sección de globals (base inicial = "postgres" o `db_name`); añadir `-v ON_ERROR_STOP=1` al orden `psql` de esa sección.
  - Para la primera sección (globals, sin `\connect`), NO añadir `-v ON_ERROR_STOP=1`.
  - Marcar la sección de globals como tolerante (sin `ON_ERROR_STOP`).
- [x] **GREEN** — Añadir validación de que el cliente honre `\restrict` antes de cada sección (`comprobar_que_el_cliente_soporta_restrict`).
- [x] **GREEN** — Actualizar `pg_dumpall` uso: `pg_dumpall --clean --if-exists` para volcados de una sola base (`Reparto::ALaUltimaOrden`).
- [x] **TEST** — Agregar nuevos casos de prueba:
  - `ejecutar_una` con `Reparto::PorSeccionesDePostgres` y un error de SQL → código ≠ 0, restauración `failed`.
  - Volcado global con error de SQL en sección → restauración `failed`.
  - Volcado limpio sobre destino limpio con `ON_ERROR_STOP=1` → restauración `success`.
  - `pg_dump --clean --if-exists` sobre base existente → restauración exit=0.
- [x] **DOCS** — Actualizar `openspec/specs/restauracion/spec.md`: eliminar el párrafo del límite «por ahora` y declarar la nueva garantía.
- [x] **CI** — Ejecutar `just check` (workspace), `cargo test --locked --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm run lint`, `npx tsc --noEmit` en `ui/`.
- [x] **DEPLOY** — Merge PR a `development`, rebase, push; luego cerrar issue #175 como hecho (ya implementado).

## Non-Goals

- No cambiar el comportamiento del troceador de metacomandos.
- No modificar el esquema de migraciones (0011 ya existe).
- No añadir campos a SSE ni al struct de evento.
