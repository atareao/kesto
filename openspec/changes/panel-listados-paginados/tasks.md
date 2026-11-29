# Tareas — panel-listados-paginados

- [ ] 1. RED: tests del normalizador en `ui/src/services/api/envelope.test.ts` (array, `items`, vacío, forma inválida).
- [ ] 2. RED: test de integración con `/jobs`, `/repositories`, `/targets` paginados; verificar que el panel no queda vacío y que no hay `pageerror`.
- [ ] 3. GREEN: normalizador en `ui/src/services/api/envelope.ts` y uso en `ui/src/api/{tareas,repositorios,targets}.ts`.
- [ ] 4. GREEN: ajustar consumidores (TarjetasDeResumen, SaludDeRepositorios, TablaDeTareasEnCurso, useEspacioEnS3, páginas dashboard/tareas/historico/snapshots/restauraciones/ajustes).
- [ ] 5. REFACTOR: corregir comentario de `src/api/jobs.rs:461-463`; sin cambios de contrato.
- [ ] 6. Docs: `docs/FEATURE-058-panel-listados-paginados.md` y casillas del plan.
- [ ] 7. Verificación final: `just check`, `just ui-check`, bucle headless, PR a `development`.
