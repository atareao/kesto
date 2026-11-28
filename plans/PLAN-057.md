# PLAN-057 — El panel no detecta la sesión OIDC tras pulsar «Entrar»

- Issue: #214 (https://github.com/atareao/kesto/issues/214), asignado a `atareao`.
- Rama: `feature/panel-sesion-oidc`, creada desde `development`.
- Change OpenSpec: `openspec/changes/2026-11-28-panel-sesion-oidc/`.

## Objetivo

Corregir que, tras un callback OIDC correcto, el panel siga mostrando la portada y el usuario vuelva a pulsar «Entrar», porque la consulta de sesión del frontend está condicionada a `health.data.auth_mode`, un campo eliminado deliberadamente por SEC-21.

## Evidencia (diagnóstico previo)

- Bucle rojo: `/tmp/opencode/verificar-co1.sh` sobre la ventana `2026-11-28T19:44:10Z–19:44:40Z` → `N=6 C=6 A=0`, exit 1.
- Los 6 intentos reales hacen `GET /api/v1/auth/login` 302 → `GET /authorize` 303 → `GET /api/v1/auth/callback` 302 → `GET /` 304. No hay 5xx/429/403 de Kesto.
- No aparece ninguna llamada a `GET /api/v1/auth/session` tras el callback.
- Tanto el build desplegado (`index-2DTlO0LL.js`) como el actual (`index-_5lZL4xO.js`) habilitan esa consulta solo si `health.data.auth_mode === "oidc"` (`ui/src/services/session.ts`, `ui/src/pages/ajustes.tsx`).
- SEC-21 (`957e5fa`, issue #168) quitó `version` y `auth_mode` de `/api/v1/health` por fingerprinting. Los tests exigen que no estén (`src/api/health.rs`, `src/api/mod.rs`, `tests/arranque.rs`). NO restaurar el campo.
- El spec de SEC-21 prevé detectar el modo por comportamiento: `/api/v1/auth/session` → `401` en OIDC, `404` en Disabled (`openspec/changes/sec-20-21-19-ci-tags-health-pagination/specs/auth/spec.md`, `specs/deploy/spec.md`). El frontend no se actualizó en ese commit.
- Afecta a v0.18.0, v0.18.1 y v0.19.0.

## Alcance

1. `ui/src/services/session.ts`: dejar de depender de `health.data.auth_mode`; consultar `/api/v1/auth/session` siempre que se monte el panel; interpretar `200` como sesión activa, `401` como «sin sesión en modo OIDC», `404` como «modo Disabled sin sesión» y otros errores como error de consulta; derivar el modo de autenticación del resultado de esa consulta para los consumidores.
2. `ui/src/pages/ajustes.tsx`: usar el modo derivado en lugar de leer `auth_mode` de `/health`.
3. Tests de regresión colocados junto al módulo (`ui/src/services/session.test.ts`), con `fetch` simulado, cubriendo: 200, 401, 404, 500 y ausencia de dependencia de `/api/v1/health` para decidir la consulta.

## Fuera de alcance

- No modificar el backend ni `src/api/health.rs`.
- No restaurar `auth_mode` ni `version` en `/api/v1/health`.
- No modificar el change archivado de SEC-21.
- No desplegar en `co1` hasta que exista release publicada.

## Mapa arquitectónico

- `ui/src/services/session.ts` — estado de sesión y modo; punto de cambio principal.
- `ui/src/services/api/client.ts` — `RUTA_BASE='/api/v1'`, `credentials:'same-origin'` (sin cambios).
- `ui/src/pages/ajustes.tsx` — segundo consumidor de `auth_mode`.
- `src/api/mod.rs` — monta `/api/v1/auth/session` en la mitad autenticada; `401` en OIDC, `404` en Disabled (sin cambios).
- `src/api/health.rs` — responde `data: {}` (sin cambios).
- `openspec/specs/auth/spec.md` — contrato de detección por comportamiento.
- `plans/PLAN-057.md`, `openspec/changes/2026-11-28-panel-sesion-oidc/`, `docs/FEATURE-057-panel-sesion-oidc.md`.

## Tareas (TDD)

- [x] 1. RED: escribir los tests de `ui/src/services/session.test.ts` que exijan consultar `/api/v1/auth/session` sin leer `health.data.auth_mode`, y mapear 200/401/404/500; ejecutar `pnpm test` y confirmar que fallan por la lógica actual.
- [x] 2. GREEN: implementar el mínimo cambio en `ui/src/services/session.ts` y `ui/src/pages/ajustes.tsx`; ejecutar `pnpm test` y `npx tsc --noEmit` hasta que pasen.
- [x] 3. REFACTOR: `pnpm run lint`, reexecutar tests; simplificar sin cambiar comportamiento.
- [x] 4. Verificar que los tests de `src/api/health.rs` siguen exigiendo `data: {}` y que no se tocó el backend (`just check`).
- [x] 5. Escribir `docs/FEATURE-057-panel-sesion-oidc.md` con qué es, ficheros, funcionamiento y decisión de no restaurar `auth_mode`.
- [ ] 6. Commits con gitmoji (`✅ test` y `🐛 fix(panel)`), push y PR a `development`; checks completos (`just check-all` y `just ui-check`).
- [ ] 7. Tras el merge, preparar release y verificar en `co1` que tras el callback aparece `GET /api/v1/auth/session` y la UI entra; archivar el change y renombrar este plan a `plans/PLAN-057-COMPLETED.md`.

## Criterios de aceptación

- Con `fetch` simulado, la consulta de sesión se ejecuta aunque `/api/v1/health` no traiga `auth_mode`.
- `401` → sin sesión en modo OIDC; `404` → modo Disabled; `500` → error, sin falsos positivos de «sesión activa».
- `/api/v1/health` sigue sin `auth_mode` ni `version`; todos sus tests y los de arranque siguen en verde.
- Sin regresiones: `pnpm test`, `npx tsc --noEmit`, `pnpm run lint`, `just check`.
- El bucle de logs deja de dar `A=0` en un intento real con sesión válida.
