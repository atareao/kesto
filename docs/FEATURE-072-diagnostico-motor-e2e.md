# FEATURE-072 — Diagnóstico y reenvío de KESTO_SQLITE_IMAGE al motor E2E

Issue: #289 · Plan: `plans/PLAN-072-COMPLETED.md` · Change OpenSpec: `diagnostico-motor-e2e` (archivado) · Rama: `fix/diagnostico-motor-e2e-sqlite` → PR a `development`.

## Qué es

El E2E `copia_y_restauracion_de_sqlite_conserva_la_base` fallaba de forma determinista en CI desde #285 con un mensaje genérico enmascarado («el motor de contenedores no está disponible»). Esta feature arregla las tres causas encadenadas y deja el diagnóstico visible para el futuro.

## Causas (en el orden en que se descubrieron)

1. **El arnés no reenviaba `KESTO_SQLITE_IMAGE`**: el arnés E2E lanza `kesto-motor` con `.env_clear()` y solo reenviaba `DOCKER_HOST`, `KESTO_MOTOR_SOCKET`, `KESTO_API_UID`, `KESTO_BACKUP_ROOT` y `RUST_LOG`. El motor lee la variable en tiempo de operación, así que nunca llegaba.
2. **El catch-all enmascaraba la causa**: `ImagenSqliteNoConfigurada` caía en la rama `_ =>` de `fallo_de_docker` y salía el mensaje genérico, sin decir qué faltaba.
3. **El escenario no tenía montaje implicado (causa raíz)**: `alpine_con_sqlite` creaba el contenedor con `montaje: None` — `/datos/base.db` vivía en la capa editable —, pero el flujo SQLite de #285 materializa un contenedor **auxiliar** desde `KESTO_SQLITE_IMAGE` con el montaje implicado del host (`seleccionar_montaje_implicado`, `src/docker/mod.rs:147`) y ejecuta allí `sqlite3 -readonly <db_path> .dump` (`src/engine/extraccion.rs:1456`). Sin bind mount, `MontajeImplicadoNoEncontrado`.

## Ficheros implicados

- `src/motor/servidor.rs`: rama explícita `ImagenSqliteNoConfigurada` (mensaje fijo que nombra la variable, sin interpolar causa); catch-all con `tracing::error!` redactando `MotorNoDisponible`, `MotorNoContesta` y `SocketInexistente`; `fallo_de_docker` a `pub(crate)`.
- `src/main.rs`: test `fallo_de_docker_no_registra_la_ruta_del_socket_inexistente` con `capturar_log()` (`src/test_support.rs`): ni el registro ni la respuesta IPC publican la ruta del socket.
- `tests/e2e/arnes.rs`: `resolver_imagen_sqlite` (+5 tests) y su cableado al `Command` del motor (aborts con motivo claro si falta); `Receta::montaje_solo_lectura` (bind `ro|rw,z`); `asegurar_imagen_sqlite_con_binario` (imagen derivada con `sqlite3` vía contenedor temporal + `commit_container`, tag `localhost/kesto-e2e-sqlite-aux:<tag>`).
- `tests/e2e/escenarios.rs`: `alpine_con_sqlite` monta un directorio del host (`mundo.trabajo`) en `/datos` como `rw`.

## Cómo funciona

El arnés resuelve `KESTO_SQLITE_IMAGE` del entorno del test (patrón de `resolver_el_socket`: ausente/vacía/espacios aborta nombrando la variable) y la reenvía al motor. Si la imagen base no trae `sqlite3`, la batería construye una derivada (`apk add --no-cache sqlite` en un contenedor temporal, confirmado con `commit_container`) y la usa para el auxiliar. El motor, al faltar la variable, responde un fallo IPC que nombra la variable; el catch-all registra la variante real de forma redactada.

## Configuración

Sin variables nuevas de despliegue. En la batería E2E: `KESTO_SQLITE_IMAGE` obligatoria (p. ej. `docker.io/library/alpine:3.23`; la batería garantiza el binario `sqlite3` derivándolo si hace falta). Recordatorio operativo: `cargo test --features e2e` **no** reconstruye `kesto-motor` (`required-features = ["motor"]`): recompilar con `cargo build --bin kesto-motor --features motor` antes de lanzar el E2E (CI ya tiene el paso explícito).

## Decisiones

- **Redacción por variante, no `Debug` completo**: el catch-all loguea el nombre de la variante y mensajes fijos redactados; `SocketInexistente` nunca publica su campo `socket`.
- **Imagen derivada vía `commit` (no `build_image`+tar)**: reutiliza las APIs ya presentes en el arnés y no añade dependencias.
- **Bind rw solo para el contenedor fuente SQLite**: `Receta::montaje_solo_lectura`; el resto (S3, MariaDB, PostgreSQL) sigue en `ro,z`.

## Follow-ups

- **Riesgo residual aceptado**: el tag de la imagen derivada no es único por ejecución; dos E2E concurrentes con la misma imagen base competirían en `commit_container` (imágenes funcionalmente idénticas; CI serializa el job). Si el E2E pasa a ejecuciones concurrentes: tag por ejecución (`marca`/uuid).
- **Preexistente (ajeno a esta feature)**: `cargo test --workspace --features motor` no compila por gating de `ipc_cliente` en `src/api/containers.rs`/`src/api/jobs.rs` (existe también en `development`).
- Issue abierto (fuera de alcance, del HANDOFF): si el scope `create` de tokens debería cubrir PUT/DELETE.

## Evidencia

- E2E local (podman, `KESTO_SQLITE_IMAGE=docker.io/library/alpine:3.23`): `1 passed; 0 failed` (91 s), verificado por el director del proyecto sobre `68454db`.
- Auditoría `@rust-reviewer` de `development..68454db`: APROBADO global.
- `fmt`/`clippy -D warnings`/suite workspace: verdes (informes del dev y del reviewer).