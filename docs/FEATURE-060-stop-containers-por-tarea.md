# FEATURE-060 — Parar contenedores por tarea desde el panel

- Issue: #226 (relacionados: #210 / PLAN-056 y #173 SEC-06) · Plan: `plans/PLAN-060.md` · Change: `2026-11-29-stop-containers-por-tarea`.

## Qué es

Nueva capacidad para configurar, desde el modal de alta/edición de tarea del panel, qué contenedores consumidores se paran antes de la copia y se reinician después. El caso de origen es co1: parar `gitea` mientras se vuelca `gitea-db` para evitar escrituras de la app durante el dump. No sustituye el dump en caliente de PostgreSQL ni hace copias físicas en frío: el contenedor target sigue en marcha porque `pg_dump` lo necesita.

## Ficheros implicados

- Backend: `migrations/0011_job_stop_containers.sql`, `src/api/containers.rs` (nuevo), `src/api/jobs.rs`, `src/api/mod.rs`, `src/db/{migrate.rs,mod.rs}`, `src/db/entities/job.rs`, `src/docker/{cliente.rs,ipc_cliente.rs,mod.rs}`, `src/ipc/{mensaje.rs,mod.rs}`, `src/engine/ejecucion.rs`, `src/motor/servidor.rs`, `src/state.rs`, `src/test_support.rs` y `tests/sec_06_separacion_privilegios.rs`.
- Panel: `ui/src/api/contenedores.ts`, `ui/src/hooks/useContenedores.ts`, `ui/src/hooks/claves.ts`, `ui/src/components/ModalDeTarea/ModalDeTarea.tsx` y sus tests, `ui/src/services/api/types.ts`, `ui/tests/fixtures.ts`, `ui/tests/fetchDePrueba.ts`.
- Specs: deltas de `engine`, `motor-ipc`, `api-resources` y `ui` dentro del change.

## Cómo funciona

1. El panel pide `GET /api/v1/containers`; la API no tiene el socket del daemon: reenvía la nueva solicitud IPC `ListarContenedores` al proceso privilegiado `kesto-motor`, que consulta bollard y devuelve nombre, estado y etiquetas. La respuesta usa la envoltura paginada `data.items`, igual que los demás listados.
2. El modal ofrece un multi-select con búsqueda. Solo aparecen contenedores `running`; se excluyen el `container_name` del target seleccionado y `kesto`, `kesto-motor`, `kesto-ipc-init`. Si el catálogo falla, se muestra un aviso con «Reintentar» y el guardado queda bloqueado; un error del API (incluido el `503`) se asocia al campo `stop_containers`.
3. El alta/edición guarda `stop_containers` como JSON en la columna homónima de `backup_jobs` (añadida en la 0011). El borde valida caracteres de nombre, existencia y estado `running` en el catálogo, y rechaza con `400` que nombra el campo si aparece el target o la infraestructura. El disparo manual revalida la lista almacenada.
4. En ejecución, el engine comprueba de nuevo el estado de cada contenedor: solo para y reinicia los que siguen vivos. Un fallo al leer la tarea o al reconsultar el estado hace fallar la ejecución, en lugar de omitir la parada en silencio. Se conservan el rollback si falla una parada parcial, el aviso no fatal si falla el reinicio tras una copia correcta y el candado global que serializa las copias con paradas.
5. La lista blanca IPC pasa de siete a ocho operaciones: se añade `ListarContenedores` y se documenta también `DetenerContenedor`, que ya existía en código pero no en la spec. El UID del par se comprueba antes de cualquier solicitud.

## Variables y migración

- `KESTO_STOP_CONTAINERS` deja de ser la fuente permanente: la migración 0011 la usa solo como **valor inicial** de las tareas ya existentes. Las tareas nuevas se configuran en el panel. En co1 la variable está vacía, así que no cambia nada.
- La columna es `stop_containers TEXT NOT NULL DEFAULT '[]'` con `CHECK(json_valid(...))`. Los nombres se guardan, no IDs, igual que en la variable anterior.
- La siembra desde la variable se hace en Rust (`preparar_con`) porque la migración SQL no puede leer el entorno; distingue «tabla `_sqlx_migrations` no existe» de otros errores, que se propagan como `DbError`.

## Cómo desplegar y verificar

Tras merge a `development` y release, en co1: `docker compose pull kesto && docker compose up -d`. Verificación funcional: abrir la tarea `gitea-db`, seleccionar `gitea` en el multi-select, guardar y disparar; comprobar en SQLite que la ejecución termina en `success` con `snapshot_id`, que `gitea` estuvo parado durante el volcado y que volvió a arrancar.

## Decisiones y follow-ups

- Cualquier contenedor `running` es elegible salvo el target de la tarea y la infraestructura de Kesto. No se añadió RBAC: se acepta que el panel autenticado vea nombres y estados de todos los contenedores.
- Concurrencia resuelta con candado global en esta versión; el bloqueo por contenedor queda como mejora futura si hiciera falta paralelismo.
- No se ofrecen contenedores parados ni se arrancan contenedores que el operador apagó después de configurar la tarea.
- Se corrigió la spec `motor-ipc`, que decía «seis variantes» cuando la implementación ya tenía siete.
- Verificación: 927 tests Rust y 367 tests UI en verde; `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `npx tsc --noEmit` y `pnpm run lint` limpios. Auditorías Rust y React APPROVE. E2E en co1 verificada el 2026-11-29: tarea gitea-db con stop_containers=["gitea"], ejecución success con snapshot_id (94.542.890 bytes), gitea reiniciado al terminar a las 18:05:49Z y gitea-db-1 nunca parado. Release v0.20.0 desplegada; PRs #227, #228 y #229 mergeados.
