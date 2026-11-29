# PLAN-060 — Parar contenedores por tarea desde el panel

- Issue: #226 (abierto, asignado a atareao). Relacionado: #210 / PLAN-056 (variable global) y #173 (SEC-06).
- Change OpenSpec: `2026-11-29-stop-containers-por-tarea` (propuesta pendiente de aprobación).
- Fecha: 2026-11-29.

## Objetivos

1. G1 — Cada tarea lleva su propio `stop_containers` y se configura desde el modal del panel, con un multi-select con búsqueda.
2. G2 — El catálogo de contenedores lo entrega el motor por un nuevo mensaje IPC `ListarContenedores`; la API nunca ve el socket del daemon.
3. G3 — Solo se ofrecen contenedores `running`, excluyendo el target de la tarea y `kesto`, `kesto-motor`, `kesto-ipc-init`. En ejecución se comprueba el estado de nuevo y solo se paran y reinician los que siguen vivos.
4. G4 — Se conservan el rollback parcial, el aviso no fatal si falla el reinicio y el candado global que serializa copias con paradas.
5. G5 — Migración `0011_job_stop_containers.sql` con el valor global anterior como estado inicial de las tareas existentes; documentación `docs/FEATURE-060-stop-containers-por-tarea.md`.

## Mapa arquitectónico

Panel (`ModalDeTarea`) → `GET /api/v1/containers` → API → IPC `ListarContenedores` → `kesto-motor` → bollard → daemon. La lista elegida viaja en el DTO de alta/edición de tarea → `backup_jobs.stop_containers` → `src/engine/ejecucion.rs` → IPC `DetenerContenedor`/`IniciarContenedor` → motor → bollard → `gitea`, etc.

Ficheros a tocar: `migrations/0011_job_stop_containers.sql`, `src/db/`, `src/api/jobs.rs`, `src/api/mod.rs`, `src/ipc/mensaje.rs`, `src/engine/ejecucion.rs`, `src/motor/servidor.rs`, `src/config.rs`, `ui/src/services/api/types.ts`, `ui/src/api/tareas.ts`, `ui/src/components/ModalDeTarea/ModalDeTarea.tsx`, specs `engine`/`motor-ipc`/`api-resources`/`ui`.

## Tareas

- T1 — Issue #226 y propuesta OpenSpec con deltas y tasks (verificación: `openspec validate --change 2026-11-29-stop-containers-por-tarea`).
- T2 — RED: tests Rust del DTO, del mensaje IPC y del engine (verificación: `cargo test --locked --workspace` falla solo por los nuevos tests).
- T3 — GREEN: migración 0011, modelo y DTO, validación con catálogo y exclusiones (verificación: `cargo test` y `cargo check` en verde).
- T4 — GREEN: IPC `ListarContenedores`, endpoint `/api/v1/containers` y motor (verificación: tests de framing/UID y de endpoint).
- T5 — GREEN: engine con paradas por tarea, estado real, rollback y candado global (verificación: tests unitarios y de integración).
- T6 — RED/GREEN frontend: tipos, servicio y multi-select con búsqueda (verificación: `npx vitest run` y `npx tsc --noEmit`).
- T7 — REFACTOR: `just check`, `just ui-check`, auditorías Rust/React y E2E de un disparo en co1 con `gitea`/`gitea-db`.
- T8 — Cierre: `docs/FEATURE-060-stop-containers-por-tarea.md`, PR a `development`, renombrar este plan a `PLAN-060-COMPLETED.md` y actualizar `HANDOFF.md`.

## Verificación final

- `openspec validate 2026-11-29-stop-containers-por-tarea`.
- `just check` y `just ui-check` en verde; auditorías APPROVE.
- En co1: seleccionar `gitea` en la tarea `gitea-db`, disparar y comprobar en SQLite `success` con snapshot, `gitea` parado durante el volcado y reiniciado después.

## Rollback

Revertir la migración 0011 y los commits de la feature; la variable `KESTO_STOP_CONTAINERS` vuelve a ser la única fuente. Ningún volumen de BD se toca.
