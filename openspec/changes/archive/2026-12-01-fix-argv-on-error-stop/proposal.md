# Proposal — Fix: separar el argv de `-v ON_ERROR_STOP=1` en `ejecutar_por_secciones`

## Why

Issue #244. El e2e de CI `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` falla de forma reproducible (PRs #237 y #243): `psql: error: invalid variable name: " ON_ERROR_STOP"`. La causa está en `src/engine/restauracion.rs:1186`: `-v ON_ERROR_STOP=1` se empuja como UN elemento del argv de bollard, y `psql` interpreta el resto del argumento como asignación con un nombre de variable que trae un espacio delante. La sección no se ejecuta y la restauración falla.

El spec vivo ya manda este comportamiento (`openspec/specs/restauracion/spec.md:218`, change archivado `2026-11-30-on-error-stop-restauracion`): el código es quien no lo honra. Es un fix de cumplimiento, no un cambio de comportamiento.

## What Changes

- **`src/engine/restauracion.rs`** (`ejecutar_por_secciones`): el flag se empuja en DOS elementos del argv (`"-v"`, `"ON_ERROR_STOP=1"`).
- **`src/engine/restauracion.rs`** (tests): el doble `GUION_DEL_DOBLE_CON_ARGS` registra los argumentos uno por línea y `on_error_stop_se_inyecta_en_secciones_de_base` aserta las fronteras de argv exactas, para que esta clase de regresión se cace sin depender del e2e.
- **Docs**: los párrafos heredados de `docs/ARQUITECTURA.md` y `AGENTS.md` que dicen que los errores SQL «aún no se detectan (#175)» se actualizan al estado real.

## Impact

- Sin cambios de API, esquema SQLite, panel ni comportamiento observable: la restauración vuelve a hacer lo que el spec aprobado ya declara.
- El e2e afectado vuelve a verde y se desbloquea la release v0.22.0 (PR #243).
