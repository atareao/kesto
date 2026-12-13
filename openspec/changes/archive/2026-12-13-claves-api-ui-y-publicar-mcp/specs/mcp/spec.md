## ADDED Requirements
### Requirement: El servidor MCP se publica en crates.io con cada release
El archivo kesto-mcp/Cargo.toml SHALL tener la publicación habilitada y la versión SHALL sincronizarse con la raíz a través de .vampus.yml (reemplazando el nuevo) y debe incluirse en release-prepare.yml. Se creará un nuevo kesto-mcp/README.md detallando la instalación (cargo install kesto-mcp) y la configuración de clientes. El job publish en release.yml SHALL ejecutar cargo publish -p kesto-mcp de forma idempotente, verificando previamente la API de crates.io. La verificación SHALL realizarse con cargo publish --dry-run en ambos crates.

#### Scenario: Publicación automática en cada release
GIVEN se ha realizado un bump de versión en la raíz
WHEN se ejecuta el job publish en release.yml
THEN kesto-mcp se publica automáticamente en crates.io

#### Scenario: Sincronización de versiones raíz/kesto-mcp
GIVEN se ha actualizado la versión raíz
WHEN se ejecuta el proceso de vampus
THEN la versión de kesto-mcp se sincroniza automáticamente con la raíz

#### Scenario: Idempotencia de publicación
GIVEN la versión de kesto-mcp ya existe en crates.io
WHEN se ejecuta el job publish
THEN la publicación se salta sin generar un error