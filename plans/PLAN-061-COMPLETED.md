# PLAN-061 — Pestañas en el modal de Nueva/Editar tarea

- Issue: #232 (abierto, asignado a atareao). Relacionado: #226 (selector `stop_containers`).
- Change OpenSpec: `2026-11-29-tabs-modal-tarea` (propuesta pendiente de aprobación).
- Fecha: 2026-11-29.

## Objetivos

1. G1 — El modal muestra siempre `name` y `enabled` en la cabecera, fuera de las pestañas.
2. G2 — El resto de campos se reparte en tres pestañas: «Información general» (`target_id`, `repository_id`, `stop_containers`), «Cron» (`cron_expression`) y «Persistencia» (`keep_daily`, `keep_weekly`, `keep_monthly`).
3. G3 — Un único `Form` envuelve las pestañas: se conservan valores y errores al cambiar de pestaña, el payload es idéntico y un error en pestaña oculta activa esa pestaña.
4. G4 — Los 19 tests heredados del modal se adaptan sin perder escenarios, se añaden los nuevos y `vitest`, `tsc` y `lint` quedan verdes, con auditoría React APPROVE.
5. G5 — Cierre documental: `docs/FEATURE-061-pestanas-modal-tarea.md`, PR a `development`, archivado del change y renombrado del plan a `PLAN-061-COMPLETED.md`.

## Mapa arquitectónico

Solo frontend: `ModalDeTarea.tsx` pasa de un `Form` vertical apilado a un `Form` con cabecera y un `Tabs` de Antd con `items`. No hay cambios en Rust, migraciones, DTOs, endpoints ni servicios. Los tests buscan los campos por etiqueta, así que deben pulsar primero la pestaña correspondiente.

Ficheros a tocar: `ui/src/components/ModalDeTarea/ModalDeTarea.tsx`, `ui/src/components/ModalDeTarea/ModalDeTarea.test.tsx`, `ui/src/components/ModalDeTarea/ModalDeTarea.stopContainers.test.tsx`, specs `ui`, `docs/FEATURE-061-pestanas-modal-tarea.md` y este plan.

## Tareas

- T1 — Issue #232 y propuesta OpenSpec con delta de `ui`, diseño y tareas (verificación: `openspec validate --change 2026-11-29-tabs-modal-tarea`).
- T2 — RED: tests de las tres pestañas, cabecera y adaptación de los tests heredados (verificación: `npx vitest run` falla solo por los nuevos).
- T3 — GREEN: `Tabs` con `items` dentro del `Form`, pestaña por defecto y pie del modal visible (verificación: tests verdes).
- T4 — RED/GREEN: conservación de valores, payload idéntico, mapa campo a pestaña y activación de la pestaña con error local o del API (verificación: tests verdes).
- T5 — REFACTOR: navegación por teclado, `npx vitest run`, `npx tsc --noEmit`, `npx tsc -p tsconfig.test.json --noEmit` y `pnpm run lint` (verificación: todo en verde).
- T6 — Auditoría `@react-reviewer` y corrección de hallazgos con tests primero (verificación: APPROVE).
- T7 — Cierre: doc de feature, PR a `development`, archivar el change OpenSpec y renombrar este plan a `PLAN-061-COMPLETED.md`.

## Verificación final

- `openspec validate 2026-11-29-tabs-modal-tarea`.
- `npx vitest run`, `npx tsc --noEmit`, `npx tsc -p tsconfig.test.json --noEmit` y `pnpm run lint` en verde; `just ui-check` en verde.
- En tests: las tres pestañas, el payload sin cambios y los errores de `keep_daily` y `stop_containers` visibles al guardar desde otra pestaña.

## Rollback

Revertir los commits de la feature. No hay migraciones, cambios de API ni cambios de datos: el formulario vuelve a una sola columna sin consecuencias para las tareas ya guardadas.
