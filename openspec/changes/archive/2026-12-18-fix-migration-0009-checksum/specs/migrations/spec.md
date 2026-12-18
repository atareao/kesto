# Especificación: Migraciones — Fix checksum 0009 + nueva 0012

## ADDED Requirements

### Requirement: Migraciones publicadas son inmutables y la 0009 se restaura
The system MUST keep published migration `0009_api_tokens.sql` byte-identical to its original released content (checksum preserved). Any schema change to `api_tokens` MUST be delivered as a new migration.

#### Scenario: Existing deployment upgrades
- **WHEN** a database already applied original migration 0009 (3-scope CHECK)
- **THEN** the embedded migrator MUST accept migration 0009 without VersionMismatch and MUST apply migration 0012 to expand scopes to 7 values while preserving existing rows.


## Contratos

### Migración 0009 (revertida) — `migrations/0009_api_tokens.sql`

```sql
CREATE TABLE IF NOT EXISTS api_tokens (
    id TEXT PRIMARY KEY NOT NULL,            -- UUIDv4
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,         -- SHA-256 del valor en claro, en base64; nunca el valor
    scopes TEXT NOT NULL CHECK(scopes IN ('read', 'run', 'read,run')),
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at DATETIME,                     -- NULL: no caduca
    revoked_at DATETIME,                     -- NULL: en vigor
    last_used_at DATETIME                    -- NULL: no se ha usado todavía
);
```

### Migración 0012 (nueva) — `migrations/0012_api_tokens_create_scope.sql`

```sql
-- Amplía el CHECK de `scopes` para incluir el permiso `create` (issue #292).
-- SQLite no permite ALTER TABLE ... MODIFY CHECK: se reconstruye la tabla.
-- Patrón canónico (ver 0003_sqlite_target.sql): FKs apagadas en la conexión de migración.

CREATE TABLE api_tokens_nueva (
    id TEXT PRIMARY KEY NOT NULL,            -- UUIDv4
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,         -- SHA-256 del valor en claro, en base64; nunca el valor
    scopes TEXT NOT NULL CHECK(scopes IN ('read', 'run', 'create', 'read,run', 'read,create', 'run,create', 'read,run,create')),
    created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at DATETIME,                     -- NULL: no caduca
    revoked_at DATETIME,                     -- NULL: en vigor
    last_used_at DATETIME                    -- NULL: no se ha usado todavía
);

-- Copia columna a columna (orden explícito, no SELECT *)
INSERT INTO api_tokens_nueva
    (id, name, token_hash, scopes, created_at, expires_at, revoked_at, last_used_at)
    SELECT id, name, token_hash, scopes, created_at, expires_at, revoked_at, last_used_at
    FROM api_tokens;

DROP TABLE api_tokens;

ALTER TABLE api_tokens_nueva RENAME TO api_tokens;
```

## Escenarios (BDD)

### Escenario 1: Despliegue existente con migración 9 ya aplicada (el caso roto actual)

**Dado** una base de datos SQLite con migraciones 0001–0011 aplicadas (incluye 0009 original con CHECK de 3 valores)  
**Y** la tabla `_sqlx_migrations` registra el checksum de la 0009 original  
**Cuando** se arranca `kesto` con el código corregido (0009 revertida + 0012 nueva)  
**Entonces** el migrador `sqlx` verifica el checksum de la 0009 → **coincide** (contenido original restaurado)  
**Y** detecta la migración 0012 pendiente → la aplica  
**Y** la tabla `api_tokens` queda reconstruida con el CHECK de 7 valores  
**Y** todas las filas existentes se conservan (hashes, fechas, scopes originales válidos)  
**Y** el servidor arranca correctamente (HTTP 200 en `/api/v1/health`)

### Escenario 2: Instalación nueva (base de datos vacía)

**Dado** una base de datos SQLite vacía (sin tabla `_sqlx_migrations`)  
**Cuando** se arranca `kesto` con el código corregido  
**Entonces** el migrador aplica 0001–0012 en orden secuencial  
**Y** la tabla `api_tokens` se crea directamente con el CHECK de 7 valores (tras 0009 + 0012)  
**Y** el servidor arranca correctamente

### Escenario 3: Tokens con scopes originales siguen siendo válidos tras la migración

**Dado** un token existente con `scopes = 'read'` (o `'run'` o `'read,run'`) antes de la migración 0012  
**Cuando** se aplica la migración 0012  
**Entonces** la fila se copia tal cual a `api_tokens_nueva`  
**Y** el CHECK ampliado **acepta** los 3 valores originales (son subconjunto de los 7)  
**Y** el token sigue funcionando sin cambios

### Escenario 4: Nuevo scope `create` usable tras migración

**Dado** la migración 0012 aplicada  
**Cuando** se crea un token vía `POST /api/v1/tokens` con `scopes = 'create'` (o combinaciones)  
**Entonces** la inserción **éxito** (CHECK lo permite)  
**Y** el token puede usarse para endpoints que requieran scope `create`

## Tareas TDD

- [ ] **RED**: Test de integración que aplica migraciones 0001–0011 (simulado) y verifica que el arranque falla con VersionMismatch usando 0009 modificada.
- [ ] **RED**: Test que aplica 0009 original + 0012 y verifica que el CHECK final tiene 7 valores.
- [ ] **RED**: Test que verifica migración 0012 copia filas y conserva datos.
- [ ] **GREEN**: Revertir `0009_api_tokens.sql` al contenido original.
- [ ] **GREEN**: Crear `0012_api_tokens_create_scope.sql` con patrón de reconstrucción.
- [ ] **GREEN**: Verificar `cargo test --locked --workspace` pasa.
- [ ] **REFACTOR**: Ejecutar `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets -- -D warnings`.
- [ ] **ARCHIVE**: `openspec archive fix-migration-0009-checksum`.
