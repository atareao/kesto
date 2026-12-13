# Why
El operador necesita gestionar las claves API de forma segura y tener la capacidad de distribuir el servidor MCP como un binario instalable (`cargo install kesto-mcp`) para facilitar su uso en entornos de agentes de IA.

# What Changes
1. **UI:** Se añade la sección «Claves API» dentro de la pantalla de Ajustes (`ui/src/pages/ajustes.tsx`). Esta sección permite listar, crear, revocar y ver el token en claro (una sola vez) de las claves API.
2. **MCP:** El crate `kesto-mcp` se configura para publicarse en crates.io en cada release, sincronizando la versión con el workspace. Se crea `kesto-mcp/README.md` y se actualiza `.vampus.yml` y `release.yml` para incluir la publicación de `kesto-mcp`.

# Capabilities
- **Gestión de Claves API:** Listado (nombre, scopes, fechas, estado), Alta (nombre obligatorio, scopes ≥1 de read/run, caducidad opcional RFC 3339), Revocación (Popconfirm).
- **Seguridad:** El token en claro solo existe en el estado local del modal de éxito y NO se persiste (ni `localStorage`, ni caché de query).
- **Modo Disabled:** En modo sin sesión OIDC, la sección muestra un aviso informativo en lugar de un error crudo.
- **Publicación MCP:** `kesto-mcp` se publica en crates.io con la versión sincronizada del workspace.

# Impact
- **UI:** Modificación de `ui/src/pages/ajustes.tsx` (tercera sección), creación de tipos (`ui/src/services/api/types.ts`), cliente (`ui/src/api/claves.ts`), hook (`ui/src/hooks/useClavesApi.ts`), componentes (`SeccionClavesApi`, `ModalDeClave`) y tests (`ui/src/pages/ajustes.test.tsx`).
- **MCP:** Modificación de `kesto-mcp/Cargo.toml` (quitar `publish = false`), creación de `kesto-mcp/README.md`, actualización de `.vampus.yml` y `release.yml`.
- **Workflow:** Se requiere la verificación de `cargo publish --dry-run` para ambos crates y la sincronización de versiones.

# Reviewer Notes
- **Frontend:** `@react-reviewer` (verificar manejo de estado local del token y el aviso en modo disabled).
- **Backend:** `@rust-reviewer` (verificar que el contrato de tokens no cambia y que el modo disabled es un 404, no un error de aplicación).
