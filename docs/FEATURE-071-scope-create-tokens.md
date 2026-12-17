# FEATURE-071 — Scope `create` para tokens API

## Qué es

Permite que un token de API con scope `create` dé de alta repositorios, targets y jobs vía API (`POST /api/v1/repositories`, `/api/v1/targets`, `/api/v1/jobs`), sin necesidad de sesión de navegador. Cierra el issue #283.

## Comportamiento

- Nuevo scope `create` en el vocabulario cerrado (`read`, `run`, `create`).
- Jerarquía: `create ⊃ run ⊃ read` (un token `create` puede leer y disparar trabajo).
- La lista blanca del middleware clasifica `POST` sin cola sobre `repositories|targets|jobs` como `Acceso::Alta`, que exige `Scope::Create`.
- `read`/`run` siguen recibiendo `403` en esas rutas.
- Gestión de tokens (`/api/v1/tokens*`), restauración, `PUT` y `DELETE` siguen vetados para cualquier token.

## Ficheros implicados

- `migrations/0009_api_tokens.sql` — CHECK de `scopes` ampliado.
- `src/db/entities/api_token.rs` — enum `Scope`, `texto/desde_texto/scopes_a_texto/tiene`.
- `src/auth/middleware.rs` — `Acceso::Alta`, `acceso_con_token()`, gate y tests.
- `src/api/tokens.rs` — validación de scopes del cable.
- `src/db/migrate.rs` — checksum de migración 9.

## Cómo usar

Al crear un token (`POST /api/v1/tokens`), incluir `"create"` en `scopes`:

```json
{ "name": "provisioner", "scopes": ["create"] }
```

El token puede entonces hacer `POST` a `/api/v1/repositories`, `/api/v1/targets` y `/api/v1/jobs`.

## Decisiones / follow-ups

- `create` no habilita `PUT/DELETE` ni restauración ni gestión de tokens (decisión explícita; ver issue #283).
- Si se necesita editar/borrar recursos por token, requiere nuevo scope/decisión aparte.
