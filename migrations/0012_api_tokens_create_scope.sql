-- Amplía el CHECK de `scopes` para incluir el permiso `create` (issue #292).
-- SQLite no permite ALTER TABLE ... MODIFY CHECK: se reconstruye la tabla.
-- Patrón canónico (ver 0003_sqlite_target.sql): FKs apagadas en la conexión de migración.
-- `api_tokens` no tiene claves foráneas, pero se mantiene el patrón por consistencia.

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
