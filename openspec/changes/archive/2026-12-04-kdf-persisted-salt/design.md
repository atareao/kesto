# Design — KDF con sal persistida (Argon2id)

Decisiones técnicas, alternativas descartadas y detalles de implementación para `openspec/changes/kdf-persisted-salt/`.

## 1. Elección de KDF: Argon2id vs scrypt

| Criterio | Argon2id | scrypt |
|---|---|---|
| Resistencia a GPU/ASIC | **Mejor** (memoria-dura + data-dependent) | Buena (memoria-dura) |
| Disponibilidad en RustCrypto | `argon2` crate (0.6.x), `hybrid-array` gen | `scrypt` crate (0.12.x), `generic-array` gen |
| Ya en árbol de dependencias | **No** | **No** |
| Parámetros estándar | m, t, p (memoria, tiempo, paralelismo) | N, r, p (CPU/memoria, block size, paralelismo) |
| Salida | Clave de longitud arbitraria | Clave de longitud arbitraria |

**Decisión: Argon2id.**

Razones:
1. Es el ganador del *Password Hashing Competition* (2015) y el recomendado por OWASP, NIST, etc.
2. **Es una dependencia nueva.** En `HEAD` `Cargo.lock` no contenía `argon2`, y `cargo tree -i argon2` solo muestra `kesto → argon2`. Añadirla incorpora cuatro crates: `argon2` 0.6.0, `blake2`, `password-hash` y `phc`. Es un coste pequeño y auditado, aceptable frente a escribir la KDF a mano.
3. La generación `hybrid-array` (`argon2` 0.6) **ya convive** con la `generic-array` (`aes-gcm` 0.10, `hkdf` 0.12) en este workspace: lo documenta `Cargo.toml:206-221` y el workspace compila sin forks adicionales.
4. `scrypt` **no** está en el árbol tampoco (ver la tabla), así que ninguna de las dos opciones sale gratis; entre dos dependencias nuevas, Argon2id es la mejor técnicamente.

## 2. Parámetros Argon2id (constantes en código)

```rust
const ARGON2ID_MEM_COST: u32 = 19456;   // 19 MiB (19456 KiB)
const ARGON2ID_TIME_COST: u32 = 2;      // 2 pasadas
const ARGON2ID_PARALLELISM: u32 = 1;    // 1 hilo
const ARGON2ID_SALT_LEN: usize = 16;    // bytes
const ARGON2ID_OUTPUT_LEN: usize = 32;  // bytes (AES-256 key)
const ARGON2ID_VERSION: argon2::Version = argon2::Version::V0x13;
```

Justificación:
- **m=19456** (19 MiB): OWASP recomienda ≥ 15 MiB para 2024. 19 MiB cabe holgado en cualquier servidor y sube el coste GPU ~1000× vs HKDF.
- **t=2**: Dos pasadas sobre la memoria. Con m=19 MiB, ~38 MiB de acceso de memoria por derivación. Latencia ~40-60 ms en CPU moderna (objetivo: 50-100 ms).
- **p=1**: Paralelismo 1. Kesto deriva la clave **una vez al arranque** (y en tests). No hay beneficio en paralelizar una sola derivación; p=1 evita contención de memoria.
- **Sal 16 bytes**: Estándar Argon2 (mínimo 8, recomendado 16). Aleatoria por valor (`OsRng`).
- **Versión 0x13**: La actual (Argon2 v1.3).

## 3. Formato del sobre `v2:`

```
v2:<sal_base64>:<nonce_base64>:<cifrado_base64>
```

- `sal_base64`: 16 bytes → 24 chars base64 estándar.
- `nonce_base64`: 12 bytes → 16 chars base64 estándar (AES-GCM).
- `cifrado_base64`: texto cifrado + tag (16 bytes) → variable.

Ejemplo: `v2:Kq5fG7jK9mN2pQ8r:AAAAAAAAAAAAAAAAAAAAAA==:B5fG7jK9mN2pQ8rTuvWxYz==`

## 4. Derivación con Argon2id

```rust
fn derivar_argon2id(maestra: &SecretString, sal: &[u8; 16]) -> [u8; 32] {
    let params = argon2::Params::new(ARGON2ID_MEM_COST, ARGON2ID_TIME_COST, ARGON2ID_PARALLELISM, Some(ARGON2ID_OUTPUT_LEN))
        .expect("parámetros Argon2id válidos");
    let mut output = [0u8; ARGON2ID_OUTPUT_LEN];
    argon2::Argon2::new(ARGON2ID_VERSION, argon2::Algorithm::Argon2id, params)
        .hash_password_into(maestra.expose().as_bytes(), sal, &mut output)
        .expect("Argon2id no falla con parámetros válidos y sal correcta");
    output
}
```

**Nota:** `hash_password_into` no falla con parámetros válidos. El `expect` es invariante de código, no rama de error.

## 5. AAD en AES-GCM para `v2:`

