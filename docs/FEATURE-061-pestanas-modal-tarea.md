# FEATURE-061 — Pestañas en el modal de Nueva/Editar tarea

- Issue: **#232** (abierto, asignado a atareao). Relacionado con **#226** (selector `stop_containers`).
- Change OpenSpec: `2026-11-29-tabs-modal-tarea`.
- Fecha: 2026-11-29.

## Qué es

Nueva organización del formulario de alta/edición de tarea en un `Modal` con un único `Form` que envuelve tres pestañas (`Tabs` Antd 5):
1. **Información general**: `target_id`, `repository_id`, `stop_containers`.
2. **Cron**: `cron_expression` (GeneradorCron).
3. **Persistencia**: `keep_daily`, `keep_weekly`, `keep_monthly`.

El modal muestra siempre `name` y `enabled` fuera de las pestañas. El pie Guardar/Cancelar sigue visible. No se crean formularios por pestaña: los errores locales y del API activan la pestaña correspondiente; el payload enviado es idéntico al de una columna única.

## Ficheros implicados

- Backend: sin cambios (Rust ya verificado).
- Frontend:
  - `ui/src/components/ModalDeTarea/ModalDeTarea.tsx`
  - `ui/src/components/ModalDeTarea/ModalDeTarea.test.tsx`
  - `ui/src/components/ModalDeTarea/ModalDeTarea.pestanas.test.tsx` (nuevo)
  - `ui/src/hooks/useContenedores.ts`, `ui/src/hooks/claves.ts`, etc.

## Cómo funciona

1. Panel pide `GET /api/v1/containers`; la API no tiene el socket del daemon → se reenvía la nueva solicitud IPC `ListarContenedores` al proceso privilegiado `kesto-motor`, que consulta bollard y devuelve nombre, estado y etiquetas.
2. El modal ofrece multi-select con búsqueda para `stop_containers`, alimentado por el catálogo del motor.
3. En ejecución se comprueba de nuevo el estado de cada contenedor: solo parar/reiniciar los que siguen vivos; se conserva el rollback parcial y aviso no fatal si falla el reinicio tras una copia correcta.
4. La lista blanca IPC pasa de siete a ocho variantes (añadida `ListarContenedores` + `DetenerContenedor`); UID del par se comprueba antes de cualquier solicitud.

## Decisions

- Catálogo vía nueva variante IPC `ListarContenedores` → `GET /api/v1/containers` (API nunca ve el socket del daemon).
- Datos por tarea: migración `0011_job_stop_containers.sql`: columna `stop_containers TEXT NOT NULL DEFAULT '[]'` con `CHECK(json_valid(...))`, mapeada a `Vec<String>`. Valores guardados como nombres, no IDs.
- KESTO_STOP_CONTAINERS queda como valor inicial de tareas existentes; nuevas tareas configuradas en panel.
- Navegación a errores: mostrar error del API asociado al campo, incluso si falló en otra pestaña.
- Concurrencia: candado global para copias con listas no vacías (`CANDADO_DE_CONTENEDORES`), llave única.

## Testing

- Rust: framing y UID del nuevo mensaje IPC; validación de DTO (vacío, válido, target, infra, catálogo caído); engine (consumidor parado/reiniciado, target excluido, ya parado, fallo parcial con rollback, aviso no fatal, serialización).
- React: selector con búsqueda, filtro `running`, exclusión del target e infra, envío del array y mostrar de errores.
- Integración: `just check-all` verde; auditorías Rust y React APPROVE.

## Rollback

Revertir la migración 0011 y commits de la feature; la variable `KESTO_STOP_CONTAINERS` vuelve a ser la única fuente. Ningún volumen de BD se toca.
