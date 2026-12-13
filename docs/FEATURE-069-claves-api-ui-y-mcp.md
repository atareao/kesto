# FEATURE-069 — Claves API en Ajustes y publicación de kesto-mcp

Issue: #278. Plan: `plans/PLAN-069.md`. Change: `openspec/changes/claves-api-ui-y-publicar-mcp/`.

## Qué es
Se añade en Ajustes una sección «Claves API» para gestionar tokens de API (backend ya existente en `src/api/tokens.rs`, spec `api-tokens`): listar, crear y revocar. El token en claro se muestra una sola vez al crearlo junto a un snippet de conexión MCP. Además `kesto-mcp` se publica en crates.io en cada release, versionado en sincronía con el workspace.

## Ficheros implicados
Lista: `ui/src/pages/ajustes.tsx` (tercera sección), `ui/src/components/SeccionClavesApi/SeccionClavesApi.tsx`, `ui/src/components/ModalDeClave/ModalDeClave.tsx`, `ui/src/api/claves.ts`, `ui/src/hooks/useClavesApi.ts`, `ui/src/hooks/claves.ts` (clave de query), `ui/src/services/api/types.ts` (tipos ClaveApi/AltaClaveApi/ClaveEmitida), tests `*.test.ts(x)` correspondientes. Backend (sin cambios, ya existía): `src/api/tokens.rs`, `src/auth/middleware.rs` (gate sesión). Publicación: `kesto-mcp/Cargo.toml`, `kesto-mcp/README.md`, `.vampus.yml`, `.github/workflows/release-prepare.yml`, `.github/workflows/release.yml`, `README.md` (raíz).

## Cómo funciona
- Alta: nombre obligatorio, scopes `read` (consultar) / `run` (consultar y lanzar copias; **ningún token restaura ni borra**), caducidad opcional RFC 3339. La respuesta 201 trae `token` en claro una sola vez; la UI lo muestra en un modal con aviso y con snippet MCP (opencode, `KESTO_URL`=`window.location.origin`, `KESTO_API_TOKEN`=token) y botones copiar. El token vive solo en estado React del modal; al cerrarlo se descarta (no localStorage, no caché de query).
- Listado: GET /api/v1/tokens (paginado) muestra nombre, scopes, creación, caducidad, último uso y estado (vigente/revocada/caducada). Nunca muestra el valor ni el hash.
- Revocación: DELETE /api/v1/tokens/{id} con confirmación; idempotente; surte efecto en la petición siguiente.
- Modo `disabled` (sin OIDC): las rutas de tokens no se montan (404). Ajustes detecta `sesion.modo === 'disabled'` y muestra un aviso informativo en vez de la tabla.
- MCP: `kesto-mcp` es el puente stdio/HTTP a la API (catálogo cerrado 9 herramientas). Se instala con `cargo install kesto-mcp` y se publica en cada release por `release.yml` (idempotente); vampus sincroniza la versión con la raíz.

## Variables/config
`KESTO_URL` (obligatoria para kesto-mcp), `KESTO_API_TOKEN` (token creado en esta UI). HTTP MCP: `KESTO_MCP_BIND_ADDRESS`, `KESTO_MCP_ALLOWED_HOSTS`. Ver `docs/ENTORNO.md` y `kesto-mcp/README.md`.

## Decisiones
- Sección en Ajustes (no ruta nueva) para no ampliar navegación.
- El token no se persiste; copiar es responsabilidad del operador en el momento del alta.
- Publicación de ambos crates (`kesto`, `kesto-mcp`) en cada release; versión sincronizada por vampus.
- Sin cambios en el contrato backend ni en el catálogo MCP.

## Follow-ups
- (ninguno bloqueante)