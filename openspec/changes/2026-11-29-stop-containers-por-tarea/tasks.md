# Tasks

## 1. Migración y modelo de datos

- [x] 1.1 RED: escribir tests que exijan `stop_containers` en el DTO de alta/edición y en la entidad de tarea, y verificar que `cargo test --locked --workspace` falla solo por esos tests nuevos
- [x] 1.2 GREEN: crear `migrations/0011_job_stop_containers.sql` con la columna JSON validada y verificar que la suite de migraciones y `cargo check` pasan
- [x] 1.3 GREEN: mapear la columna a `Vec<String>` y migrar el valor de `KESTO_STOP_CONTAINERS` a las tareas existentes, y verificar con un test de migración que las tareas previas conservan su lista

## 2. IPC y catálogo de contenedores

- [x] 2.1 RED: escribir tests de framing, longitud máxima y comprobación de UID para la nueva variante `ListarContenedores`, y verificar que fallan antes de implementarla
- [x] 2.2 GREEN: añadir la variante al enum IPC, al motor y a la lista blanca corregida a ocho variantes, y verificar que los tests de IPC y `cargo test` pasan
- [x] 2.3 GREEN: publicar `GET /api/v1/containers` con la envoltura paginada de `data.items` usando el nuevo mensaje IPC, y verificar con tests de endpoint que la API no abre el socket del daemon

## 3. Validación de la tarea en el borde HTTP

- [x] 3.1 RED: escribir tests de alta/edición con lista vacía, válida, con el target, con infraestructura de Kesto y con el catálogo caído, y verificar que fallan antes de la validación
- [x] 3.2 GREEN: validar `stop_containers` contra el catálogo y las exclusiones en `src/api/jobs.rs`, y verificar que los tests devuelven `200`, `400` que nombra el campo y `503` según el caso

## 4. Motor de ejecución

- [x] 4.1 RED: escribir tests del engine para consumidor parado y reiniciado, target nunca parado, contenedor ya parado, fallo parcial con rollback, aviso no fatal y dos tareas serializadas, y verificar que fallan antes del cambio
- [x] 4.2 GREEN: leer la lista por tarea, comprobar el estado real, parar/reiniciar con guardia RAII y mantener el candado global, y verificar que todos los tests del engine y `cargo test --locked --workspace` pasan

## 5. Panel

- [x] 5.1 RED: escribir tests de componente con `@testing-library/react` para el multi-select con búsqueda, filtro de `running`, exclusión del target y de la infraestructura, y error del API visible, y verificar que `npx vitest run` falla solo por ellos
- [x] 5.2 GREEN: añadir el tipo `stop_containers`, el servicio del catálogo y el selector en `ModalDeTarea.tsx`, y verificar que `npx vitest run`, `npx tsc --noEmit` y `pnpm run lint` pasan

## 6. Integración, documentación y cierre

- [x] 6.1 REFACTOR: ejecutar `just check` y `just ui-check`, corregir avisos de clippy/ESLint y verificar ambos comandos en verde
- [ ] 6.2 Verificar E2E en co1: seleccionar `gitea` en la tarea `gitea-db`, dispararla y comprobar en SQLite `success` con `snapshot_id`, `gitea` parado durante el volcado y reiniciado después
- [ ] 6.3 Escribir `docs/FEATURE-060-stop-containers-por-tarea.md`, abrir PR a `development` con commits gitmoji, renombrar el plan a `plans/PLAN-060-COMPLETED.md` y actualizar `HANDOFF.md`, verificando que el PR y la documentación existen