El AAD (Additional Authenticated Data) ata el sobre a su dominio de separación:

```rust
const V2_AAD: &[u8] = b"kesto/secrets/v2";
```

Al cifrar `v2:`:
```rust
cifrador.encrypt(nonce, Payload { msg: claro.as_bytes(), aad: V2_AAD })
```

Al descifrar `v2:`:
```rust
cifrador.decrypt(nonce, Payload { msg: cifrado.as_ref(), aad: V2_AAD })
```

Los sobres `v1:` **no usan AAD** (compatibilidad total).

## 6. Conviviencia `v1:` / `v2:` en `Clave::descifrar`

```rust
pub fn descifrar(&self, almacenado: &str) -> Result<SecretString, ErrorDeCifrado> {
    if almacenado.starts_with("v1:") {
        self.descifrar_v1(almacenado)
    } else if almacenado.starts_with("v2:") {
        self.descifrar_v2(almacenado)
    } else {
        Err(ErrorDeCifrado::PrefijoDesconocido)
    }
}
```

- `descifrar_v1`: lógica actual (HKDF + AES-GCM sin AAD).
- `descifrar_v2`: parsea sal, deriva con Argon2id, AES-GCM **con AAD**.

## 7. Migración perezosa (por escritura)

- `Clave::cifrar` **siempre escribe `v2:`**.
- Cuando se actualiza un repositorio o target, su secreto se re-cifra a `v2:`.
- Los secretos `v1:` que nunca se tocan siguen legibles (lectura dual).
- No hay comando de migración masiva ni job al arranque.

## 8. Rotación de `KESTO_MASTER_KEY` con la KDF nueva

La rotación **sigue siendo** una operación con plan (non-goal: clave de datos envuelta). Pero el procedimiento cambia:

1. **Con la clave vieja**: la app lee `v1:` y `v2:` (deriva Argon2id con sal del sobre).
2. **Con la clave nueva**: la app deriva una clave Argon2id **distinta** para la misma sal → los `v2:` existentes **no se descifran**.
3. **Procedimiento documentado**:
   - Opción A (re-cifrado en caliente): mantener la clave vieja en una variable auxiliar, leer todo con la vieja, escribir con la nueva (script externo o endpoint admin futuro).
   - Opción B (cutover): parar, cambiar `KESTO_MASTER_KEY`, **re-cifrar manualmente** los secretos en la base (SQL `UPDATE` con la app parada), arrancar.
   - Opción C (dual-key): no soportado (añadiría un segundo sistema de claves).

Se documenta en `docs/ENTORNO.md` y `docs/ARQUITECTURA.md`.

## 9. Dependencias

- **`argon2` 0.6.x**: dependencia nueva, declarada en `[dependencies]`. Añade `blake2`, `password-hash` y `phc` al grafo.
- No se añade ningún crate nuevo al grafo.

## 10. Tests a añadir

1. **Known-answer test** Argon2id: vector de prueba RFC 9106 (o calculado aparte) para fijar parámetros, sal y salida.
2. **Round-trip `v2:`**: cifrar → descifrar devuelve el original.
3. **Sal única por valor**: dos cifrados del mismo secreto dan sal y nonce distintos.
4. **Lectura dual**: `v1:` escrito con clave vieja se lee con clave nueva (HKDF no cambia); `v2:` escrito con clave vieja **no** se lee con clave nueva (Argon2id cambia).
5. **AAD rechaza cruce**: un `v2:` copiado a columna de tokens (diferente AAD) falla al descifrar.
6. **Prefijo desconocido**: `v3:` devuelve `PrefijoDesconocido`.
7. **Nonce/sal longitud equivocada**: errores tipados.
8. **Registro no filtra**: `RUST_LOG=trace` no publica maestra, sal, clave derivada, claro ni sobre.

## 11. Ficheros a modificar

- `src/db/crypto.rs`: núcleo del cambio (derivación, sobre `v2:`, lectura dual, AAD).
- `Cargo.toml`: añadir `argon2 = "0.6.0"` a `[dependencies]`.
- `openspec/specs/secrets/spec.md`: actualizar requisitos de derivación y formato de sobre.
- `docs/ARQUITECTURA.md`: actualizar sección de cifrado en reposo.
- `docs/ENTORNO.md`: documentar rotación con KDF nueva.
## Desviación al implementar

El diseño partía de que `argon2` ya estaba en el árbol vía `rustic_core` → `opendal` y de que se usaría la generación 0.5. Al implementar se comprobó que en `HEAD` `Cargo.lock` **no** contenía `argon2`, y se fijó la versión **0.6.0**. Consecuencia real: cuatro crates nuevos (`argon2`, `blake2`, `password-hash`, `phc`) y la generación `hybrid-array` en 0.6. Ninguna otra decisión del diseño cambia: parámetros, formato del sobre, AAD y lectura dual se implementaron como se describen arriba.
