# auth — delta

## ADDED Requirements

### Requirement: Detección del modo de autenticación en el panel
El panel SHALL determinar el modo de autenticación mediante el resultado de `GET /api/v1/auth/session`, sin leer `auth_mode` de `GET /api/v1/health`.

#### Scenario: Sesión activa
- WHEN el panel recibe `200` de `/api/v1/auth/session`
- THEN considera la sesión activa y muestra la interfaz autenticada.

#### Scenario: Modo OIDC sin sesión
- WHEN el panel recibe `401` de `/api/v1/auth/session`
- THEN considera que no hay sesión en modo OIDC y muestra la opción de entrar.

#### Scenario: Modo Disabled
- WHEN el panel recibe `404` de `/api/v1/auth/session`
- THEN considera el modo de autenticación desactivado y no exige inicio de sesión.

#### Scenario: Health sin metadatos
- WHEN `GET /api/v1/health` responde con `data: {}`
- THEN el panel continua consultando `/api/v1/auth/session` y no depende de `data.auth_mode` para decidirlo.

#### Scenario: Error del servidor
- WHEN el panel recibe `500` de `/api/v1/auth/session`
- THEN no interpreta la respuesta como sesión activa ni como modo Disabled, y expone el error.

Este requirement sustituye la dependencia previa de `ui/src/services/session.ts` y `ui/src/pages/ajustes.tsx` de `health.data.auth_mode`; `src/api/health.rs` permanece sin cambios.
