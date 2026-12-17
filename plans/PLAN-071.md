# PLAN-071 - Scope `create` para tokens API (issue #283)

- **Issue**: #283 "Alta de repositorios, targets y jobs"
- **Estado**: COMPLETED
- **Fecha**: 2026-12-17

## Objetivo

Permitir que un token de API con scope `create` pueda dar de alta repositorios, targets y jobs (`POST /api/v1/repositories`, `/api/v1/targets`, `/api/v1/jobs`). Hoy solo una sesión (cookie) puede hacerlo.

## Decisiones de diseño

- `Scope::Create` (`"create"`) es un **superconjunto jerárquico**: `create ⊃ run ⊃ read`. Un token `create` puede leer y disparar trabajo, además de crear recursos.
- La clase de acceso nueva es `Acceso::Alta` en la lista blanca del middleware: `POST` sin cola sobre `repositories|targets|jobs`.
- `PUT/DELETE` de recursos, restauración y gestión de tokens (`/api/v1/tokens*`) siguen **vetados** para cualquier token (incluido `create`), por diseño.
- No se crea scope ortogonal; se mantiene el vocabulario cerrado.

## Cambios implementados

1. **Migración** `migrations/0009_api_tokens.sql`
   - CHECK de `scopes` ampliado para aceptar `create` y combinaciones: `read`, `run`, `create`, `read,run`, `read,create`, `run,create`, `read,run,create`.

2. **Entidad** `src/db/entities/api_token.rs`
   - Añadido `Scope::Create`.
   - `texto()` / `desde_texto()` soportan `"create"`.
   - `scopes_a_texto()` incluye `create` en orden canónico.
   - `tiene()` hace que `Create` satisfaga `Read|Run|Create`.

3. **Middleware** `src/auth/middleware.rs`
   - Nuevo `Acceso::Alta`.
   - `acceso_con_token()`: `POST /api/v1/{repositories,targets,jobs}` (sin cola) => `Alta`; resto sin cambios.
   - Match de autorización acepta `Alta` cuando `token.tiene(Scope::Create)`.
   - Doc actualizada.

4. **API tokens** `src/api/tokens.rs`
   - `scopes_del_cable()` acepta `"create"` y mensajes de error actualizados.

5. **Tests**
   - `src/db/migrate.rs`: checksum de migración 9 actualizado al nuevo contenido.
   - `src/auth/middleware.rs`: tabla de lista blanca actualizada + test `un_token_con_create_pued_de_alta`.

## Criterios de aceptación (issue)

- [x] Token con scope `create` puede `POST` en `/api/v1/repositories`, `/api/v1/targets` y `/api/v1/jobs` (no 403 por gate).
- [x] Token sin `create` (`read`/`run`) sigue recibiendo `403` en esas rutas.
- [x] Token sin `create` sigue pudiendo leer y disparar trabajo.
- [x] Ningún token puede emitir/revocar tokens ni restaurar (`403`).
- [x] Vocabulario del cable acepta `create`; valor desconocido sigue dando `400`.
- [x] Tests: gate con `Acceso::Alta` y alta de token con `create`.

## Verificación

- `cargo check` OK
- `cargo clippy --workspace --all-targets -- -D warnings` OK
- `cargo fmt --all -- --check` OK
- `cargo test` OK (suite completa en verde)

## Notas

- Cambio compatible hacia atrás: tokens existentes `read`/`run` no cambian de comportamiento.
- `PUT/DELETE` quedan fuera por decisión explícita (pendiente de discusión en issue si `create` debe cubrir edición/borrado).
