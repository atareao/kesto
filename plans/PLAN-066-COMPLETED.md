# PLAN-066 — KDF con sal persistida para KESTO_MASTER_KEY (Argon2id) (#169)

- **Issue:** #169 (follow-up de SEC-02 / #158, parcialmente cerrado en PLAN-039)
- **Change OpenSpec:** `kdf-persisted-salt` (`openspec/changes/kdf-persisted-salt/`)
- **Rama:** `feature/kdf-persisted-salt` (desde `development`)
- **Tipo:** producto (Rust backend only — `src/db/crypto.rs`, `Cargo.toml`, specs, docs, tests). **No** toca el panel ni la API pública.

## 1. Objetivo

Sustituir la derivación HKDF-SHA256 (rápida, sin sal) por **Argon2id** con **sal aleatoria por valor persistida en el sobre**, para subir el coste de fuerza bruta varios órdenes de magnitud. Introducir formato `v2:` que conviva con `v1:` existente (lectura dual) y migración perezosa por escritura.

## 2. Contexto

- PLAN-039 cerró SEC-02 exigiendo 32 chars mínimos en `KESTO_MASTER_KEY` (evita clave vacía/corta → derivación determinista pública).
- Pero HKDF-SHA256 sigue siendo **rápida**: una frase recordable de 32+ chars es forzable si cae el `.db`.
- Argon2id (ganador PHC 2015, recomendado OWASP/NIST) con m=19 MiB, t=2, p=1 → ~50-100 ms/derivación en CPU moderna.
- `argon2 = "0.6.0"` es una dependencia **nueva**: `Cargo.lock` crece con cuatro crates (`argon2`, `blake2`, `password-hash`, `phc`). La premisa inicial del plan —que `rustic_core` la arrastraba— era falsa: en `HEAD` no estaba en el árbol.

## 3. Decisiones de arquitectura

1. **Algoritmo**: Argon2id (v0x13), parámetros fijos en código: `m=19456 KiB`, `t=2`, `p=1`, sal 16 bytes, salida 32 bytes.
2. **Formato sobre `v2:`**: `v2:<sal_b64>:<nonce_b64>:<cifrado_b64>` (4 partes, base64 estándar).
3. **AAD en AES-GCM para `v2:`**: `kesto/secrets/v2` — ata el sobre a su dominio, evita cruce a `api-tokens` (AAD `kesto/api-tokens/v1`).
4. **Lectura dual**: `descifrar` despacha por prefijo (`v1:` → HKDF sin AAD; `v2:` → Argon2id con sal del sobre + AAD).
5. **Escritura solo `v2:`**: `cifrar` siempre emite `v2:`. Migración perezosa: al actualizar un secreto `v1:`, se re-cifra a `v2:`.
6. **Rotación `KESTO_MASTER_KEY`**: sigue siendo operación con plan (non-goal: clave de datos envuelta). Documentar procedimiento con KDF nueva.
7. **Tokens API**: no cambian (siguen HKDF + `kesto/api-tokens/v1`). Rotan por TTL.
8. **No configurable por env**: parámetros Argon2id son constantes en código.

## 4. Alcance (ficheros)

- `src/db/crypto.rs`: núcleo (derivación, sobre `v2:`, lectura dual, AAD, errores, tests)
- `Cargo.toml`: añadir `argon2 = "0.6.0"` a `[dependencies]`
- `openspec/specs/secrets/spec.md`: fusionar delta del change al archivar
- `docs/ARQUITECTURA.md`: actualizar sección cifrado en reposo
- `docs/ENTORNO.md`: documentar rotación con KDF nueva
- `docs/DEFINITION.md`: si hay referencias al cifrado en reposo
- `docs/FEATURE-066-kdf-persisted-salt.md` (al cerrar)

## 5. Tareas TDD (desde `openspec/changes/kdf-persisted-salt/tasks.md`)

### 0. Preparación ✓
- [x] 0.1 `just check` en verde (hecho)
- [x] 0.2 Rama `feature/kdf-persisted-salt` desde `development` (hecho)
- [x] 0.3 Change aprobado por el usuario (hecho)

### 1. Dependencia `argon2` y parámetros
- [ ] 1.1 RED: Test known-answer Argon2id en `src/db/crypto.rs`
- [ ] 1.2 GREEN: Añadir `argon2` a `Cargo.toml`, implementar `derivar_argon2id` + constantes
- [ ] 1.3 REFACTOR: fmt, clippy, rustdoc

### 2. Sobre `v2:` — Cifrado
- [ ] 2.1 RED: Test "cifrar escribe `v2:` con sal, nonce, cifrado"
- [ ] 2.2 RED: Test "dos cifrados del mismo secreto dan sal y nonce distintos"
- [ ] 2.3 GREEN: Implementar `cifrar_v2` / modificar `cifrar` para `v2:` con AAD
- [ ] 2.4 REFACTOR: fmt, clippy

### 3. Sobre `v2:` — Descifrado
- [ ] 3.1 RED: Test "descifrar `v2:` devuelve original"
- [ ] 3.2 RED: Test "AAD equivocado falla (cruce dominio)"
- [ ] 3.3 RED: Test "sal longitud equivocada → error tipado"
- [ ] 3.4 RED: Test "nonce longitud equivocada → error tipado"
- [ ] 3.5 RED: Test "cifrado manipulado → NoAutentica"
- [ ] 3.6 GREEN: Implementar `descifrar_v2` + variant `SalDeLongitudEquivocada`
- [ ] 3.7 REFACTOR: fmt, clippy

