# Tasks — KDF con sal persistida (Argon2id)

Change: `kdf-persisted-salt` | Issue: #169 | Spec: `openspec/specs/secrets/spec.md`

## 0. Preparación

- [x] 0.1 `just check` en verde antes de tocar nada.
- [x] 0.2 Rama `feature/kdf-persisted-salt` desde `development`.
- [x] 0.3 Change aprobado por el usuario.

## 1. Dependencia `argon2` y parámetros

- [x] 1.1 RED: Test known-answer Argon2id (vector RFC 9106 o calculado aparte) en `src/db/crypto.rs` que falle hasta implementar la derivación.
- [x] 1.2 GREEN: Añadir `argon2 = "0.6.0"` a `Cargo.toml` `[dependencies]`. Implementar `derivar_argon2id` con constantes `ARGON2ID_MEM_COST`, `ARGON2ID_TIME_COST`, `ARGON2ID_PARALLELISM`, `ARGON2ID_SALT_LEN`, `ARGON2ID_OUTPUT_LEN`, `ARGON2ID_VERSION`, `V2_AAD`.
- [x] 1.3 REFACTOR: `cargo fmt`, `cargo clippy -D warnings`, rustdoc de las constantes y la función.

## 2. Sobre `v2:` — Cifrado (escritura)

- [x] 2.1 RED: Test "cifrar escribe sobre `v2:` con sal, nonce y cifrado en base64" que falle.
- [x] 2.2 RED: Test "dos cifrados del mismo secreto dan sal y nonce distintos" que falle.
- [x] 2.3 GREEN: Implementar `cifrar_v2` / modificar `cifrar` para escribir `v2:<sal>:<nonce>:<cifrado>` con AAD `V2_AAD`. Generar sal con `OsRng` (16 bytes).
- [x] 2.4 REFACTOR: `cargo fmt`, `cargo clippy -D warnings`.

## 3. Sobre `v2:` — Descifrado (lectura)

- [x] 3.1 RED: Test "descifrar `v2:` devuelve el original" que falle.
- [x] 3.2 RED: Test "descifrar `v2:` con AAD equivocado falla (cruce de dominio)" que falle.
- [x] 3.3 RED: Test "sal de longitud equivocada en `v2:` devuelve error tipado" que falle.
- [x] 3.4 RED: Test "nonce de longitud equivocada en `v2:` devuelve error tipado" que falle.
- [x] 3.5 RED: Test "cifrado manipulado en `v2:` no autentica (AEAD)" que falle.
- [x] 3.6 GREEN: Implementar `descifrar_v2` con parseo de 4 partes, derivación Argon2id con sal del sobre, AES-GCM con AAD. Añadir variant `ErrorDeCifrado::SalDeLongitudEquivocada { longitud }` si no existe.
- [x] 3.7 REFACTOR: `cargo fmt`, `cargo clippy -D warnings`.

## 4. Lectura dual `v1:` / `v2:`

- [x] 4.1 RED: Test "`v1:` escrito con clave vieja se lee con clave nueva (HKDF no cambia)" que falle.
- [x] 4.2 RED: Test "`v2:` escrito con clave vieja **no** se lee con clave nueva (Argon2id cambia)" que falle.
- [x] 4.3 RED: Test "prefijo desconocido (`v3:`) devuelve `PrefijoDesconocido`" que falle.
- [x] 4.4 GREEN: Modificar `descifrar` para despachar por prefijo (`v1:` → `descifrar_v1`, `v2:` → `descifrar_v2`, otro → `PrefijoDesconocido`).
- [x] 4.5 REFACTOR: `cargo fmt`, `cargo clippy -D warnings`.

## 5. Migración perezosa (por escritura)

- [x] 5.1 RED: Test "actualizar un secreto `v1:` lo re-cifra a `v2:`" que falle (simula update: leer `v1:`, escribir con `cifrar` → verificar que el resultado empieza por `v2:`).
- [x] 5.2 GREEN: Ya cubierto por `cifrar` escribiendo `v2:` y `descifrar` leyendo ambos. Verificar que la capa de acceso (módulo 2) usa `cifrar` en updates.
- [x] 5.3 REFACTOR: Comentario en `cifrar` explicando que la migración es perezosa por escritura.

## 6. Registro seguro (no filtración)

