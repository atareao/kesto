# Tasks — diagnostico-motor-e2e

## FASE A — Especificación
- [x] A1 Change proposal creada y validada (`openspec validate diagnostico-motor-e2e`).
- [x] A2 Approbación del usuario («Aprobado, continuar con TDD»).

## FASE B — RED (TDD)
- [x] B1 Test de la rama `ImagenSqliteNoConfigurada` en `fallo_de_docker` (falla antes del fix).
- [x] B2 Tests de `resolver_imagen_sqlite` en el arnés (ausente, vacía, espacios, válida).

## FASE C — GREEN
- [x] C1 Rama explícita `ImagenSqliteNoConfigurada` + catch-all con `tracing::error!` redactado (`76d8bf5`).
- [x] C2 Auditoría `@rust-reviewer`: APROBADO; observación O1 sin cablear.
- [x] C3 Cableado de `resolver_imagen_sqlite` al `Command` del motor + redacción de `SocketInexistente` (`94e0a61`).

## FASE D — Diagnóstico final y causa raíz del escenario
- [x] D1 E2E local con motor recompilado: mensaje específico visible («KESTO_SQLITE_IMAGE no está configurada» → tras el cableado, catch-all).
- [x] D2 Captura persistente del registro del motor vía `KESTO_MOTOR_BIN` wrapper: causa real `MontajeImplicadoNoEncontrado`.
- [x] D3 Escenario `alpine_con_sqlite` con montaje del host en `/datos` (bind rw) + imagen auxiliar con `sqlite3` + cierre de huecos de `94e0a61` (eprintln duplicado; test de redacción con `capturar_log`) (`68454db`).

## FASE E — Cierre
- [x] E1 E2E local verde del escenario SQLite (O4): `1 passed` verificado por el director del proyecto (91 s, podman).
- [x] E2 Commit de artefactos, push, PR a `development`, CI verde (run 50062159653: success en los cinco jobs).
- [x] E3 Evidencia y cierre del issue #289; `docs/FEATURE-072-diagnostico-motor-e2e.md`; renombrar plan a `PLAN-072-COMPLETED.md`; `openspec archive diagnostico-motor-e2e`.