### 4. Lectura dual `v1:` / `v2:`
- [ ] 4.1 RED: Test "`v1:` viejo se lee con clave nueva (HKDF no cambia)"
- [ ] 4.2 RED: Test "`v2:` viejo **no** se lee con clave nueva (Argon2id cambia)"
- [ ] 4.3 RED: Test "prefijo `v3:` → PrefijoDesconocido"
- [ ] 4.4 GREEN: Modificar `descifrar` para despachar por prefijo
- [ ] 4.5 REFACTOR: fmt, clippy

### 5. Migración perezosa
- [ ] 5.1 RED: Test "update de secreto `v1:` lo re-cifra a `v2:`"
- [ ] 5.2 GREEN: Verificar capa de acceso usa `cifrar` en updates
- [ ] 5.3 REFACTOR: comentario en `cifrar`

### 6. Registro seguro
- [ ] 6.1 RED: Test "`RUST_LOG=trace` no filtra maestra, sal, clave, claro, sobre `v2:`"
- [ ] 6.2 GREEN: Verificar `Debug` de `Clave` redactado, sin logs en derivación/cifrado/descifrado
- [ ] 6.3 REFACTOR: fmt, clippy

### 7. Tests existentes que cambian de contrato
- [ ] 7.1 Test 1.37: prefijo `v2:`, 4 partes
- [ ] 7.2 Test 1.38: afirma sal + nonce (4 partes)
- [ ] 7.3 Test 1.39: verificar ida/vuelta `v2:`
- [ ] 7.4 Test 1.40: `v2:` conocido, `v3:` desconocido
- [ ] 7.5 Test 1.41: caso `v2:` nonce equivocado
- [ ] 7.6 Test 1.42: caso `v2:` cifrado manipulado
- [ ] 7.7 Test 1.43: verificar
- [ ] 7.8 Test 1.44: caso `v2:`, no publica sal
- [ ] 7.9 Test 1.45: DOS etiquetas (`ETIQUETA` HKDF/v1, `ARGON2ID_ETIQUETA` Argon2id/v2)
- [ ] 7.10 Test 1.46: caso `v2:`
- [ ] 7.11 Test known-answer HKDF: se queda
- [ ] 7.12 Test base64 ilegible: caso `v2:` sal inválida
- [ ] 7.13 Test registro: operaciones `v2:`

### 8. Especificación y documentación
- [ ] 8.1 Fusionar delta a `openspec/specs/secrets/spec.md` (al archivar)
- [x] 8.2 Actualizar `docs/ARQUITECTURA.md`
- [x] 8.3 Actualizar `docs/ENTORNO.md` (rotación)
- [ ] 8.4 Actualizar `docs/DEFINITION.md` si aplica

### 9. Cierre
- [ ] 9.1 `just check-all` en verde
- [x] 9.2 `docs/FEATURE-066-kdf-persisted-salt.md`
- [ ] 9.3 `git mv plans/PLAN-066.md plans/PLAN-066-COMPLETED.md`
- [ ] 9.4 PR a `development` con `Closes #169`
- [ ] 9.5 `openspec archive kdf-persisted-salt`

### 10. Hallazgos de la auditoría (incorporados)

- [x] Disponibilidad: `GET /api/v1/repositories` y `GET /api/v1/targets` descifraban **todas** las filas antes de paginar (2N+ derivaciones Argon2id por carga del panel). Nuevos `Repositorios::listar_resumen` / `Targets::listar_resumen` calculan `has_*` en SQL (`COALESCE(col,'') <> ''`) sin tocar los sobres; `listar()` queda para el planificador y la comprobación de salud. Dos tests de regresión siembran un sobre corrupto y exigen `200`.
- [x] Tests de crypto que faltaban: sal distinta en el sobre → `NoAutentica`; sobre fabricado con `aad: b""` → `NoAutentica`; `v2:` con cinco partes → `SobreMalFormado`; el mensaje de error tampoco publica la sal. Total: 29 tests.
- [x] Parámetros de prueba: `parametros_efectivos()` deriva con m=64 KiB y t=1 bajo `#[cfg(test)]`. Un cerrojo global (`Mutex`) llegó a serializar todas las derivaciones del arnés —medido: 33,89 s con 16 hilos frente a 34,51 s con uno— y se retiró al abaratar el coste. Los parámetros de producción los fijan `los_parametros_de_produccion_son_los_documentados` y el vector known-answer.
- [x] `parametros_argon2id()` devuelve `&'static Params` con `LazyLock` (antes construía `Params` en cada operación).
- [x] Zeroización: `derivar` y `derivar_argon2id` escriben sobre `Zeroizing`; el claro no-UTF-8 se borra antes de devolver el error.
- [x] Documentación honesta: el AAD separa **dominios de uso**, no columnas de la misma tabla (corregido en `crypto.rs`, `docs/ARQUITECTURA.md` y el delta de spec); `Clave` ya no dice «una derivación por proceso».

1. `cargo test` en verde (backend completo, incluyendo tests de `crypto.rs`).
2. `cargo clippy --workspace --all-targets -- -D warnings` sin avisos.
3. `cargo fmt --all -- --check` pasa.
4. Sobre `v2:` escrito y leído correctamente; `v1:` legacy sigue leyéndose.
5. AAD rechaza cruce de dominio (`v2:` con AAD `api-tokens` falla).
6. Parámetros Argon2id son constantes en código (m=19456, t=2, p=1, sal=16, out=32, v=0x13).
7. Registro `RUST_LOG=trace` no filtra secretos, sal, claves derivadas, claros ni sobres.
8. `just check-all` en verde (backend, scripts, panel).
9. Documentación actualizada (`ARQUITECTURA.md`, `ENTORNO.md`, `FEATURE-066-*.md`).
10. Los listados de `repositories` y `targets` contestan `200` con un sobre corrupto en la fila: el camino de lectura no descifra.
