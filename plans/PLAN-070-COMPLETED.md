# PLAN-070 — SQLite sin binario en la imagen destino: contenedor auxiliar efímero de Kesto (issue #284)

- Issue de entrada: GitHub #284 «SQLite sin binario en la imagen: que Kesto aporte el cliente en un contenedor propio».
- Rama de trabajo: `feature/sqlite-contenedor-auxiliar` desde `development` (gitflow: conventional commits + gitmoji, PR a `development`; nunca commits directos a `development`/`main`).
- Documentación de la feature al cerrar: `docs/FEATURE-070-sqlite-contenedor-auxiliar.md` (qué es, ficheros implicados, cómo funciona, variables/config, cómo habilitar/desplegar, decisiones y follow-ups). Al completar: marcar tareas y renombrar a `plans/PLAN-070-COMPLETED.md` (git mv; nunca borrar).

## Objetivo
Respaldar (backup) y restaurar targets `sqlite` en cualquier imagen de aplicación destino, aunque no traiga `sqlite3` ni `readlink`: Kesto crea un contenedor auxiliar efímero desde su propia imagen runtime (que pasa a instalar también `sqlite3`, como ya hace con `postgresql-client` y `mariadb-client`) montando únicamente el montaje implicado del contenedor destino. Volcado consistente en caliente (WAL) vía `sqlite3 -readonly <db_path> .dump`; restauración vía retirada del fichero y `sqlite3 -safe`.

## Decisiones cerradas (usuario, 2026-12-15)
1. Imagen del auxiliar: la imagen propia de Kesto. Referenciada por una env nueva y explícita (a definir nombre en la spec, p. ej. `KESTO_SQLITE_IMAGE`): sin ella no se puede nombrar la imagen propia en runtime. Comportamiento ante env ausente/vacía: error claro que nombra la variable (patrón del resto del arranque: vacía no cae en silencio a un defecto). Documentarla en `docs/ENTORNO.md`.
2. Alcance: backup Y restauración pasan al auxiliar. Solo-backup queda descartado.
3. El `Dockerfile` runtime añade el paquete `sqlite3` (etapa 3, junto a los clientes actuales).

## Estado actual (verificado)
- Backup: `src/engine/extraccion.rs:1170-1224` compone exec en el contenedor destino `sqlite3 -readonly <db_path> .dump` (env vacío, guarda anti-bandera `sin_ser_bandera`). Antes del volcado, `volcar` (extraccion.rs:1437) llama `comprobar_la_forma_canonica_del_db_path` (:1294): exec `readlink -f <db_path>` dentro del destino; si falta el binario, error `FormaCanonicaNoSePudoComprobar` (hay test que lo fija: `un_contenedor_sin_readlink_falla_la_comprobacion_sin_silenciarse`, :4197).
- Restauración: `src/engine/restauracion.rs:276-326` compone en el destino dos órdenes: retirada `rm -f <db_path> <db_path>-wal <db_path>-shm` y reimportación `sqlite3 -safe <db_path>`; la comprobación canónica (readlink) va antes de la retirada para que un db_path no canónico no borre nada.
- Cliente Docker: `src/docker/cliente.rs` sabe conectar (bollard, `API_DEFAULT_VERSION` fijada en la llamada :68), `ejecutar`/`ejecutar_con_entrada` (exec con drenaje e inactividad), `inspect_container` solo dentro de `exigir_fuente_de_copia` (:580; mitad pura :751). NO existen: crear contenedor, borrar contenedor, leer mounts (`MountPoint`). `stop/start_container` sí existen (son sobre contenedores ajenos, no auxiliares).
- IPC: `src/ipc/mensaje.rs` no conoce sqlite ni mounts; el flujo `Ruta::PorContenedor { contenedor, orden, db_path }` viaja del motor al worker.
- `Dockerfile` etapa runtime (:105-115): instala `postgresql-client mariadb-client`, NO `sqlite3`.
- Tests existentes a preservar/adaptar: `el_comando_de_un_sqlite_es_el_dump_de_su_fichero_y_no_un_cp` (:2331), `un_sqlite_no_lleva_entorno`, rechazos de `db_path`/bandera/`container_name`, y las pruebas de `readlink -f` (:4050-4257). Baseline verde antes de tocar nada: `just check`.
- Residuo a limpiar: un subagente explorador creó por error `openspec/changes/archive/2026-12-15-sqlite-ephemeral-container/` (sin versionar, propuesta incoherente ya archivada). Tarea 0 lo elimina; no forma parte de esta feature.

