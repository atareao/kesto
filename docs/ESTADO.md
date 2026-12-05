# Estado del repositorio y qué es Kesto

> Extracto **literal** del `AGENTS.md` de Kesto (poda v2, 2026-10-31). Aquí vive la narrativa de estado y la descripción del producto; el `AGENTS.md` conserva la fuente de verdad y el puntero a este documento.

## Estado del repositorio (2026-11-17)

Repositorio público en `github.com/atareao/kesto` con la base cerrada: ramas `main` (producción) y `development` (integración), pipeline de GitHub Actions en verde, `GIT_FLOW.md`, `openspec/` (con `config.yaml`, las **quince** especificaciones fusionadas en `specs/` —`api-resources`, `api-shell`, `arnes-de-pruebas`, `auth`, `config`, `db`, `deploy`, `engine`, `extraction`, `repository`, `restauracion`, `scheduler`, `secrets`, `ui` y `verificacion-e2e`, con `openspec validate --all --strict` en verde— y **27 changes archivados** en `changes/archive/`), `.justfile` y los directorios `plans/` y `docs/`, con **`PLAN-001-COMPLETED.md` a `PLAN-027-COMPLETED.md`, todos completados**, y **`docs/FEATURE-001` a `docs/FEATURE-027`**, con el hueco intencionado de la `017` —el plan 017 fueron follow-ups de la FEATURE-016, no una feature nueva—. Los veintisiete changes están **implementados y verificados**: el arranque y la configuración desde el entorno con la redacción de secretos y la envoltura JSON única, la sesión en cookie `HttpOnly` con el flujo OIDC contra un proveedor externo y su modo de desarrollo sin capa, el esquema del §3 por migraciones embebidas con el cifrado en reposo de los tres secretos, la superficie completa de `/api/v1/*` (los tres recursos con sus cinco rutas, las ejecuciones con sus filtros y el stream SSE global), el motor de copia —`src/docker` para la extracción por la API de contenedores, `src/rustic` para los repositorios y la retención sobre S3 y `src/engine` para la cola por repositorio, el trabajador secuencial y el hub de eventos—, el planificador cron, la restauración de snapshots hacia contenedores y directorios, la batería e2e contra un S3 y un motor de contenedores reales y el panel `ui/` en React con Antd, junto al `Dockerfile` y el despliegue de producción. De `src/` existen `api`, `auth`, `db`, `docker`, `engine`, `rustic` y `scheduler`, más los módulos de nivel superior `config`, `secret`, `error`, `state` y `panel` y el directorio de apoyo `test_support/`; ojo con `src/auth/`: es un módulo propio que **no** está en el §7, porque se separa el HTTP (`src/api/auth.rs`) del flujo, la sesión y el *gate*. La última release publicada es la **v0.12.0**, con la feature de **salud por repositorio** (`docs/FEATURE-027-salud-por-repositorio.md`), y el estado se cierra con `openspec validate --all --strict` en verde.


## Qué es Kesto

Orquestador ligero de backups dentro de un contenedor: extrae dumps de MariaDB/PostgreSQL (vía `docker exec` en el contenedor de la base de datos) y directorios del host, los mete en repositorios Rustic sobre S3 y aplica retención. Panel web React + Ant Design con progreso en vivo por SSE.

- Backend: Axum 0.7+, SQLite vía `sqlx` (WAL + migraciones embebidas), `bollard` (API Docker por socket UNIX), `tokio-cron-scheduler`, `rustic_core` + `rustic_backend`.
- Frontend (en `ui/`): React + TypeScript (el SRS dice 18+, el entorno usa 19 en repos nuevos) + Antd v5 + TanStack Query + `EventSource`.

## 2026-11-26 — Migración chrono→time (#185) completada
- Commit `02a742f` en `feature/chrono-migration`; `just check` y `just check-all` en verde.
- `chrono`/`chrono-tz` dejaron de ser dependencias directas; `chrono-tz`, `croner` y `tokio-cron-scheduler` desaparecieron del grafo.
- `chrono` queda solo vía FTP inherente a `rustic_backend 0.7.0`; RUSTSEC-2026-0543 documentada, 0555 eliminada.
- Pendiente: PR a `development`; cierre de issue #185; archivado OpenSpec.

