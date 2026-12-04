# FEATURE-066 — KDF con sal persistida para KESTO_MASTER_KEY (#169)
- **Issue:** #169 (follow-up de SEC-02 / #158, de la auditoría de seguridad **#156**). **Change OpenSpec:** `kdf-persisted-salt`. **Plan:** `plans/PLAN-066.md`.
- **Tipo:** producto (solo backend Rust + docs + specs). **No** toca el panel ni la API pública.
- **Compatible hacia atrás:** los sobres `v1:` se siguen leyendo; `cifrar` escribe siempre `v2:`, así que la migración es perezosa por escritura.

## Qué es

La funcionalidad implementada sustituye el uso de HKDF-SHA256 por Argon2id en el proceso de cifrado en reposo de los tres secretos del §3 (`repositories.secret_access_key`, `repositories.passphrase`, `backup_targets.db_password`). Esto se logra mediante la persistencia de una sal aleatoria por valor dentro del sobre cifrado, evolucionando el formato de tres a cuatro partes (`v1:` a `v2:`).

## Causa / motivo

PLAN-039 cerró SEC-02 exigiendo 32 caracteres mínimos en `KESTO_MASTER_KEY`, lo que impide la clave vacía que derivaba una clave AES-256 determinista y públicamente calculable. Pero HKDF-SHA256 sigue siendo **barata**: si cae el fichero `.db`, una frase recordable de 32+ caracteres es forzable a un coste ínfimo por candidato. Argon2id con sal por valor sube ese coste varios órdenes de magnitud y hace que cada fila cifrada cueste lo suyo al atacante, no solo una vez.

## Ficheros implicados

Los cambios se concentran en:
- `src/db/crypto.rs`: Implementación de constantes Argon2id (`ARGON2ID_MEM_COST`, etc.), definición del prefijo `PREFIJO_V2` y del AAD `V2_AAD`, reescritura de `Clave::cifrar` a `v2:`, y métodos privados `descifrar_v1` y `descifrar_v2` bajo un despachador `descifrar`.
- `src/secret.rs`: Implementación de `impl zeroize::Zeroize for SecretString` para garantizar la eliminación de la clave maestra en memoria al finalizar su uso.
- `Cargo.toml` y `Cargo.lock`: `argon2 = "0.6.0"` como dependencia directa. **Es nueva**: en `HEAD` no estaba en el árbol y añade cuatro crates (`argon2`, `blake2`, `password-hash`, `phc`). El diseño original del change partía de que `rustic_core` la arrastraba; no era cierto, y la implementación acabó en la generación 0.6, no en la 0.5.
- `docs/ARQUITECTURA.md`, `docs/ENTORNO.md`, `AGENTS.md`, `docs/ESTADO.md`: Actualización de la documentación con el formato `v2:` y el procedimiento de rotación.
- `src/db/entities/repository.rs`, `src/db/entities/target.rs`: `RepositorioListado` / `TargetListado`, `SQL_LISTAR_RESUMEN` y `listar_resumen()`, que calculan `has_secret_access_key`, `has_passphrase` y `has_db_password` en SQL sin traer los sobres. `listar()` y `desde_fila` no cambian.
- `src/api/repositories.rs`, `src/api/targets.rs`: los dos `listado` usan el camino de resumen; los DTO se construyen desde él con el **mismo** JSON y la misma paginación. Tests de regresión con un sobre corrupto.
- `src/db/crypto.rs` (pruebas): `parametros_efectivos()` deriva con m=64 KiB y t=1 bajo `#[cfg(test)]`. Los parámetros de producción quedan atados por `los_parametros_de_produccion_son_los_documentados` y por el vector known-answer, que se deriva con ellos.
- `openspec/changes/kdf-persisted-salt/`: Documentación completa del cambio (proposal, design, tasks y delta de spec).

## Cómo funciona

La alta o actualización de un secreto genera una sal de 16 bytes con `OsRng`, deriva la clave de 32 bytes con Argon2id(maestra, sal), genera un nonce de 12 bytes con `OsRng`, y cifra con AES-256-GCM usando `Payload { msg, aad: V2_AAD }`. El sobre se compone como `v2:sal:nonce:cifrado` en base64 estándar. La lectura se realiza mediante `descifrar`, que inspecciona el prefijo; en `v2:` decodifica sal y nonce, re-deriva la clave con la sal del sobre y descifra con el mismo AAD. La migración es perezosa por escritura: el primer `UPDATE` de un secreto lo re-cifra a `v2:`. Un prefijo desconocido, longitudes incorrectas, o fallos de autenticación resultan en errores tipados, nunca en un `SecretString` vacío.

