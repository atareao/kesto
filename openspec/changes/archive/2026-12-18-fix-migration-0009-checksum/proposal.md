# Propuesta de cambio: Fix migración 0009 checksum (Issue #292)

## Intención

Corregir el `sqlx::migrate!()` **VersionMismatch** que impide el arranque de `kesto v0.28.0/v0.28.1` sobre cualquier base de datos que ya tuviera aplicada la migración `0009_api_tokens.sql` original (checksum registrado en `_sqlx_migrations`).

El PR #283 modificó **en sitio** `migrations/0009_api_tokens.sql` (amplió el `CHECK` de `scopes` de 3 a 7 valores) en lugar de añadir una migración nueva. `sqlx` compara el checksum del fichero embebido contra el almacenado en BD y falla al no coincidir.

## Alcance

**Ficheros afectados:**
1. `migrations/0009_api_tokens.sql` — **revertir** al contenido original (CHECK con 3 valores: `read`, `run`, `read,run`).
2. `migrations/0012_api_tokens_create_scope.sql` — **nueva** migración que reconstruye la tabla `api_tokens` con el `CHECK` ampliado (7 valores incluyendo `create`).

**Módulos tocados:** solo capa de migraciones SQLite (`sqlx::migrate!()`). Ningún código Rust/TS cambia.

## Impacto

- **Despliegues existentes (BD con migración 9 aplicada):** el revert + nueva migración restaura el checksum original → el arranque vuelve a funcionar → la migración 12 se aplica automáticamente y amplía el `CHECK` sin pérdida de datos.
- **Instalaciones nuevas (BD vacía):** aplican 0009 (original) + 0012 (nueva) en orden → misma estructura final.
- **Sin corrupción de datos:** la tabla `api_tokens` se reconstruye copiando filas (patrón `0003_sqlite_target.sql`), los hashes/fechas se conservan.
- **Regla operativa fijada:** migraciones publicadas son **inmutables**; todo cambio de esquema va en migración nueva.

## Riesgos

- La reconstrucción de tabla requiere `PRAGMA foreign_keys=OFF` en la conexión de migración (ya lo hace `db::migrate::aplicar`). `api_tokens` no tiene FKs, pero se mantiene el patrón por consistencia.
- Si hubiera una migración 0010/0011 que dependiera de `api_tokens` (no es el caso), el orden importaría. Aquí 0010/0011 son independientes.
