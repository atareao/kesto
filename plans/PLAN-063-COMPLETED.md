# Plan 063 — Versión del backend en /ajustes vía sesión autenticada

> Issue: #240 — https://github.com/atareao/kesto/issues/240
> Change OpenSpec: `openspec/changes/2026-12-01-version-sesion-ajustes/`
> Estado: en curso — fase SDD (proposal pendiente de aprobación del usuario)

## Objetivo
Que la pantalla de Ajustes vuelva a mostrar la versión del backend. Desde SEC-21 (issue #168), `GET /api/v1/health` ya NO publica `version` ni `auth_mode` (test `la_salud_no_debe_incluir_version_auth_mode`, `src/api/health.rs:134`) y el panel quedó huérfano: `ui/src/pages/ajustes.tsx:294` pinta `salud.data.version`, que ya no llega. La solución respeta SEC-21: la versión viaja por el canal autenticado `GET /api/v1/auth/session` en `data.version`.

## Alcance
- Backend: respuesta de `GET /api/v1/auth/session` añade `version` (`env!("CARGO_PKG_VERSION")`) en ambos modos (OIDC y Disabled). Sin cookie: `401` y sin filtrar `version`. `/health` NO cambia.
- Frontend: `ui/src/pages/ajustes.tsx` lee `sesion.data.version`; `ui/src/services/api/types.ts` quita `version` de `Health` y la añade a la sesión; limpiar fixtures de tests que mockeaban `version` en salud.
- Specs: delta MODIFIED en `specs/auth` (requisito de `/session`) y `specs/ui` (requisito «Ajustes describe el despliegue…», línea 442, que quedó obsoleto).

## Tareas TDD (RED → GREEN → REFACTOR)
1. RED backend: sesión con cookie incluye `data.version` (valor = `CARGO_PKG_VERSION`) en router OIDC y router desarrollo.
2. RED backend: sin cookie sigue `401` y `data` sin `version`.
3. Guardia: `la_salud_no_debe_incluir_version_auth_mode` sigue pasando (regresión).
4. RED UI: `ajustes.test.tsx` pinta la `version` que da la sesión (mock de `useSesion`), no la de `useSalud`.
5. GREEN backend: añadir `version: env!("CARGO_PKG_VERSION")` a la construcción de la respuesta de sesión.
6. GREEN UI: cambiar `ajustes.tsx`, tipos TS y fixtures.
7. REFACTOR: `just check` completo; en `ui/`: `pnpm run lint` → `npx tsc --noEmit` → `pnpm test`.
8. Cierre: `openspec archive 2026-12-01-version-sesion-ajustes`, renombrar este plan a `PLAN-063-COMPLETED.md` (`git mv`), crear `docs/FEATURE-063-version-en-ajustes.md`.

## Criterios de aceptación
- Sin sesión: la versión NO es accesible por ningún endpoint público (`/health` sigue sin ella; `/session` responde 401).
- Con sesión: `/ajustes` muestra la versión de `Cargo.toml` (la del binario que sirve la petición).
- `just check` y el panel de UI en verde.

## Referencias
- `docs/DEFINITION.md` §5 (endpoints), `docs/ARQUITECTURA.md` (SEC-21), `openspec/specs/auth/spec.md:278`, `openspec/specs/ui/spec.md:442`.
