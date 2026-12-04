# Proposal — KDF con sal persistida para KESTO_MASTER_KEY (Argon2id/scrypt)

Issue **#169**, follow-up del hallazgo **SEC-02 (#158)** parcialmente cerrado en el change `endurecimiento-arranque-auth` (`plans/PLAN-039.md`, `docs/FEATURE-039-endurecimiento-arranque-auth.md`).

## Why

El bloque de endurecimiento ya cierra lo que hacía **inútil** cualquier KDF: una credencial **vacía** o de menos de 32 caracteres impide el arranque, así que la clave derivada deja de ser determinista y públicamente calculable con una entrada conocida.

Pero la derivación sigue siendo **HKDF-SHA256** sobre `KESTO_MASTER_KEY`, con sal `None` y la etiqueta constante `kesto/secrets/v1`. HKDF es una función de derivación **rápida**, no una KDF de contraseñas: con una clave maestra de 32 caracteres pero **recordable** (una frase, una palabra con sufijo), la clave de cifrado en reposo sigue siendo forzable por fuerza bruta si alguien obtiene el `.db`. Argon2id o scrypt con sal persistida subirían el coste por intento varios órdenes de magnitud.

## What Changes

### 1. Nuevo formato de sobre `v2:` con Argon2id

- El sobre actual `v1:<nonce>:<cifrado>` usa una clave derivada por HKDF-SHA256 (rápida, sin sal).
- Se introduce un **sobre `v2:`** que usa **Argon2id** con:
  - **Sal aleatoria por valor** (16 bytes), **persistida dentro del sobre**.
  - Parámetros de coste configurables en código (m, t, p) —no por variable de entorno—.
  - La etiqueta de dominio de separación: `kesto/secrets/v2`.
  - Formato: `v2:<sal_base64>:<nonce_base64>:<cifrado_base64>`

### 2. Conviviencia de `v1:` y `v2:` (lectura dual)

- `Clave::descifrar` **lee ambos formatos**: si el prefijo es `v1`, usa HKDF con `ETIQUETA`; si es `v2`, deriva con Argon2id y la sal del sobre, luego descifra con AES-256-GCM.
- `Clave::cifrar` **solo escribe `v2:`** —las nuevas altas y actualizaciones usan el formato nuevo.
- Los secretos `v1:` existentes se **re-cifran a `v2:` en la primera escritura** (update) tras el cambio. No hay migración masiva al arranque: la migración es **perezosa**, por escritura.

### 3. Derivación Argon2id con sal persistida

- Nueva función `derivar_argon2id(maestra: &SecretString, sal: &[u8; 16]) -> Zeroizing<[u8; 32]>`.
- Parámetros recomendados (OWASP 2024, ajustados a entorno servidor):
  - `m = 19456` (19 MiB memoria)
  - `t = 2` (2 iteraciones)
  - `p = 1` (paralelismo 1)
- La sal se genera con `OsRng` (16 bytes) al cifrar y va **dentro del sobre**.
- Argon2id no toma etiqueta `info`: el dominio de separación se logra con la sal única por valor y con el AAD constante `V2_AAD: &[u8] = b"kesto/secrets/v2"` del AEAD (ver punto 4). No hay constante `ARGON2ID_ETIQUETA`.

### 4. AAD (Associated Data) para atar el sobre a su propósito

- El diseño actual **no usa AAD** en AES-GCM (ver `src/db/crypto.rs:20-29`): un sobre copiado de una columna a otra se autentica.
- Con el cambio a `v2:`, se **añade AAD** = `kesto/secrets/v2` (la etiqueta) al cifrado AEAD. Esto **ata el sobre a su dominio** y evita que un `v2:` copiado a la columna de tokens (que usa `kesto/api-tokens/v1`) valide.
- Los sobres `v1:` **siguen sin AAD** (compatibilidad). Solo `v2:` lo usa.

### 5. Rotación de `KESTO_MASTER_KEY` documentada

- La rotación **sigue siendo** una operación con plan: deja ilegibles los secretos ya guardados.
- Con la KDF nueva, el procedimiento cambia: hay que **re-cifrar todos los secretos** con la nueva maestra (o mantener la vieja para leer `v1:`/`v2:` y escribir con la nueva).
- Se documenta en `docs/ENTORNO.md` y `docs/ARQUITECTURA.md`.

### 6. Los listados dejan de descifrar

- `GET /api/v1/repositories` y `GET /api/v1/targets` descifraban **todas** las filas **antes** de paginar. Con Argon2id eso es O(filas totales) derivaciones de 19 MiB por cada carga del panel, en un worker de Tokio y sin límite de tasa fuera del login.
- Se añade un camino de listado que **no descifra**: los booleanos `has_secret_access_key`, `has_passphrase` y `has_db_password` se calculan en SQL (`COALESCE(columna, '') <> ''`) y el JSON, el `total` y la paginación no cambian.
- `listar()` —el que sí descifra— se queda para quien necesita el claro: la comprobación de salud de los repositorios, el alta, la edición y el detalle.

## Non-goals

- NO se migra masivamente al arranque: la migración es perezosa (por escritura).
- NO se cambia la KDF de los tokens API (`kesto/api-tokens/v1` sigue siendo HKDF-SHA256). Los tokens ya rotan por TTL y re-emisión.
- NO se añade `associated data` a las columnas (atarlas a fila/columna exige `aad` por parámetro y invalidaría filas escritas). El AAD del punto 4 es solo la etiqueta de dominio.
- NO se hace configurable los parámetros de Argon2id por variable de entorno: son constantes en el código.

## Capabilities

### Modified Capabilities

- `secrets`: la derivación de la clave de cifrado pasa de HKDF-SHA256 a Argon2id con sal persistida; el sobre `v1:` convive con `v2:` en lectura; `cifrar` escribe `v2:`; y los listados de repositorios y targets dejan de descifrar —los booleanos `has_*` se calculan en SQL—.

### New Capabilities

_(ninguna)_