## Diseño objetivo
1. Resolución del montaje (solo `sqlite`): inspeccionar el contenedor destino (`inspect_container`), obtener sus `MountPoint` y elegir el de destino más largo que sea prefijo de `db_path` (el montaje «implicado»). Si ninguno contiene `db_path`, error anterior a ejecutar nada, que nombre el campo/contenedor y no filtre rutas sensibles más allá de lo necesario. La comprobación de forma canónica (`readlink -f`) deja de hacerse en el destino y pasa a hacerse dentro del auxiliar sobre el mismo montaje (mismo `db_path` porque el destino del montaje se conserva): los componentes de enlace dentro del sistema montado se resuelven igual; symlink fuera del montaje implicado = fuera de la frontera declarada por el operador (decisión a explicitar en rustdoc y en docs/FEATURE-070).
2. Auxiliar efímero (backup): crear contenedor desde `KESTO_SQLITE_IMAGE` con: único mount = el implicado, `Source` del destino → mismo `Destination`, solo lectura en backup / lectura-escritura en restauración; sin red; sin credenciales; nombre/etiqueta de Kesto que garantice limpieza y no colisión; proceso principal persistente trivial (sleep) y trabajo por `exec` reutilizando `Cliente::ejecutar` (streaming stdout→buffer→`NodeWriter`, sin fichero temporal, misma inactividad máxima) o por proceso principal si el diseño lo justifica (preferir exec para reutilizar el drenaje probado). Limpieza garantizada (borrar con `remove_container` forzando si hace falta) en éxito y en error, antes de devolver el resultado.
3. `exigir_fuente_de_copia`: el auxiliar lo ponemos nosotros, así que debe llevar la etiqueta que la guarda exige (o eximirse explícitamente por ser contenedor propio creado en la misma llamada) — a decidir en spec sin debilitar la frontera para contenedores ajenos.
4. Restauración: retirada (`rm -f db,-wal,-shm`) y reimportación (`sqlite3 -safe` con el volcado por stdin vía `ejecutar_con_entrada`) dentro del auxiliar con el montaje en rw; la comprobación canónica va antes de la retirada, igual que hoy. Contenido no confiable: se mantiene `-safe` obligatorio.
5. IPC/mensaje: extender `Ruta::PorContenedor`/mensaje solo si hace falta para transportar el descriptor del auxiliar (montaje implicado, imagen, modo ro/rw); mantener compatibilidad con el worker secuencial por repositorio S3 (un auxiliar por operación, nunca concurrente por repo).
6. Errores nuevos si hacen falta (montaje no encontrado, imagen no configurada, fallo de creación/borrado del auxiliar) siguiendo el estilo de errores existentes (nombran campo/contenedor, no repiten secretos ni URLs).

## Tareas (TDD estricto, tras aprobación de la spec OpenSpec)

### Fase 0 — Saneamiento y baseline
- [x] 0.1 Eliminar `openspec/changes/archive/2026-12-15-sqlite-ephemeral-container/` (residuo sin versionar de una exploración).
- [x] 0.2 Crear rama `feature/sqlite-contenedor-auxiliar` desde `development` actualizado.
- [x] 0.3 Baseline: `just check` en verde sobre `development` antes de cualquier cambio.

### Fase 1 — SDD (OpenSpec) · STOP hasta aprobación del usuario
- [x] 1.1 `openspec new change sqlite-contenedor-auxiliar`; `proposal.md` con intención/alcance/impacto.
- [x] 1.2 Deltas de spec por módulo afectado (`src/docker/cliente.rs` / contenedor auxiliar, `src/engine/extraccion.rs`, `src/engine/restauracion.rs`, `src/ipc/mensaje.rs` si aplica) con contratos (tipos/firmas/env `KESTO_SQLITE_IMAGE`) y escenarios Given/When/Then: backup sin sqlite3/readlink en destino (WAL activo, volcado consistente), restore sin sqlite3 en destino, db_path fuera de todo montaje = error sin ejecutar, db_path no canónico = error sin borrar nada (restore) ni volcar (backup), fallo de creación/limpieza del auxiliar, imagen no configurada = error que nombra la variable, limpieza del auxiliar también en error. → `openspec/changes/sqlite-contenedor-auxiliar/specs/sqlite-auxiliar/spec.md`.
- [x] 1.3 `tasks.md` con este checklist en pasos TDD.
- [x] 1.4 PARAR y presentar la spec al usuario. Sin aprobación explícita no se escribe código ni tests nuevos. → **Aprobada por el usuario (2026-12-15)** con las resoluciones registradas en el delta (imagen solo al ejecutar; auxiliar con etiqueta de fuente de copia + `kesto.auxiliar=sqlite`; canonicidad dentro del auxiliar sobre el montaje implicado; sin fallback ni temporales).