- [x] 6.1 RED: Test "`RUST_LOG=trace` no publica maestra, sal, clave derivada, claro ni sobre `v2:`" que falle (usa arnés `capturar_log`).
- [x] 6.2 GREEN: Verificar que `Debug` de `Clave` sigue redactado, que `derivar_argon2id` no loguea, y que `cifrar`/`descifrar` no loguean valores.
- [x] 6.3 REFACTOR: `cargo fmt`, `cargo clippy -D warnings`.

## 7. Tests existentes que cambian de contrato

- [x] 7.1 Test 1.37 (`el_valor_guardado_lleva_prefijo_y_tres_partes`): ahora el prefijo es `v2:` y tiene **cuatro** partes. Actualizar.
- [x] 7.2 Test 1.38 (`dos_cifrados_del_mismo_secreto_son_distintos`): ahora afirma sobre sal y nonce (4 partes). Actualizar.
- [x] 7.3 Test 1.39 (`la_ida_y_vuelta_devuelve_el_valor_original_sin_prefijo`): funciona igual, verificar.
- [x] 7.4 Test 1.40 (`un_prefijo_desconocido_no_se_descifra`): añadir `v2:` como conocido, `v3:` como desconocido.
- [x] 7.5 Test 1.41 (`un_nonce_de_longitud_equivocada_no_se_descifra`): añadir caso `v2:`.
- [x] 7.6 Test 1.42 (`un_texto_cifrado_manipulado_no_se_descifra`): añadir caso `v2:`.
- [x] 7.7 Test 1.43 (`un_valor_en_claro_no_se_descifra`): funciona igual.
- [x] 7.8 Test 1.44 (`el_mensaje_del_error_no_publica_el_cifrado_ni_el_nonce_ni_el_claro`): añadir caso `v2:` y verificar que no publica sal.
- [x] 7.9 Test 1.45 (`la_derivacion_es_determinista_y_la_etiqueta_la_cambia`): ahora hay DOS etiquetas (`ETIQUETA` para HKDF/v1, `ARGON2ID_ETIQUETA` para Argon2id/v2). Actualizar. *(Nota: `ARGON2ID_ETIQUETA` se descartó como constante propia porque su valor —`kesto/secrets/v2`— coincide con `V2_AAD`, que es el uso real en el AEAD; el test fija las dos etiquetas literales `ETIQUETA` y `API_TOKEN_ETIQUETA`, y un test aparte fija la determinismo/unicidad de Argon2id.)*
- [x] 7.10 Test 1.46 (`otra_clave_maestra_deja_el_secreto_ilegible`): añadir caso `v2:`.
- [x] 7.11 Test `el_material_derivado_es_el_de_hkdf_sha256_con_esta_sal`: se queda (fija HKDF/v1).
- [x] 7.12 Test `la_parte_que_no_es_base64_no_se_descifra_ni_publica_la_parte`: añadir caso `v2:` con sal inválida.
- [x] 7.13 Test `el_registro_no_publica_la_maestra_ni_la_clave_derivada`: añadir operaciones `v2:`.
- [x] 7.14 Disponibilidad: los listados de `repositories` y `targets` dejan de descifrar. `Repositorios::listar_resumen` / `Targets::listar_resumen` calculan `has_*` en SQL (`COALESCE(col,'') <> ''`); `listar()` sigue intacto para la comprobación de salud. Tests de regresión con sobre corrupto en las dos capas.

## 8. Especificación y documentación

- [x] 8.1 Actualizar `openspec/specs/secrets/spec.md`: requisitos de derivación (Argon2id), formato `v2:`, lectura dual, AAD, parámetros.
- [x] 8.2 Actualizar `docs/ARQUITECTURA.md`: sección cifrado en reposo.
- [x] 8.3 Actualizar `docs/ENTORNO.md`: rotación de `KESTO_MASTER_KEY` con KDF nueva.
- [x] 8.4 Actualizar `docs/DEFINITION.md` si hay referencias al cifrado en reposo. *(No las hay: el SRS solo menciona el cifrado de rustic, no el de los secretos. No aplica.)*

## 9. Cierre

- [x] 9.1 `just check-all` en verde (backend, scripts, panel).
- [x] 9.2 `docs/FEATURE-066-kdf-persisted-salt.md` (siguiente número libre en `docs/`).
- [x] 9.3 Renombrar este plan a `plans/PLAN-066-COMPLETED.md` con `git mv`.
- [ ] 9.4 PR a `development` con `Closes #169`.
- [x] 9.5 `openspec archive kdf-persisted-salt`.
