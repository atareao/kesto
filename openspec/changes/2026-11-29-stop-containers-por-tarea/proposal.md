# Proposal — Parar contenedores por tarea desde el panel

## Why

Issue #226. Hoy la única forma de parar contenedores alrededor de una copia es la variable global `KESTO_STOP_CONTAINERS`, sin selector en el panel y sin distinción por tarea, lo que impide el caso real de parar `gitea` mientras se vuelca `gitea-db` y permite parar por error el contenedor que aloja la base de datos.

## What Changes

- Cada tarea pasa a tener su propio campo `stop_containers` (array de nombres de contenedores), editable desde el modal de tarea del panel.
- Nuevo mensaje IPC `ListarContenedores`: el motor entrega el catálogo de contenedores a la API; la API sigue sin ver el socket del daemon.
- El panel ofrece un multi-select con búsqueda de contenedores `running`, excluyendo el target de la tarea y los contenedores de infraestructura de Kesto.
- En ejecución se comprueba el estado real: solo se paran los contenedores que siguen vivos y solo esos se reinician; se conservan el rollback y el aviso no fatal existentes.
- Las copias con lista no vacía se serializan con un candado global.
- `KESTO_STOP_CONTAINERS` pasa a ser solo el valor inicial de las tareas ya existentes en la migración; las tareas nuevas se configuran en el panel.
- NO es un breaking change: las tareas sin campo siguen comportándose como hoy.

## Capabilities

### New Capabilities

- (ninguna)

### Modified Capabilities

- `engine`: la lista de paradas se decide por tarea, con exclusiones, comprobación de estado y serialización.
- `motor-ipc`: lista blanca de solicitudes ampliada con `ListarContenedores` y corrección del recuento de variantes.
- `api-resources`: alta y edición de tareas con `stop_containers` validado; nuevo listado de contenedores.
- `ui`: selector múltiple de contenedores en el formulario de tarea.

## Impact

- Código: `src/config.rs`, `src/api/jobs.rs`, `src/api/mod.rs`, `src/engine/ejecucion.rs`, `src/ipc/mensaje.rs`, `src/motor/servidor.rs`, `ui/src/...`.
- Datos: migración `0011_job_stop_containers.sql`, DTOs de tarea y tipos TypeScript.
- Especificaciones: deltas de `engine`, `motor-ipc`, `api-resources` y `ui`.
- Operación: en co1 la variable global está vacía, así que el despliegue no cambia el comportamiento actual.
