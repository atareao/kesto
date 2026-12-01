# Proposal — Versión del backend en /ajustes vía sesión autenticada

## Why

Issue #240. Desde SEC-21 (issue #168), `GET /api/v1/health` ya NO devuelve `version` ni `auth_mode` en `data` —lo exige el test `la_salud_no_debe_incluir_version_auth_mode` (`src/api/health.rs:134`)— para no filtrar la versión del software por un endpoint público. El panel quedó huérfano: `ui/src/pages/ajustes.tsx:294` pinta `salud.data.version`, que ya no llega, así que el campo «Versión» de /ajustes aparece **vacío** en producción (v0.21.0). No existe ningún otro canal con la versión: no hay `env!("CARGO_PKG_VERSION")` en `src/`. La spec viva de UI quedó obsoleta en el mismo punto (`openspec/specs/ui/spec.md:442` aún exige «la versión y el `auth_mode` que publica `GET /api/v1/health`»; el `auth_mode` ya lo deriva el panel de la sesión según `openspec/specs/auth/spec.md:464`).

## What Changes

- **`src/api/` (auth/session)**: la respuesta de `GET /api/v1/auth/session` añade `version` en `data` —el literal de `env!("CARGO_PKG_VERSION")`—, en ambos modos (OIDC y Disabled). Sin cookie sigue `401` y sin filtrar `version`. El contrato de `GET /api/v1/health` NO cambia.
- **`ui/` (Ajustes)**: `ui/src/pages/ajustes.tsx` lee `sesion.data.version` en lugar de `salud.data.version`; el tipo `Health` de TypeScript deja de declarar `version` y el tipo de sesión lo declara; se limpian los fixtures de tests que mockeaban `version` en la salud.
- **Tests**: RED en backend (sesión incluye `version`; sin cookie `401` sin filtrarla; guardia de `/health`) y en UI (Ajustes pinta la versión de la sesión).
- **Spec vivo**: delta MODIFIED en `specs/auth` (el requisito de `/session` incorpora `version`) y en `specs/ui` (Ajustes toma la versión de la sesión autenticada, NO de `/health`).

**BREAKING**: ninguno. Campo aditivo en una respuesta autenticada; el contrato público de `/health` no cambia.

## Capabilities

### Modified Capabilities

- `auth`: el requisito «`GET /api/v1/auth/session` contesta quién es el usuario» incorpora `data.version` como parte de la envoltura autenticada.
- `ui`: el requisito «Ajustes describe el despliegue y gestiona las fuentes y los destinos» pasa de leer la versión de `GET /api/v1/health` a leerla de la sesión autenticada, y fija que `/health` NO publica `version` ni `auth_mode`.

## Impact

- Código: `src/api/auth.rs` (respuesta de sesión), `ui/src/pages/ajustes.tsx`, `ui/src/services/api/types.ts`, tests de ambos lados.
- Compatibilidad: aditivo; ningún consumidor depende de la ausencia del campo.
- Seguridad: la versión solo es accesible con sesión válida (`401` sin cookie); `/health` permanece sin `version` ni `auth_mode`.
