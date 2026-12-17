# Intención
Hacer visible y corregir la causa real del fallo determinista del E2E `copia_y_restauracion_de_sqlite_conserva_la_base` en CI (issue #289). Desde #285 (contenedor auxiliar efímero de SQLite) el job termina en `failed` con el motivo genérico «no se pudo hablar con el motor de contenedores: Motor: el motor de contenedores no está disponible». Hay dos defectos encadenados:

1. El arnés E2E lanza `kesto-motor` con `.env_clear()` y solo le reenvía cinco variables (`DOCKER_HOST`, `KESTO_MOTOR_SOCKET`, `KESTO_API_UID`, `KESTO_BACKUP_ROOT`, `RUST_LOG`); **`KESTO_SQLITE_IMAGE` no llega al proceso privilegiado**, aunque el motor la exige en tiempo de operación (`src/motor/servidor.rs:507`). CI la define a nivel de job (`.github/workflows/ci.yml:176`), pero un hijo con entorno vacío no la ve.
2. El error resultante, `crate::docker::Error::ImagenSqliteNoConfigurada` (`src/docker/mod.rs:517`), **no tiene rama explícita** en `fallo_de_docker` (`src/motor/servidor.rs:877-908`): cae en el catch-all `_ =>` y se publica como «el motor de contenedores no está disponible», enmascarando la causa y engañando al diagnóstico.

# Alcance
- El arnés E2E (`tests/e2e/arnes.rs`) reenvía `KESTO_SQLITE_IMAGE` al proceso `kesto-motor`. Si falta en el entorno del test, la batería falla al arrancar con un motivo que **nombra la variable**, siguiendo el patrón ya existente de `DOCKER_HOST` (`resolver_el_socket`).
- `fallo_de_docker` gana una rama explícita para `ImagenSqliteNoConfigurada` con un mensaje fijo que nombra la variable y **no interpola causa alguna** (el canal IPC no debe recibir texto del error subyacente).
- El catch-all `_ =>` registra la causa real con `tracing::error!` dentro del proceso motor (variante y causa), sin que ese texto cruce el canal IPC hacia la API.
- Re-ejecutar la batería E2E (local con podman y en CI) para confirmar que el escenario SQLite pasa y el resto sigue verde.

# Fuera de Alcance
- El flujo de respaldo/restauración SQLite de #285 en sí: funciona; lo que falta es entorno y diagnóstico.
- Esquema SSE, endpoints `/api/v1/*`, cifrado en reposo, sesiones OIDC.
- Rediseño general de `fallo_de_docker`: solo las ramas que haga falta para este fix.

# Impacto
- `tests/e2e/arnes.rs`: reenvío de `KESTO_SQLITE_IMAGE` al motor + resolución con mensaje claro si falta.
- `src/motor/servidor.rs`: rama explícita `ImagenSqliteNoConfigurada` + `tracing::error!` en el catch-all.
- `.github/workflows/ci.yml`: sin cambios (la variable ya se define a nivel de job).
- Tests: unitarios nuevos en `src/motor/servidor.rs` (rama del mensaje) y en el arnés (resolución de la variable).

# Escenarios (Given / When / Then)
- **E2E verde:** GIVEN la batería lanzada con `DOCKER_HOST` y `KESTO_SQLITE_IMAGE` presentes, WHEN corre `copia_y_restauracion_de_sqlite_conserva_la_base`, THEN el job de la tarea termina en `success` y las filas restauradas coinciden con las sembradas.
- **Variable ausente en el arnés:** GIVEN el entorno del test sin `KESTO_SQLITE_IMAGE`, WHEN arranca la batería, THEN falla con un motivo que nombra `KESTO_SQLITE_IMAGE`, no con «el motor de contenedores no está disponible».
- **Variable ausente en el motor:** GIVEN un motor sin `KESTO_SQLITE_IMAGE`, WHEN se intenta una operación sqlite, THEN la respuesta IPC nombra la variable y no incluye ruta de socket ni credencial alguna.
- **Contrato de no filtración:** GIVEN cualquier `crate::docker::Error`, WHEN `fallo_de_docker` lo traduce, THEN el mensaje no reenvía la ruta del socket ni fragmentos de URL con credenciales (el test existente `un_fallo_del_socket_no_publica_la_ruta_ni_la_credencial` sigue pasando).
- **Diagnóstico en el registro:** GIVEN un error que cae en el catch-all, WHEN el motor lo traduce, THEN `tracing::error!` deja la variante y la causa en el registro del motor (fichero de registro del arnés), sin modificar el mensaje del canal IPC.