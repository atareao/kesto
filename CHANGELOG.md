# Changelog
## [0.28.3] - 2026-12-18

### Bug Fixes

- Añade migración 0012 faltante en el árbol (fix #292)
## [0.28.2] - 2026-12-18

### Bug Fixes

- Restaura checksum de migración 0009 y añade 0012 para scope create

### Miscellaneous Tasks

- Release v0.28.2
## [0.28.1] - 2026-12-17

### Bug Fixes

- Diagnostica y reenvía KESTO_SQLITE_IMAGE al motor E2E
- Cablea KESTO_SQLITE_IMAGE al motor y redacta socket en el catch-all
- Monta el directorio de datos en el escenario E2E de SQLite

### Documentation

- Artefactos OpenSpec, plan y feature doc del issue #289
- Cierre del issue #289 — plan completado y checkboxes finales
- Archiva el change OpenSpec diagnostico-motor-e2e en specs/

### Miscellaneous Tasks

- Release v0.28.1

### Testing

- Usa unwrap_err en los tests del resolver de la imagen SQLite
## [0.28.0] - 2026-12-17

### Features

- *(api)* Add create scope for API tokens (#283)

### Miscellaneous Tasks

- *(plans)* Marca PLAN-071 como completado (#286)
- Release v0.28.0
## [0.27.3] - 2026-12-16

### Bug Fixes

- Alinea tests sqlite ignorados con el flujo auxiliar sin bind mount

### Miscellaneous Tasks

- Release v0.27.3
## [0.27.2] - 2026-12-16

### Miscellaneous Tasks

- Añade KESTO_SQLITE_IMAGE al job E2E
- Release v0.27.2
## [0.27.1] - 2026-12-16

### Bug Fixes

- Test espera MontajeImplicadoNoEncontrado sin bind mount

### Miscellaneous Tasks

- Release v0.27.1
## [0.27.0] - 2026-12-16

### Features

- Respaldo/restauración SQLite con contenedor auxiliar efímero (#285)
- Release v0.27.0 (merge development for #284 sqlite auxiliary container)

### Miscellaneous Tasks

- Release v0.27.0
## [0.26.0] - 2026-12-13

### Documentation

- *(openspec)* Plan, spec archivada y FEATURE-069 de claves API (#278)

### Features

- *(ui)* Sección Claves API en Ajustes para conectar agentes por MCP (#278)
- *(mcp)* Publicar kesto-mcp en crates.io con cada release (#278)

### Miscellaneous Tasks

- Release v0.26.0
## [0.25.0] - 2026-12-07

### Features

- *(repositorios)* Métrica de bytes únicos y GET /api/v1/repositories/{id}/space (#271)

### Miscellaneous Tasks

- Release v0.25.0
## [0.24.1] - 2026-12-06

### Documentation

- *(openspec)* Archivar el change del advisory curve25519
- *(openspec)* Fusionar SEC-19/20/21 en las specs canónicas y cerrar el change
- /health ya no publica el modo de autenticación

### Miscellaneous Tasks

- *(openspec)* Aparcar el change de arm64 hasta #129
- Release v0.24.1
## [0.24.0] - 2026-12-05

### Documentation

- *(openspec)* Propuesta para resolver el DNS del endpoint (#182)
- *(feature-067)* Entrega, estado y seguimiento del pinning (#182)
- *(openspec)* Archivar endpoint-resolucion-dns en api-resources
- *(openspec)* Cerrar el registro del change con el PR #264

### Features

- *(api)* Resolver el nombre del endpoint en el borde (#182)

### Miscellaneous Tasks

- *(plans)* Dar por cerrado PLAN-068 tras la entrega de #182
- Release v0.24.0
## [0.23.5] - 2026-12-05

### Documentation

- Registrar alerta Dependabot #4 (rsa 0.9.10) como riesgo aceptado en seguimiento (#260)
- *(plans)* Archivar PLAN-067 (SEC-19/20/21, TDD campaign #168)

### Miscellaneous Tasks

- Release v0.23.5
## [0.23.4] - 2026-12-05

### Miscellaneous Tasks

- Release v0.23.4
## [0.23.3] - 2026-12-05

### Miscellaneous Tasks

- Release v0.23.3
## [0.23.2] - 2026-12-05

### Miscellaneous Tasks

- Release v0.23.2
## [0.23.1] - 2026-12-05

### Miscellaneous Tasks

- Release v0.23.1
## [0.23.0] - 2026-12-05

### Bug Fixes

- *(restauracion)* Clasificar la primera sección por estructura

### Documentation

- Archivar change y documentar FEATURE-064 (issue #244)
- *(Feature-061)* Registrar doc de pestañas en el modal
- *(Feature-061)* Marcar task 3.3 completada en change archivado
- *(restauracion)* Política por estructura y cota real
- Cerrar el plan 065 tras el merge de #246
- Argon2id, rotación y cierre de la feature 066
- Cerrar las casillas 9.3 y 9.4 del change

### Features

- SEC-19 token pagination (Closes #168)
- *(crypto)* Sobre `v2:` con Argon2id y sal persistida por valor

### Miscellaneous Tasks

- Release v0.23.0

### Performance

- *(api)* Los listados calculan `has_*` en SQL y no descifran

### Testing

- *(e2e)* Restaurar dos veces un pg_dump de una base falla
## [0.22.1] - 2026-12-03

### Miscellaneous Tasks

- Release v0.22.1
## [0.22.0] - 2026-12-01

### Bug Fixes

- *(restauracion)* -v y ON_ERROR_STOP=1 como argv separados para psql (issue #244)

### Documentation

- Abrir PLAN-063 y change OpenSpec de versión en /ajustes (issue #240)
- Corregir design/tasks — versión solo en sesión OIDC (Disabled no monta /auth/*)
- Archivar change de versión en sesión y documentar FEATURE-063
- Abrir PLAN-064 y change de fix argv ON_ERROR_STOP (issue #244)
- Actualizar párrafos desfasados de #175 en ARQUITECTURA y AGENTS
- Corregir la cláusula de volcado de una sola base en ARQUITECTURA (audit PR #245)
- Registrar la corrección de la auditoría y el issue #246 en PLAN-064 y tasks

### Features

- *(auth)* Exponer la versión del binario en la sesión para /ajustes (issue #240)

### Miscellaneous Tasks

- Release v0.22.0

### Styling

- Apply formatting

### Testing

- *(restauracion)* Exigir fronteras de argv en el doble de ON_ERROR_STOP (issue #244)
- *(e2e)* Borrar también `pruebas` antes de restaurar el volcado global de postgres (issue #244)
- Marcar tareas del change y del plan (issue #244)
- CI del PR en verde con E2E (docker) — casilla 3.3 (issue #244)
## [0.21.0] - 2026-12-01

### Bug Fixes

- *(restauracion)* Detectar errores SQL con ON_ERROR_STOP en secciones PostgreSQL

### Dependencies

- *(cargo)* Cerrar RUSTSEC-2026-0620 actualizando jsonwebtoken a 12

### Documentation

- *(stop-containers)* Archivar spec y cerrar PLAN-060
- *(stop-containers)* Registrar E2E verificada en co1
- *(incidente)* Plan y feature de la migración de co1 al motor
- *(incidente)* Actualizar estado de #173 y ruta del plan
- Documentar feature pestañas modal tarea y archivar plan
- Abrir PLAN-063 para próxima feature

### Features

- *(ui)* Añadir pestañas al modal de tarea

### Miscellaneous Tasks

- Release v0.21.0
## [0.20.0] - 2026-11-29

### Documentation

- *(stop-containers)* Spec, plan y documentación de la feature

### Features

- *(stop-containers)* Configurar paradas por tarea desde el panel

### Miscellaneous Tasks

- Release v0.20.0
## [0.19.2] - 2026-11-29

### Bug Fixes

- *(panel)* Normalizar los listados paginados de la API
- *(panel)* Mostrar el mensaje de protocolo en la UI

### Documentation

- Archivar fix de sesión OIDC y cerrar plan
- Documentar la corrección de listados paginados del panel
- *(api)* Describir el listado de jobs como paginado
- Plan y change de panel-listados-paginados (#222)
- Marcar verificaciones del fix de listados paginados
- Archivar fix de listados paginados y cerrar plan

### Miscellaneous Tasks

- Release v0.19.2

### Testing

- *(panel)* Reproducir panel en blanco con listados paginados
- *(panel)* Tipar el doble paginado asíncrono
- *(panel)* Cubrir aviso de protocolo y listados paginados
## [0.19.1] - 2026-11-29

### Bug Fixes

- *(panel)* Detectar sesión desde /api/v1/auth/session

### Documentation

- Cerrar SDD del fix de sesión OIDC del panel
- Marcar checks del fix de sesión OIDC

### Miscellaneous Tasks

- Release v0.19.1

### Testing

- *(panel)* Cubrir sesión OIDC sin auth_mode en health
## [0.19.0] - 2026-11-28

### Features

- *(engine)* Deduplicar volcados mediante manifest de cambios
- *(engine)* Detectar cambios MySQL/MariaDB para deduplicación
- *(motor)* Detener contenedores antes de copiar

### Miscellaneous Tasks

- Archivar plan 055 (dedup-manifest / mysql change detector)
- Archivar backup-container-stop
- Release v0.19.0
## [0.18.1] - 2026-11-27

### Bug Fixes

- *(release)* Adaptar el smoke test al health sin metadatos

### Miscellaneous Tasks

- Release v0.18.1
## [0.18.0] - 2026-11-26

### Bug Fixes

- *(ci)* La puerta de dependencias no veía kesto-mcp sin --workspace
- *(db)* Propaga el fallo del hash HMAC en vez de degradar a vacío
- *(test)* Restaurar el cliente Docker real en el arnés E2E
- *(api)* Resolver conflictos de stash en tests de repositorios
- *(motor)* Mantener el IPC vivo durante execs largos y redactar la ruta

### Dependencies

- *(seguridad)* Zstd 0.13.4, rmcp 3.11 y async-executor 1.14.1
- *(db)* Sqlx 0.9.1 con SQLite empaquetado 3.54.1 y libsqlite3-sys saneado
- Sube url a 2.5.9 (RUSTSEC-2026-0592)
- Actualiza cookie 0.18.2 → 0.18.3 por RUSTSEC-2026-0594

### Documentation

- *(openspec)* Propuesta del endurecimiento del arranque y la autenticación
- Documenta el endurecimiento del arranque y de la autenticación
- *(openspec)* Marca el PR #170 y el issue de seguimiento #169
- Documentar el confinamiento de la frontera operador→motor
- *(spec)* Change proposal de endurecimiento de la restauración (#164)
- Documento de la feature 041 (endurecimiento de la restauración)
- Documento de la feature 042 (arreglo del flake de la sonda)
- *(openspec)* Archiva el arreglo del flake de la sonda de arranque (#171)
- Documenta el endurecimiento de la superficie de API (#163, #165, #166)
- *(feature)* FEATURE-044 y la documentación del gate de dependencias
- *(feature)* El follow-up de chrono ya tiene dueño (#185)
- *(openspec)* Archiva el change saneamiento-de-dependencias y cierra PLAN-044
- Documenta el endurecimiento de cabeceras y del panel (FEATURE-045)
- *(test)* Completa el comentario del generador de claves del proveedor falso
- Documenta el endurecimiento OIDC y de tokens de API (SEC-22)
- Documentar la frontera motor/API y las variables IPC
- *(scheduler)* Document chrono→time migration (#185)
- *(plan)* Archive PLAN-053 (chrono migration)

### Features

- *(arranque)* Permiso explícito, loopback y credencial fuerte
- *(engine)* Confinar host_path, db_path y el contenedor del exec
- *(engine)* Restauración de PostgreSQL por base y endurecida (#164)
- Endurecimiento de la superficie de API (#163, #165, #166)
- *(panel)* La HSTS cubre el origen entero y la CSP es una política completa (SEC-12, SEC-18)
- Endurece la validación de entrada del borde (#168)
- *(auth)* Revocar la sesión al cerrarla y documentar la frontera mono-operador
- *(auth)* Endurece el flujo OIDC con PKCE S256
- *(db)* Firma los tokens de API con HMAC y zeroiza las claves
- *(motor)* Separar el daemon en un binario privilegiado
- *(api)* SEC-15 sanitize error_message + SEC-22 endpoint validation (grupo 5)
- Implementar SEC-19/SEC-20/SEC-21 — paginación, CI pinned SHA, /health sin metadatos
- *(scheduler)* Migrate chrono/chrono-tz to native time scheduler

### Miscellaneous Tasks

- *(deploy)* Plantilla y smoke test en forma de producción
- *(openspec)* Archiva el endurecimiento del arranque y cierra PLAN-039
- *(openspec)* Change confinamiento-frontera-motor y PLAN-040
- *(openspec)* Marcar el cierre del PLAN-040 hasta el PR
- *(openspec)* Archiva el confinamiento de la frontera operador→motor
- *(openspec)* Change endurecimiento-superficie-api y PLAN-043
- *(openspec)* Archiva el endurecimiento de la restauración y cierra PLAN-041
- *(openspec)* Marcar el cierre del PLAN-042 hasta el PR
- *(openspec)* Cerrar la fila del cabo abierto con la reproducción hecha
- *(openspec)* Change saneamiento-de-dependencias y PLAN-044
- *(ci)* Puerta de cadena de suministro con cargo deny y cobertura del workspace
- *(openspec)* Archiva el endurecimiento de la superficie de API (#163, #165, #166)
- *(ci)* Observaciones del review sobre la puerta y su relato
- *(openspec)* Archiva el change endurecimiento-cabeceras-y-panel y cierra PLAN-045
- *(openspec)* Archiva endurecimiento-validacion-de-entrada y cierra PLAN-046
- Archivar endurecimiento-sesion-y-frontera
- Archivar endurecimiento-oidc
- Retrigger CI tras corregir el arnés E2E
- Retrigger CI tras correction E2E arnés
- *(openspec)* Archive chrono migration change (#185)
- Release v0.18.0

### Refactor

- *(test)* La seguridad de los AssertSqlSafe pasa de la prosa al compilador
- *(auth)* Registrar_login recibe el code_verifier por &str

### Testing

- *(e2e)* Sonda de arranque con confirmación del definitivo (#171)
- *(ci)* Prueba estructural del cableado de dependencias y del checksum de migraciones
- *(auth)* El proveedor falso captura el cuerpo del canje
- *(auth)* Prueba la recarga del JWKS con rotación de clave
- *(e2e)* Levantar el motor privilegiado en la batería
- *(openspec)* Complete chrono migration checklist
## [0.17.0] - 2026-11-20

### Bug Fixes

- *(e2e)* Reintento acotado del alta ante 502 bajo carga

### Features

- *(mcp)* Expone `limit` y `offset` en `list_snapshots`
- *(ui)* Conserva la página anterior al paginar en los tres listados

### Miscellaneous Tasks

- Release v0.17.0

### Refactor

- *(db)* Envuelve el conteo de restauraciones en la misma transacción

### Testing

- *(engine)* La prueba espera el evento final en el stream, no en la fila
## [0.16.0] - 2026-11-19

### Bug Fixes

- *(mcp)* Lee la envoltura de ejecuciones al listar
- *(mcp)* Fija limit=200 al listar instantáneas

### Documentation

- *(feature-032)* El emblema sale del badge de logo-portada.svg
- *(spec)* Propone la paginación con total en los tres listados
- *(openspec)* Marca hechas las tareas 1.1-1.3
- *(plan)* Añade el PLAN-033 de la paginación
- *(feature)* Documenta la paginación y sus decisiones
- *(openspec)* Archiva el change de paginación

### Features

- *(ui)* El emblema de la portada usa el badge de logo-portada.svg
- *(api)* [**breaking**] Envuelve el listado de ejecuciones en {executions, total}
- *(ui)* Pagina los tres listados contra el servidor
- *(api)* [**breaking**] Pagina el listado de instantáneas con total exacto

### Miscellaneous Tasks

- Release v0.16.0

### Testing

- *(api)* Asevera el total del filtro por id
## [0.15.0] - 2026-11-19

### Bug Fixes

- *(ci)* El guard de release.yml acepta el arco arm64 pausado

### Documentation

- *(feature-032)* Documenta la migración de identidad visual
- *(plan-032)* Cierra el plan como completado

### Features

- *(ui)* Migra la identidad visual al cubo K oscuro/naranja

### Miscellaneous Tasks

- Elimina del .gitignore las entradas de artefactos LocalAI
- *(ci)* Pausa temporalmente el build arm64 de la imagen
- *(ui)* Alinea el copy de la web con la tagline del lockup
- Release v0.15.0
## [0.14.0] - 2026-11-18

### Features

- *(ui)* Portada pública con logo y barra lateral solo con sesión

### Miscellaneous Tasks

- Release v0.14.0
## [0.13.1] - 2026-11-18

### Bug Fixes

- *(docker)* Cargar el workspace completo en el build de la imagen
- *(docker)* Crear src dummy del miembro en la capa final

### Miscellaneous Tasks

- Release v0.13.1
## [0.13.0] - 2026-11-18

### Documentation

- Cerrar purpose de verificacion-e2e y actualizar estado del repositorio
- *(openspec)* Propuesta y plan de la portada pública (#118)
- *(openspec)* Propuesta y plan del MCP y tokens de API (#119)
- *(mcp)* Documentar el servidor MCP y cerrar tareas de la fase 2 (#119)

### Features

- *(ui)* Portada pública para visitantes sin sesión (#118)
- *(api)* Tokens de API con scopes para el servidor MCP (#119)
- *(mcp)* Servidor MCP (crate kesto-mcp) sobre rmcp (#119)

### Miscellaneous Tasks

- Ignorar artefactos de LocalAI ajenos al proyecto
- *(plans)* Añadir PLAN-028 de limpieza del repositorio
- Ignorar backends/ de LocalAI
- *(plans)* Cerrar PLAN-028
- *(openspec)* Archivar portada y MCP y cerrar PLAN-029/030
- Release v0.13.0
## [0.12.0] - 2026-11-17

### Documentation

- *(agents)* El handoff es local y no se versiona
- *(agents)* El handoff es local y no se versiona

### Features

- *(repositorios)* Salud por repositorio (estado, comprobación e indicador)

### Miscellaneous Tasks

- Sacar HANDOFF.md del control de versiones
- Release v0.12.0
## [0.11.0] - 2026-11-17

### Documentation

- Relevo tras v0.10.0 y la release del panel
- *(specs)* Archivar renders-y-resiliencia-del-panel y cerrar PLAN-025
- *(specs)* Proponer recogida-de-temporales-de-prueba (#94)
- *(specs)* Archivar recogida-de-temporales-de-prueba y cerrar PLAN-026

### Features

- *(panel)* Renders correctos y resiliencia ante un S3 caído

### Miscellaneous Tasks

- Handoff tras cerrar #99/#100/#101 y #94
- Release v0.11.0

### Testing

- *(pruebas)* El arnés recoge sus temporales y no agota los inodos
## [0.10.0] - 2026-11-16

### Bug Fixes

- *(restauracion)* El directorio restaurado deja el contenido en la raíz del destino (#86)
- *(e2e)* La batería ignorada mide el contrato, no el canal del motor (#86)
- *(e2e)* Esperar a que la base exista, no a que el servidor escuche
- *(db)* La 0007 desambigua los nombres repetidos antes de exigir unicidad
- *(db)* La migración descarta la conexión si no reenciende las claves foráneas

### Documentation

- Relevo tras v0.9.0 y el desbloqueo de release-prepare
- *(spec)* Nombre de tarea obligatorio y único, y renders del panel (#87 #89 #93)
- *(spec)* Propuesta de batería e2e de copia y restauración (#86)
- *(spec)* Archiva el cambio de la batería e2e y su plan (#86)
- Feature 023, comandos y entorno de la batería e2e (#86)
- *(spec)* La 0007 desambigua los homónimos y trata el blanco como ausente
- El §3 y los docstrings de `job_name`, al día con la 0007
- *(spec)* Archivar contratos-y-renders-del-panel
- Feature 024, tareas del change cerradas (#87 #89 #93)
- Cerrar el PLAN-024 (PR #96)

### Features

- *(tareas)* El nombre de la tarea es obligatorio y único (#87)
- *(ui)* Nombre obligatorio, renders del panel y poda de directorio (#87 #89 #93)

### Miscellaneous Tasks

- Job e2e con motor de contenedores y los tests ignorados (#86)
- Release v0.10.0

### Refactor

- *(ui)* Una sola condición de confirmación y limpieza de la auditoría (#93)

### Testing

- *(e2e)* Batería de punta a punta de copia y restauración (#86)
- *(db)* `nombres` resuelve el lote y la ausencia es falta de clave
## [0.9.0] - 2026-11-15

### Bug Fixes

- *(ci)* Descargar vampus fuera del árbol y acotar el commit de release

### Documentation

- *(plan)* Spec SDD y PLAN-022 del filtro por target en Restauraciones
- Relevo tras el cierre de #67 y v0.8.0 (issue #79 en curso)
- *(restauracion)* FEATURE-022, archivo del change y cierre del plan 022
- Relevo tras la entrega de #79 (PR #80 abierto)
- Relevo tras la entrega de #79 (release v0.9.0 pendiente)

### Features

- *(restauracion)* Selector de target en la pantalla de Restauraciones

### Miscellaneous Tasks

- Release v0.9.0

### Testing

- *(restauracion)* Fijar el filtro por target en la pantalla de Restauraciones
- *(restauracion)* Reforzar el reinicio de paginación por estado
## [0.8.0] - 2026-11-15

### Documentation

- Actualizar el relevo tras la release v0.7.0
- *(sdd)* Change ajustes-de-sidebar y PLAN-019 (issue #66)
- FEATURE-019, cierre del plan y archivo del change SDD
- *(sdd)* Change nombre-de-la-tarea y PLAN-020 (issue #65)
- FEATURE-020, cierre del plan y archivo del change SDD (issue #65)
- Relevo tras #65 (nombre de la tarea) y el chore de vampus
- *(restauracion)* Change SDD, plan 021 y FEATURE-021
- *(plan)* Marcar el cierre del plan 021 (PR #77)
- Relevo tras #67 (fase 2 completada, PR #77)

### Features

- *(db,api)* Nombre legible de la tarea en el esquema y en los listados (issue #65)
- *(ui)* Muestra el nombre de la tarea en Tareas, Histórico y Snapshots (issue #65)
- *(restauracion)* Restaurar bases de datos en su contenedor y persistir la ejecución

### Miscellaneous Tasks

- *(ci)* Descargar vampus precompilado en lugar de compilarlo
- Release v0.8.0

### Styling

- *(ui)* Mandos al pie de la barra lateral y marca oculta al plegar (issue #66)
- *(ui)* Renombra a «Target» la columna del target en Tareas
## [0.7.0] - 2026-11-15

### Documentation

- *(handoff)* Relevo de la FEATURE-015 y release v0.6.1
- *(handoff)* Relevo para la FEATURE-016 (identidad visual y tema)
- Glosar el nombre Kesto (en esperanto: arca, caja, cesto o cajón)
- *(sdd)* Change identidad-visual-y-tema y PLAN-016 (issue #60)
- FEATURE-016, archivo del change y cierre del PLAN-016
- *(handoff)* Relevo con la FEATURE-016 entregada y el lab con el panel nuevo
- Cerrar PLAN-017 y follow-ups de FEATURE-016
- FEATURE-018, cierre del plan y del change SDD
- Reflejar el PR #68 abierto en el plan y el relevo
- Actualizar el relevo tras el merge del PR #68

### Features

- *(ui)* Identidad de marca y tema claro/oscuro (oscuro por defecto)
- *(engine)* Restaurar instantáneas sobre el target de origen
- *(api)* Endpoint de restauración y listado con el target
- *(ui)* Restaurar desde el panel con confirmación y fase

### Miscellaneous Tasks

- *(ui)* Separar tsconfig de aplicación, tests y tooling
- Type-checkear los tests del panel
- *(db)* Índice sobre job_executions.snapshot_id
- Release v0.7.0

### Refactor

- *(ui)* Eliminar memoización redundante del tema

### Testing

- *(ui)* Añadir test de frontera de TypeScript
## [0.6.1] - 2026-11-14

### Bug Fixes

- *(copia)* No dejar la instantánea de una copia fallida y hacer legible el volcado restaurado

### Documentation

- Relevo tras release v0.6.0
- *(sdd)* Change proposal de higiene de la copia (#52, #53)
- *(handoff)* Relevo de FEATURE-015 (higiene de la copia)

### Miscellaneous Tasks

- *(sdd)* Archivar higiene-de-la-copia y cerrar PLAN-015 (#52, #53)
- Release v0.6.1
## [0.6.0] - 2026-11-14

### Bug Fixes

- *(sqlite)* Copia en solo lectura y erratas de spec (#11)
- *(ui)* Db_path como campo obligatorio de lectura (#11)

### Documentation

- FEATURE-012 del hotfix del mtime y relevo de sesión
- *(plan)* Renombrar PLAN-012 a COMPLETED (#41)
- Relevo de sesión (FEATURE-013 en development; #11 pendiente)
- Refrescar el relevo (hash de development y #44 cerrado)
- *(sdd)* Change proposal de SQLite como motor de copia (#11)
- *(sqlite)* SRS, compose de ejemplo y feature 014 (#11)
- *(sqlite)* Cierre del plan, tasks y relevo (#11)
- Relevo tras merge de FEATURE-014 (#11)

### Features

- *(deploy)* HSTS opcional (KESTO_HSTS_MAX_AGE) y receta just backup-datos
- *(sqlite)* Tipo de origen SQLite con copia en caliente (#11)
- *(ui)* Fuente SQLite en el panel de fuentes (#11)

### Miscellaneous Tasks

- *(openspec)* Archivar dockerfile-copy-mtime y fundir el delta en specs/deploy (#41)
- *(sdd)* Archivar sqlite-copy-engine y cerrar PLAN-014 (#11)
- Release v0.6.0
## [0.5.2] - 2026-11-13

### Bug Fixes

- *(release)* Invalidar la huella de Cargo tras COPY para que la imagen compile el binario real

### Documentation

- *(openspec)* Change proposal del hotfix del mtime con COPY (#41)

### Miscellaneous Tasks

- Release v0.5.2
## [0.5.1] - 2026-11-13

### Documentation

- *(release-image-rapida)* Change proposal, spec delta y PLAN-011
- Documentación del proyecto (AGENTS, GIT_FLOW, arquitectura, entorno) y assets
- *(release-image-rapida)* Doc de feature, cierre del plan y archivo del change

### Miscellaneous Tasks

- *(release)* Build nativo por arquitectura, manifest list y sccache
- Release v0.5.1

### Testing

- *(ci)* Prueba estructural del pipeline de release + receta just y CI
## [0.5.0] - 2026-11-13

### Documentation

- *(latest-tag-guard)* Cierra el change con doc de feature y specs

### Features

- *(ci)* Publicar latest solo en la release más alta

### Miscellaneous Tasks

- Permitir disparo manual de release-prepare (workflow_dispatch)
- Release v0.5.0
## [0.4.0] - 2026-11-13

### Documentation

- *(permiso-socket-daemon)* Cierra el change con doc de feature y specs

### Features

- *(deploy)* Group_add configurable por DOCKER_GID para el socket

### Miscellaneous Tasks

- Release v0.4.0
## [0.3.3] - 2026-11-13

### Miscellaneous Tasks

- Release v0.3.3
## [0.3.2] - 2026-11-13

### Dependencies

- *(ui)* Fuerza minimatch >=11.0.1 por GHSA-g3hv-75wg-m249

### Miscellaneous Tasks

- Release v0.3.2
## [0.3.1] - 2026-11-12

### Bug Fixes

- *(ui)* Aísla el formulario por fila y exige sesión en las rutas
- *(panel)* Cabeceras de seguridad y un único texto para el 404
- *(release)* Pasa KESTO_MASTER_KEY al smoke test de la imagen

### Documentation

- *(ui-panel)* Propuesta OpenSpec y plan 007 del panel web
- *(ui-panel)* Cierra el change con doc de feature y specs fusionadas
- *(despliegue-produccion)* Propuesta OpenSpec y plan 008
- *(despliegue-produccion)* Doc de la feature y spec al día
- *(despliegue-produccion)* Archiva el change y cierra el plan

### Features

- *(ui)* Andamiaje del panel React + Antd
- *(ui)* Servicios del panel — contrato, cliente, formato, SSE y sesión
- *(ui)* Layout, rutas y pantalla de sesión
- *(ui)* Dashboard y Tareas
- *(ui)* Histórico, Snapshots y Ajustes
- *(panel)* Sirve ui/dist desde Axum con fallback SPA
- *(deploy)* Dockerfile multi-stage y compose de producción

### Miscellaneous Tasks

- *(deploy)* Versiona .env.example pese a la regla .env.*
- Release v0.3.0
- Release v0.3.1
## [0.2.0] - 2026-11-11

### Bug Fixes

- *(api,auth)* Envuelve el rechazo del extractor y candadea la vigencia
- *(just)* Arregla las dos recetas rotas de openspec
- *(auth)* Tolera un desfase de reloj en el iat del ID token
- *(db)* Cierra los nueve hallazgos de la auditoría del cifrado
- *(db)* Cierra los hallazgos de la auditoría de las entidades
- *(api)* El rechazo del cuerpo sale por la envoltura y no publica la credencial
- *(api)* Los manejadores dejan traza de lo que ocurre, y nunca del cuerpo
- *(engine)* Cierra los dos hallazgos de la auditoria del transporte
- *(rustic)* Cierra los siete hallazgos de la auditoria del puente
- *(rustic)* [**breaking**] Rediseña el puente y lleva al contrato los dos fallos de archivado
- *(rustic)* Cierra los diez hallazgos de la auditoria del repositorio
- *(engine)* Cierra los seis hallazgos de la auditoria de la extraccion
- *(engine)* Cierra los dos hallazgos que bloqueaban el modulo 4
- *(engine)* Cierra la parada colgada y los seis hallazgos de la auditoria
- *(engine)* Espera a la boca del servidor antes de abrir el stream
- *(scheduler)* El tick real usa el job_id de Kesto y la puerta de parada cierra siempre

### Documentation

- Change proposal bootstrap-core
- Change proposal auth-capability
- *(auth)* Corrige la ruta que el comentario del 1.38 apuntaba mal
- *(plans)* Abre el plan 002, el de auth-capability
- *(auth)* Escribe el documento de la feature 002
- *(plan-002)* Tilda el PR #7 y pone las cifras en 93 tests
- *(openspec)* Abre el change db-schema con su spec y su plan
- *(plan-003)* El orden de entrega de los módulos es 1 → 3 → 2
- *(plan-003)* Tilda el PR #8, su CI y las referencias al change
- *(api-endpoints)* Declara el añadido al SRS y cierra la auditoría del módulo 1
- *(api-endpoints)* Cierra la contabilidad del módulo 2 y corrige una decisión del 1
- *(api-endpoints)* Cierra la contabilidad del módulo 3
- *(api-endpoints)* Cierra las fases 3 y 4 con la evidencia medida
- *(plan-004)* Tilda el PR #9, su CI y las referencias al change
- *(engine)* El change backup-engine, con 28 requisitos, 89 escenarios y su plan
- *(engine)* Lleva al contrato los hallazgos de la auditoria del archivado
- *(engine)* Declara el cierre del reparto en el enunciado del cierre ordenado
- *(engine)* Quita lo que tres textos prometian de mas
- *(engine)* El cierre del reparto llega al diseno y a la propuesta, y 78 tareas quedan tildadas
- *(engine)* Archiva backup-engine, fusiona sus specs y pone el estado al día
- *(scheduler)* El change proposal y el plan del reloj que faltaba
- *(scheduler)* La fase 0 medida enmienda D3 y la parada del requisito 6
- *(scheduler)* El plan y las tareas al día tras la fase 2
- *(scheduler)* El documento de la feature y el plan cerrado
- *(openspec)* Archiva el change scheduler y publica sus capacidades

### Features

- *(config,secrets,api-shell)* Arranque, configuración y envoltura HTTP
- *(error,auth)* La sesión como JWT firmado y el 401/502 del modelo de error
- *(api,auth)* El gate de sesión y la partición del router
- *(auth)* El descubrimiento del proveedor y la redirección de entrada
- *(auth)* El callback, el canje del codigo y la verificacion del ID token
- *(db)* Abre el pool de SQLite con WAL, claves foráneas y migraciones
- *(db)* Sobre v1:<nonce>:<cifrado> con HKDF-SHA256 y AES-256-GCM
- *(db)* Entidad y capa de acceso de repositories
- *(db)* Entidades y capa de acceso de targets, tareas y ejecuciones
- *(api)* Andamiaje del RED del módulo 1 y el change api-endpoints
- *(api)* Módulo 1 del change api-endpoints en verde
- *(api)* /repositories completo, con el listado, la actualización y el borrado
- *(api)* /targets completo, con la coherencia del tipo en el borde HTTP
- *(api)* /jobs completo, con la validación de referencias antes de escribir
- *(api)* /executions completo, con filtros, ventana acotada y orden estable
- *(docker)* El transporte de la API, modulo 1 del change backup-engine
- *(rustic)* El puente del volcado, primera mitad del modulo 2
- *(rustic)* El repositorio y la retencion, segunda mitad del modulo 2
- *(engine)* La extraccion, primera mitad del modulo 3
- *(db)* La guarda atomica del 409, en una sola sentencia
- *(engine)* El motor, la segunda mitad del módulo 3
- *(engine)* La capa HTTP del motor, la ultima pieza del change
- *(scheduler)* El reloj que faltaba — validación, planificación, reconciliación y disparo
- *(api)* El alta y la edición de una tarea validan su expresión cron

### Miscellaneous Tasks

- *(openspec)* Archiva bootstrap-core y cierra el plan 001
- *(openspec)* Archiva auth-capability y cierra el plan 002
- *(openspec)* Marca el módulo 1 de db-schema, 34 tareas y 6 de operador
- *(openspec)* Marca la fase 3 (REFACTOR) y la fase 4 (operador)
- *(openspec)* Archiva db-schema y cierra el plan 003
- *(openspec)* Archiva api-endpoints y cierra el plan 004
- *(engine)* Resuelve el arbol con bollard y rustic, y commitea el lock
- *(scheduler)* Las dos dependencias del reloj y su lock resuelto con red
- Release v0.2.0

### Testing

- *(auth)* Candadea los ataques del ID token y el registro del flujo
- *(test_support)* Captura el registro con un suscriptor global por hilo
- *(api)* Las propiedades del cable y la conservación del secreto en /targets
- *(api)* La partición del router sobre las quince rutas nuevas
- *(api)* El Debug del DTO del cable no publica la credencial
- *(engine)* Deja de competir con el trabajador al mirar el estado
- *(engine)* Deja de exigir que el nacimiento sea el primer evento
- *(arranque)* El planificador arranca detrás del motor y se para antes que él
## [0.1.0] - 2026-10-24

### Documentation

- Add README and MIT license
- Documentar el pipeline en AGENTS.md y GIT_FLOW.md
- Documentar las recetas del .justfile
- Reescribir el README con el estado real del proyecto

### Miscellaneous Tasks

- Bootstrap project base
- Prepare release tooling
- Add CI, release and container image pipelines
- *(ci)* Quitar la expresión no interpolada del nombre del job frontend
- Excluir los metadatos del repo del crate publicado
- Añadir .justfile con las recetas de desarrollo
- Añadir gf-merge al .justfile
- Release v0.1.0
