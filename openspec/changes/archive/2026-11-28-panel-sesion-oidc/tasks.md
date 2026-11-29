# Tasks — 2026-11-28-panel-sesion-oidc

## RED

- [x] Escribir tests en `ui/src/services/session.test.ts` con `fetch` simulado para `200`, `401`, `404` y `500` de `/api/v1/auth/session`, y un caso en que `/api/v1/health` responde `data: {}`.
- [x] Ejecutar `npx vitest run` y confirmar que los tests nuevos fallan por la dependencia actual de `health.data.auth_mode`, mientras los existentes siguen en verde.

## GREEN

- [x] Implementación mínima en `ui/src/services/session.ts`: decidir el modo y la sesión desde la respuesta de `/api/v1/auth/session` (`200` / `401` / `404` / `500`), sin leer `health.data.auth_mode`.
- [x] Implementación mínima en `ui/src/pages/ajustes.tsx`: usar la nueva detección para mostrar la interfaz autenticada, la opción de entrar o la ausencia de exigencia de login en modo Disabled, y exponer el error en `500`.
- [x] Ejecutar `npx vitest run` y `npx tsc --noEmit`; confirmar todo en verde y sin errores de tipos.

## REFACTOR

- [x] Limpiar tipos y estructura sin cambiar el comportamiento.
- [x] Ejecutar `pnpm run lint` y `npx tsc --noEmit`, y volver a `npx vitest run`.

## Verificación

- [x] Verificar que los tests de `health` siguen sin cambios y en verde (`cargo test` del workspace según `just check`, y tests de `ui/`), confirmando que `src/api/health.rs` no se ha tocado.

## Cierre

- [x] Crear `docs/FEATURE-<NNN>-panel-sesion-oidc.md` con qué es, ficheros implicados, cómo funciona, decisiones y follow-ups.
- [x] Crear PR a `development` desde `feature/panel-sesion-oidc` con conventional commit + gitmoji, y pasar `just check` / `just check-all` en CI.
- [x] Desplegar y verificar el flujo en `co1`: tras el callback OIDC el panel muestra la sesión activa.
- [x] Archivar el change con `openspec archive 2026-11-28-panel-sesion-oidc`.
- [x] Renombrar el plan a `plans/PLAN-<NNN>-COMPLETED.md` con `git mv`.
