# FEATURE-064 — Fix: `-v ON_ERROR_STOP=1` como argv separados en la restauración PostgreSQL

Plan: `plans/PLAN-064-COMPLETED.md` · Issue: #244 · Hueco heredado (seguimiento): #246 · Change OpenSpec: `2026-12-01-fix-argv-on-error-stop` (archivado, `skip_specs: true`)

## Qué es

Corrección de la restauración por secciones de PostgreSQL: el flag `ON_ERROR_STOP=1` se inyectaba como UN elemento del argv del contenedor (`"-v ON_ERROR_STOP=1"`), y `psql` interpreta el resto del argumento como asignación, con lo que el nombre de variable llega como ` ON_ERROR_STOP` (espacio delante) y aborta con `invalid variable name: " ON_ERROR_STOP"`. La restauración de un volcado global (`pg_dumpall`) fallaba siempre en la primera sección de base: el e2e de CI llevaba 2/2 rojo desde el PR #237 y bloqueaba la release v0.22.0. Es un fix de cumplimiento del spec vivo (`openspec/specs/restauracion/spec.md:218`, change archivado `2026-11-30-on-error-stop-restauracion`): el comportamiento exigido no cambia; el código pasa a honrarlo.

## Ficheros implicados

- `src/engine/restauracion.rs` — `ejecutar_por_secciones`: dos `push` separados (`"-v"`, `"ON_ERROR_STOP=1"`) tras la base de la sección.
- `src/engine/restauracion.rs` (tests) — `GUION_DEL_DOBLE_CON_ARGS` registra los argv uno por línea (`printf '%s\n' "$@"`); `on_error_stop_se_inyecta_en_secciones_de_base` aserta fronteras de argv exactas y que ninguna opción lleve espacio incrustado.
- `tests/e2e/escenarios.rs` — `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya`: limpia también la base `pruebas` (D5).
- `docs/ARQUITECTURA.md`, `AGENTS.md` — párrafos de #175 actualizados al estado real (argv separados; secciones primeras toleradas; hueco de una sola base remitido a #246).

## Cómo funciona

- Las secciones de base que siguen a un `\connect` reciben `-v ON_ERROR_STOP=1` como DOS argv; cualquier error de SQL dentro de ellas hace fallar la restauración entera (#175).
- Las secciones **primeras** van sin el flag: la de globals del volcado global (sus `CREATE ROLE`/`CREATE DATABASE` chocan con el destino aunque esté limpio) y la única de un volcado de una sola base (`pg_dump` sin `--create` no trae `\connect`; hueco heredado de #175, seguimiento en #246).
- D5 (hallazgo del e2e): en `pg_dumpall` de PostgreSQL 18, el `CREATE DATABASE` de cada base viaja en la cola de la sección ANTERIOR (formato upstream: `--create` emite el bloque antes del `\connect` de la propia base; verificado contra el fuente de `pg_dumpall.c`). Con destino no limpio, `ON_ERROR_STOP=1` tira la restauración — comportamiento deseado; el e2e limpia el destino completo antes de restaurar.

## Verificación

- RED/GREEN por CLI contra podman: el unit reforzado falla con el código viejo (argv único) y pasa con el fix (frontera de argv).
- E2E local y de CI: `copia_y_restauracion_global_de_postgresql…` en verde.
- `just check` verde; CI del PR #245 5/5 (incluido «E2E (docker)»).

## Variables/config

Ninguna: sin cambios de API, esquema SQLite, configuración ni panel.

## Despliegue

Entra en la v0.22.0: tag `v0.22.0`, `release.yml` success, imagen en ghcr con tags `0.22.0`/`0.22`/`latest` apuntando al mismo índice (`sha256:f36bc6c2…`). Desplegada en co1 (`dockge/stacks/kesto`, contenedores `kesto` y `kesto-motor` healthy) y `/api/v1/health` responde 200.

## Decisiones

- D1. Sin delta de spec: fix de cumplimiento; `skip_specs: true` (precedente PLAN-062).
- D2. argv separados, no `-vON_ERROR_STOP=1` pegado (ambos válidos para psql; el separado es canónico y el que el test exige).
- D3. Doble de prueba por líneas: `echo "$@"` une con espacios y es ciego a la frontera de argv — causa de que el unit diera verde con el código malo.
- D4. Los tests con motor (`#[ignore]`) corren en local contra podman; el CI no los ejecuta: el e2e de CI es la red de seguridad.
- D5. Limpieza ampliada del e2e (la base `pruebas` del contenedor), según la premisa «destino limpio» del change de #175.

## Follow-ups

- **#246** — decidir si el volcado de una sola base debe llevar `ON_ERROR_STOP` en su sección única (hoy sale con psql 0 ante error de SQL: se da por buena). Requiere delta de spec: decisión de política de restauración. No bloquea v0.22.0.
