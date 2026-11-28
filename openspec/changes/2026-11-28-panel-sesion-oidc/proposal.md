# Proposal — Panel: sesión OIDC desde `/api/v1/auth/session`

## Título

Detectar el modo y la sesión OIDC desde `/api/v1/auth/session` en lugar de `/health`

## Issue

#214

## INTENT

Corregir que el panel no detecta la sesión tras un callback OIDC válido porque condiciona la consulta a `health.data.auth_mode`, campo eliminado por SEC-21. Al haber desaparecido ese metadato de `/api/v1/health`, el panel no llega a consultar `/api/v1/auth/session` y muestra la interfaz como si no hubiera sesión, aunque el callback haya terminado correctamente. La detección del modo y de la sesión debe regirse por la respuesta del propio endpoint de sesión.

## SCOPE

- Cambiar `ui/src/services/session.ts` para que la decisión no dependa de `health.data.auth_mode`.
- Cambiar `ui/src/pages/ajustes.tsx` para usar la nueva detección.
- Añadir tests en `ui/src/services/session.test.ts` con `fetch` simulado (`200`, `401`, `404`, `500` y health sin metadatos).
- No tocar backend ni `/health`.

## IMPACT

- Solo frontend.
- Affected specs: `auth`.
- Issue: #214.
- No cambian los contratos HTTP: se consume `/api/v1/auth/session` tal como existe.
- No se restaura `auth_mode` ni `version` en `health`: es una decisión de seguridad (SEC-21) y `/health` permanece sin metadatos de autenticación.

## Criterios de aceptación (alto nivel)

- `200` de `/api/v1/auth/session` → sesión activa e interfaz autenticada.
- `401` → modo OIDC sin sesión, se muestra la opción de entrar.
- `404` → modo Disabled, sin exigir inicio de sesión.
- `500` → no se interpreta como sesión activa ni como Disabled; se expone el error.
- `GET /api/v1/health` con `data: {}` no altera la decisión.