## Cómo verificar

```sh
cargo test -p kesto db::crypto::tests # 31 tests
just check # fmt + clippy -D warnings + cargo test --locked
just check-all # CI completo local (fmt + clippy + tests + typecheck + lint)
```

## Decisiones

1. **Argon2id y no scrypt/bcrypt/PBKDF2**: es el ganador del PHC 2015 y la recomendación de OWASP y NIST, y en Rust lo implementa el crate `argon2` de RustCrypto, mantenido y auditado. Es una dependencia **nueva**: `Cargo.lock` crece con cuatro crates (`argon2 0.6.0`, `blake2`, `password-hash` y `phc`). Se acepta porque el coste es pequeño y acotado frente a la alternativa de escribir la KDF a mano o quedarse con HKDF, que es precisamente lo que esta feature corrige.
2. **Sal persistida en el sobre, no derivada**: Una sal derivada de la maestra no aporta seguridad frente a la fuerza bruta; el objetivo es que cada valor cifrado tenga su propio coste computacional.
3. **Formato `v2:` con lectura dual, no migración masiva**: El despacho por prefijo permite que la migración ocurra sola, fila a fila, en el primer `UPDATE`, evitando la necesidad de una migración global que podría fallar a medias.
4. **AAD solo en `v2:`**: Añadir AAD a `v1:` rompería la lectura de los sobres ya escritos; el AAD es una mejora de dominio de separación del formato nuevo.
5. **Parámetros fijos en código, no por entorno**: Configurar KDF por entorno degrada la seguridad sin tocar el código; los parámetros son constantes para garantizar la seguridad y la consistencia.
6. **m=19 MiB, t=2, p=1**: Este es el mínimo recomendado por OWASP para Argon2id que equilibra un coste de derivación en decenas de ms con el arranque rápido del servicio.
7. **La maestra se guarda en `Zeroizing<SecretString>`**: Dado que la KDF con sal por valor exige la maestra en cada operación, la clave debe residir en memoria redactada y borrarse al caer.

8. **Las pruebas no pagan el coste de producción**: con 19 MiB y ~13 ms por derivación, el arnés tardaba minutos y un cerrojo global serializaba todos los módulos —medido: 33,89 s con 16 hilos frente a 34,51 s con uno—. Bajo `#[cfg(test)]` se deriva con m=64 KiB y t=1; el contrato no se pierde porque un test fija los parámetros reales uno a uno y el vector known-answer se deriva con ellos.

## Incompatibilidades (nota de actualización)

1. **Formato de sobre:** El formato cambia de `v1:<nonce b64>:<cifrado b64>` (3 partes) a `v2:<sal b64>:<nonce b64>:<cifrado b64>` (4 partes). El formato `v1:` es solo lectura y se mantiene para compatibilidad.
2. **Rotación de clave:** Rotar `KESTO_MASTER_KEY` deja ilegibles los secretos ya guardados (`v1:` y `v2:`), ya que la clave derivada es dependiente de la maestra. La rotación requiere un proceso de re-cifrado manual de todos los secretos.

## Follow-ups

1. **Rotación de clave:** La rotación sigue siendo una operación con plan; Argon2id sube el coste de fuerza bruta, pero no sustituye a una maestra de entropía alta. El procedimiento de rotación está documentado en `docs/ENTORNO.md`.
2. **Coste por operación:** Argon2id cuesta ~19 MiB y decenas de ms por derivación. Los listados ya **no** descifran —los booleanos `has_*` se calculan en SQL, sin tocar los sobres—, pero las rutas que sí necesitan el claro (alta, edición, detalle, `POST /jobs`, restauración) derivan de forma **síncrona** dentro de métodos async y bloquean el worker de Tokio unos 50 ms por alta. Es aceptable con el tráfico previsto; si el panel crece, hay que envolver la KDF en `spawn_blocking` con un semáforo que acote la memoria concurrente.
3. **El descifrado de una fila con la maestra equivocada falla con `NoAutentica`**, no con un error que nombre la rotación. Es lo correcto —el AEAD no distingue «clave equivocada» de «dato manipulado», y no debe hacerlo—, pero el operador necesita el runbook de `docs/ENTORNO.md` para no confundirlo con corrupción de la base.