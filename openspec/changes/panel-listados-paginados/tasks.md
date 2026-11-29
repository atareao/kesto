# Tareas — panel-listados-paginados

- [x] 1. RED: tests del normalizador en `ui/src/services/api/envelope.test.ts` (array, `items`, vacío, forma inválida).
- [x] 2. RED: test de integración con `/jobs`, `/repositories`, `/targets` paginados; verificar que el panel no queda vacío y que no hay `pageerror`.
- [x] 3. GREEN: normalizador en `ui/src/services/api/envelope.ts` y uso en `ui/src/api/{tareas,repositorios,targets}.ts`.
- [x] 4. GREEN: ajustar consumidores (TarjetasDeResumen, SaludDeRepositorios, TablaDeTareasEnCurso, useEspacioEnS3, páginas dashboard/tareas/historico/snapshots/restauraciones/ajustes).
- [x] 5. REFACTOR: corregir comentario de `src/api/jobs.rs:461-463`; sin cambios de contrato.
- [x] 6. Docs: `docs/FEATURE-058-panel-listados-paginados.md` y casillas del plan.
- [x] 7. Verificación final: `just check`, `just ui-check`, bucle headless, PR a `development`.