## 2026-12-04 — KDF con sal persistida: Argon2id (#169) implementado
- `src/db/crypto.rs`: sobre `v2:<sal>:<nonce>:<cifrado>` con **Argon2id** (m=19456 KiB, t=2, p=1, salida 32 bytes, versión 0x13) y sal de 16 bytes aleatoria por valor; AAD `kesto/secrets/v2`. `cifrar` escribe siempre `v2:`; `descifrar` despacha por prefijo y sigue leyendo `v1:` (HKDF-SHA256, sin AAD). Migración perezosa por escritura.
- `Cargo.toml` y `Cargo.lock`: `argon2 = "0.6.0"` como dependencia **nueva** —en `HEAD` no estaba—, que añade `blake2`, `password-hash` y `phc`.
- Los listados de `repositories` y `targets` dejan de descifrar: los booleanos `has_*` se calculan en SQL, porque Argon2id convertía cada carga del panel en O(filas) derivaciones de 19 MiB.
- `db::crypto::tests` en verde (31 tests), con vector known-answer de Argon2id verificado de forma independiente con el CLI `argon2`. Las pruebas derivan con parámetros baratos (m=64 KiB, t=1) para no pagar 19 MiB por derivación; los de producción los fijan un test y el vector.
- Pendiente: PR a `development`; cierre de #169; archivado del change `kdf-persisted-salt`.

## 2026-12-05 — Alerta Dependabot #4 (rsa 0.9.10) aceptada y en seguimiento (#260)
- Release **v0.23.4** publicado (GitHub Release, crates.io, imagen multi-arch). `main` == `development`; ramas Dependabot huérfanas de los PR cerrados #254/#257/#259 eliminadas (local y remoto).
- Única alerta de Dependabot abierta: **#4** (`rsa 0.9.10`, severidad media, RUSTSEC-2023-0071). Es una dependencia **transitiva**: `rustic_backend 0.8.0 → opendal 0.59.5 → reqsign-azure-storage 3.3.0 → rsa ^0.9.2`. `jsonwebtoken 12.0.0` ya usa `rsa 0.10.0` en su rama.
- Sin fix upstream disponible: el parche (`rsa 0.10`) solo existe en `reqsign 4.0.0`, que opendal aún no adopta (`opendal-core 0.59.5` fija `reqsign-core ^3.2.0`). No se puede desactivar por features: la feature `opendal` de `rustic_backend` habilita los servicios Azure (`services-azblob`, `services-azdls`, `services-azfile`) y `rsa` en `reqsign-azure-storage` **no** es opcional.
- Riesgo **aceptado en `deny.toml`** (entrada `RUSTSEC-2023-0071` en `[advisories].ignore`): el Marvin Attack es de **descifrado** PKCS#1 v1.5 con clave privada y Kesto solo **verifica firmas RS256 con la clave pública** (`src/auth/oidc.rs`); nunca descifra ciphertext controlado por el atacante.
- Decisión: la alerta #4 se mantiene **abierta a propósito** hasta que opendal suba a reqsign 4.x (o mueva rsa a ≥ 0.10). Se retirará la entrada de `deny.toml` en el mismo PR del bump. Seguimiento: **issue #260**.

## 2026-12-05 — El `endpoint` resuelve el nombre en el borde (#182)
- `POST` y `PUT /api/v1/repositories` resuelven el nombre del `endpoint` y juzgan **todas** sus direcciones con las mismas reglas que una dirección literal: loopback (salvo permiso), enlace local, metadatos y no especificada. Un nombre que resuelve a `169.254.169.254` o a `127.0.0.1` ya no pasa.
- La resolución se acota con `tokio::time::timeout` (3 s) y un nombre que no resuelve **no** se rechaza: no hay dirección que juzgar y un corte de DNS no bloquea una edición.
- El resolvedor entra por `AppState` (`Arc<dyn Resolutor>`): producción usa `lookup_host`, las pruebas un resolvedor falso. La suite deja de consultar el DNS del sistema.
- `rustic::endpoint` sube a 24 pruebas y `api::repositories` a 35; `just check` en verde con 1047.
- **Limitación declarada:** la dirección de la conexión no se fija; el DNS rebinding se sigue en **#263**.