### Fase 2 — TDD RED
- [x] 2.1 Tests que fallan por la funcionalidad ausente: resolución del montaje implicado (prefijo más largo, sin montaje), construcción del contenedor auxiliar (config: imagen, único mount ro/rw, sin red), limpieza garantizada (mock/fake del cliente donde hoy se mockea), y escenarios de error de 1.2. Reutilizar/adaptar las pruebas existentes de extraccion.rs (:2315-2447 y :4050-4257) y de restauracion en lugar de duplicarlas.
- [x] 2.2 Ejecutar (`cargo test` / `just check` parcial) y confirmar RED real de lo nuevo con el resto en verde.

### Fase 3 — TDD GREEN (mínimo para pasar)
- [x] 3.1 `src/docker/cliente.rs`: métodos de inspección de mounts, creación del auxiliar, borrado seguro; reutilizar `ejecutar`/`ejecutar_con_entrada`. Respetar: versión de API fijada en la llamada, drenaje en el mismo runtime, inactividad máxima del motor.
- [x] 3.2 `src/engine/extraccion.rs`: rama sqlite usa el auxiliar (montaje implicado ro, `readlink -f` y `sqlite3 -readonly … .dump` dentro del auxiliar); mantener guardas (anti-bandera, env vacío, errores por campo).
- [x] 3.3 `src/engine/restauracion.rs`: rama sqlite usa el auxiliar rw (retirada + `sqlite3 -safe`); comprobación canónica antes de borrar.
- [x] 3.4 `src/ipc/mensaje.rs`: solo si el diseño necesita transportar el descriptor del auxiliar.
- [x] 3.5 Config: lectura de `KESTO_SQLITE_IMAGE` según el patrón de arranque vigente (vacía/ausente = error que la nombra; documentar en `docs/ENTORNO.md`).
- [x] 3.6 `Dockerfile`: paquete `sqlite3` en la etapa runtime.
- [x] 3.7 Verificar: tests en verde + `cargo check` (y lo que fije `just check`).

### Fase 4 — REFACTOR y auditoría
- [x] 4.1 `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace` (= `just check`), más `just check-all` si aplica.
- [x] 4.2 Auditoría con `@rust-reviewer` (ownership, errores, limpieza del auxiliar en todos los caminos, seguridad del montaje ro/rw, sin regresión de la frontera de fuente de copia). Corregir lo que señale y re-ejecutar.
- [x] 4.3 Actualizar rustdoc que hoy afirma «el contenedor destino tiene que traer readlink además de sqlite3» (extraccion.rs:1020-1022, :1305-1310, :1694-1696) y cualquier texto de UI/API que documente ese requisito.

### Fase 5 — Cierre y verificación final
- [x] 5.1 Prueba end-to-end con motor real (podman en local; nunca `docker`: la máquina lo prohíbe) si el entorno lo permite: backup y restore de un sqlite con WAL dentro de una imagen sin `sqlite3` ni `readlink`; follow-up manual documentado en docs/FEATURE-070.
- [x] 5.2 `docs/FEATURE-070-sqlite-contenedor-auxiliar.md` completa.
- [ ] 5.3 Marcar este plan, `git mv plans/PLAN-070.md plans/PLAN-070-COMPLETED.md`; `openspec archive sqlite-contenedor-auxiliar`; commits gitmoji por tarea y PR a `development` (sin commitear el residuo de la tarea 0.1).

## Fuera de alcance
- Tocar MariaDB/PostgreSQL (siguen por exec en destino / clientes en la imagen de Kesto).
- Copia de ficheros `.db` por bytes o `.backup` a fichero temporal (prohibido por el §4: streaming sin temporales).
- Cambiar el esquema SSE ni los endpoints `/api/v1/*`.

## Riesgos / preguntas abiertas para la spec
- Semántica de la comprobación canónica cuando el symlink está por encima del montaje implicado (ver Diseño §1).
- Nombre exacto y obligatoriedad de la env de la imagen (`KESTO_SQLITE_IMAGE`) y su defecto si existe.
- Etiqueta/frontera `exigir_fuente_de_copia` para el auxiliar propio.
- Contenedores destino sin montajes (todo en la capa escribible): por diseño no soportados — error claro, no fallback a exec en destino.

## Verificación de aceptación (contra la issue #284)
- [ ] Un target sqlite en una imagen sin `sqlite3` ni `readlink` se respalda con volcado consistente en caliente (WAL activo) y se restaura.
- [ ] El auxiliar es efímero, monta solo el montaje implicado (ro en backup) y se borra siempre, también en error.
- [ ] `just check` (y auditoría) en verde; docs y plan cerrados como arriba.
