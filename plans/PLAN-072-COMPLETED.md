# PLAN-072 — Diagnóstico y reenvío de KESTO_SQLITE_IMAGE al motor E2E (issue #289)

## Contexto
El E2E `copia_y_restauracion_de_sqlite_conserva_la_base` falla de forma determinista en CI desde #285 con el mensaje genérico enmascarado «el motor de contenedores no está disponible» (CI run 50025319500, aserción en `tests/e2e/arnes.rs:1462`). Rama de trabajo: `fix/diagnostico-motor-e2e-sqlite` desde `development` (`6b2b8be`). Change OpenSpec: `diagnostico-motor-e2e`.

## Objetivos
- **O1 — Reenvío de la variable al motor**: el arnés E2E lanza `kesto-motor` con `.env_clear()`; `KESTO_SQLITE_IMAGE` nunca llegaba al proceso privilegiado, que la lee en tiempo de operación (`src/motor/servidor.rs`). El arnés la resuelve del entorno del test (`resolver_imagen_sqlite`, patrón de `resolver_el_socket`) y la reenvía con `.env(...)` en el `Command` del motor, abortando con motivo claro si falta.
- **O2 — Rama explícita `ImagenSqliteNoConfigurada`**: caía en el catch-all `_ =>` de `fallo_de_docker` y se enmascaraba. Tiene rama propia con mensaje fijo que nombra la variable, sin interpolar causa ni publicar socket/credenciales.
- **O3 — Catch-all con causa real, sin filtrar**: la rama `otro =>` registra la causa con `tracing::error!` redactando las variantes sensibles (`MotorNoDisponible`, `MotorNoContesta`, `SocketInexistente`) y sin publicar la ruta del socket ni credenciales ni en el registro ni por IPC.
- **O4 — Verificación E2E local**: el escenario pasa en local con podman tras recompilar `kesto-motor` (`cargo test` no reconstruye el binario externo que lanza el arnés). VERIFICADO: `1 passed` (91 s) por el director del proyecto.
- **O5 — Auditoría**: `@rust-reviewer` sobre `development..68454db`: APROBADO global; hallazgo menor aceptado como riesgo residual (tag de imagen derivada no único por ejecución; CI serializa el E2E).
- **O6 — Causa raíz real del escenario**: con O1–O3 operativos y el diagnóstico visible (`MontajeImplicadoNoEncontrado` en el registro del motor), se confirmó que `alpine_con_sqlite` (`tests/e2e/escenarios.rs:456`) creaba el contenedor con `montaje: None`: `/datos/base.db` vivía en la capa editable y el flujo SQLite de #285 exige un **montaje implicado** (bind mount del host que cubra `db_path`) para el auxiliar (`src/engine/extraccion.rs:1456`, `src/docker/mod.rs:147`). Corrección: bind rw del directorio de datos en `/datos` (`Receta::montaje_solo_lectura`), e imagen auxiliar que garantiza `sqlite3` (el `.dump` corre dentro del auxiliar; `alpine:3.23` pelado no lo trae — imagen derivada vía contenedor temporal + `commit_container`).

## Restricciones
- No tocar el flujo SQLite de #285, ni SSE, ni endpoints.
- Contrato de no-filtración: ni la ruta del socket ni credenciales por IPC ni por registro.
- Podman en local; Docker solo en producción/CI.
- Gitflow: nada directo a `main`/`development`; conventional commits + gitmoji; PR a `development`.

## Tareas
- [x] T1 Change OpenSpec `diagnostico-motor-e2e` validado.
- [x] T2 O2+O3: rama `ImagenSqliteNoConfigurada`, catch-all con `tracing::error!` redactado, test unitario (`76d8bf5`).
- [x] T3 Auditoría `@rust-reviewer` de `76d8bf5`: APROBADO; observación: O1 sin cablear.
- [x] T4 O1 cableado + redacción de `SocketInexistente` (`94e0a61`).
- [x] T5 Diagnóstico final con registro persistente del motor: causa raíz `MontajeImplicadoNoEncontrado` (O6).
- [x] T6 O6: montaje del directorio de datos en el escenario + bind rw + imagen auxiliar con `sqlite3`; huecos de `94e0a61` cerrados (`68454db`).
- [x] T7 O4: E2E local verde del escenario SQLite (verificado por el director).
- [x] T8 Auditoría final `@rust-reviewer` de `development..68454db`: APROBADO.
- [x] T9 Cierre: artefactos pusheados (`a4b3189`), fix de tests `e1920fe`, PR #290 a `development` con CI verde (run 50062159653); evidencia en el issue #289; `docs/FEATURE-072-diagnostico-motor-e2e.md`; renombrar este plan a `PLAN-072-COMPLETED.md`; archivar el change OpenSpec.

## Riesgos
- La imagen del auxiliar sin `sqlite3` haría fallar el `.dump` («executable file not found»): la batería la garantiza con imagen derivada.
- Un bind `:ro,z` fijo rompería la siembra (escritura en `/datos`): `Receta::montaje_solo_lectura` controla `ro|rw`.
- Riesgo residual aceptado: el tag `localhost/kesto-e2e-sqlite-aux:<tag>` no es único por ejecución; dos E2E concurrentes con la misma imagen base competirían en `commit_container` (imágenes derivadas funcionalmente idénticas; CI serializa el job E2E). Follow-up: tag por ejecución si el E2E pasa a ejecuciones concurrentes.
- Preexistente (ajeno, follow-up): `cargo test --workspace --features motor` no compila por gating de `ipc_cliente` en `src/api/containers.rs`/`src/api/jobs.rs` (confirmado también en `development`).