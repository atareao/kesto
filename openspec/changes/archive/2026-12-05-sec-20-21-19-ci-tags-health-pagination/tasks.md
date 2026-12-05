# Tasks — SEC-19 / SEC-20 / SEC-21 (TDD)

> Protocolo: RED → GREEN → REFACTOR por cada hallazgo. Nada de código antes de aprobar el spec.
> Checks previos a cada commit: `just check` (fmt + clippy + test sobre el workspace).

## SEC-19 — Paginación de listados (`targets`, `repositories`, `jobs`, `tokens`)

### RED
- [x] Test de contrato: `GET /api/v1/targets` sin parámetros devuelve wrapper `{items,total,limit,offset}` con `limit` = defecto.
- [x] Test: `GET /api/v1/repositories`, `/jobs`, `/tokens` devuelven el mismo wrapper con el mismo defecto.
- [x] Test: `limit`/`offset` explícitos recortan la ventana; `total` refleja el total real, no el tamaño de la página.
- [x] Test: `limit` por encima del máximo se rechaza con `400` (o se sanea según contrato del spec) — verificar escenario elegido.
- [x] Test: `limit=0`, `limit` negativo y `offset` negativo → `400` con mensaje que nombra el parámetro.
- [x] Test: `offset` mayor que `total` → `200` con `items` vacío y `total` correcto.
- [x] Test: página vacía (catálogo sin filas) → `200`, `items: []`, `total: 0`.
- [x] Ejecutar `cargo test --locked` → confirmar ROJO en los tests nuevos y VERDE en los legacy.

### GREEN
- [x] Introducir tipo/wrapper paginado común reutilizable por los cuatro endpoints.
- [x] Extraer y sanear `limit`/`offset` de la query con defecto y máximo.
- [x] Aplicar la ventana en la consulta/mapeo de los cuatro listados.
- [x] `cargo test --locked` → VERDE; `cargo check` sin errores.

### REFACTOR
- [x] Unificar la construcción del wrapper y la validación de parámetros (sin duplicar lógica).
- [x] Ajustar el panel UI para consumir el wrapper paginado.
- [x] `cargo clippy --workspace --all-targets -- -D warnings` y `cargo fmt --all -- --check` limpios.
- [x] Actualizar `docs/DEFINITION.md` §5 y el doc de feature con el nuevo contrato.

## SEC-20 — Acciones de CI fijadas a SHA

### RED
- [x] Añadir/ajustar una comprobación (test de `scripts/` o job de CI) que falle si algún `uses:` no apunta a un SHA de 40 hex.
- [x] Ejecutar la comprobación → ROJO contra los workflows actuales.

### GREEN
- [x] Resolver el SHA de commit de cada acción usada en `.github/workflows/*`.
- [x] Sustituir cada `@tag` por `@<sha40> # <tag>` en todos los workflows.
- [x] Comprobación → VERDE.

### REFACTOR
- [x] Documentar en `GIT_FLOW.md` el procedimiento de actualización de pins.
- [x] Verificar que el YAML sigue siendo válido y los jobs no cambian de comportamiento.

## SEC-21 — `/health` sin fuga de metadatos

### RED
- [x] Test: `GET /api/v1/health` público NO incluye `version`.
- [x] Test: `GET /api/v1/health` público NO incluye `auth_mode`.
- [x] Test: `GET /api/v1/health` sigue devolviendo `status` (y código `200` cuando está sano).
- [x] Ejecutar `cargo test --locked` → ROJO en los tests nuevos.

### GREEN
- [x] Recortar el payload del handler de health a `{status}`.
- [x] `cargo test --locked` → VERDE; `cargo check` limpio.

### REFACTOR
- [x] Revisar que ningún probe de compose/docs depende de `version`/`auth_mode`.
- [x] `cargo clippy` / `cargo fmt` limpios; actualizar docs de feature.

## Cierre
- [x] `just check` verde sobre el workspace.
- [x] `just check-all` verde (si aplica) antes de PR.
- [x] Crear `docs/FEATURE-NNN-<slug>.md` y archivar el change en `openspec/specs/`.

## Seguimiento v0.18.0 — Smoke test de release sin metadatos en `/health`

### RED
- [x] Añadir a `scripts/release-image-workflow.test.sh` una comprobación estructural: el smoke test no exige `.data.auth_mode`, verifica `.status == 200 and .data == {}` y exige `401` en `GET /api/v1/auth/session`.
- [x] Ejecutar `bash scripts/release-image-workflow.test.sh` → ROJO.

### GREEN
- [x] Actualizar el step "Smoke test the image" de `.github/workflows/release.yml` según `specs/deploy/spec.md`.
- [x] `bash scripts/release-image-workflow.test.sh` → VERDE.

### REFACTOR
- [x] `just check-all` en verde y specs canónicas sin contradecir el contrato de `/health`.
