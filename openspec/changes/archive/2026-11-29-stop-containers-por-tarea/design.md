# Design — parar contenedores por tarea desde el panel

## Context

`KESTO_STOP_CONTAINERS` es hoy una lista global leída por API y motor, sin UI, que para y reinicia contenedores alrededor de la copia. La API no tiene el socket del daemon: todas las operaciones pasan por el IPC (`src/ipc/mensaje.rs`). El panel no tiene selector de contenedores y la spec `motor-ipc` está desactualizada: dice seis variantes cuando la implementación ya tiene siete (`DetenerContenedor`).

## Decisions

1. **Catálogo por IPC.** Nueva variante `ListarContenedores` sin argumentos; devuelve nombre, estado y etiquetas de todos los contenedores. La API publica `GET /api/v1/containers` con la misma envoltura paginada que los demás listados (`data.items`); el panel usa `listaDe<T>`. La API sigue sin montar el socket del daemon.
2. **Datos por tarea.** Migración `0011_job_stop_containers.sql`: columna `stop_containers TEXT NOT NULL DEFAULT '[]'` en `backup_jobs` con `CHECK(json_valid(...))`, mapeada a `Vec<String>` en los DTO. Los nombres se guardan, no IDs, igual que la variable actual.
3. **Compatibilidad.** La migración copia el valor de `KESTO_STOP_CONTAINERS` a las tareas existentes; las nuevas tareas lo reciben vacío. La variable queda como valor inicial, no como fuente permanente.
4. **Exclusiones duras.** El target de la tarea y `kesto`/`kesto-motor`/`kesto-ipc-init`. Se comprueban en el borde HTTP y otra vez en el motor antes de parar.
5. **Estado real.** El selector solo ofrece `running`; en ejecución se consulta el estado de nuevo y solo se paran —y luego se reinician— los que siguen vivos. Se conservan el rollback parcial y el aviso no fatal si el reinicio falla.
6. **Concurrencia.** Se mantiene el `CANDADO_DE_CONTENEDORES` global para tareas con lista no vacía. Es una llave única: las copias que no paran nada siguen en paralelo.
7. **Sin RBAC nuevo.** Cualquier usuario con sesión puede ver el catálogo y elegir contenedores, salvo las exclusiones anteriores. Se acepta que el catálogo expone nombres y estados al panel autenticado.

## Testing

- Rust: framing y UID del nuevo mensaje IPC; validación de DTO (vacío, válido, target, infra, catálogo caído); engine (consumidor parado/reiniciado, target excluido, ya parado, rollback, aviso, serialización).
- React: selector con búsqueda, filtro de `running`, exclusión del target e infra, envío del array y muestra de errores.
- Integración: `just check` y `just ui-check`, más un disparo manual en co1 con `gitea`/`gitea-db`.

## Open questions

Ninguna. Las decisiones de autorización, concurrencia y estado previo fueron acordadas con el usuario antes de redactar el proposal.
