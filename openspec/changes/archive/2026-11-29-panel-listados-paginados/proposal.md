# Propuesta: panel-listados-paginados

## Issue
- #222: Panel en blanco al entrar: listados paginados vs arrays en el frontend

## Plan
- `plans/PLAN-058.md`

## Intención
Reparar el panel autenticado de Kesto, roto desde SEC-19: tres listados del API pasaron a una envoltura paginada y el frontend sigue tratando `data` como array, lo que provoca un `TypeError` que desmonta React y deja solo el fondo.

## Alcance
- Frontend: normalizar `GET /api/v1/jobs`, `/repositories` y `/targets` a arrays en la capa API; actualizar sus consumidores.
- Errores: una forma de datos inesperada SHALL producir un error visible, nunca una pantalla vacía.
- Backend: sin cambios funcionales; únicamente corregir un comentario que describe mal el contrato paginado.
- Tests: unitarios del normalizador y de integración del panel con la envoltura real.

## Impacto
- Restaura el acceso al panel con sesión iniciada en v0.19.0 y posteriores.
- No revierte la paginación de SEC-19 ni altera `/health`, sesión ni roles.
- Los listados `executions`, `snapshots` y `restorations` no se tocan: su contrato ya es compatible.

## Criterios de éxito
- Bucle headless `/tmp/opencode/verificar-crash-jobs.cjs` en verde con datos paginados y sin `pageerror`.
- `just check` y `just ui-check` en verde.
- Casos de array plano y de `items` vacío cubiertos por tests.

## Riesgos
- Consumidores con tipos `Job[]`/`Repository[]`/`Target[]` pueden seguir asumiendo un array si se omiten; se cubren todos los listados del mapa del plan.
- La paginación server-side completa queda como follow-up documentado; no se implementan controles de `next_page` en este change.
