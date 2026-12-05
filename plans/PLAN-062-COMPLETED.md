# PLAN-062 — Cerrar RUSTSEC-2026-0620 (curve25519-dalek)

Issue de entrada: #234 (https://github.com/atareao/kesto/issues/234), asignado a atareao.
Change OpenSpec: `2026-11-29-corregir-advisory-curve25519`.
Nota de numeración: `PLAN-061.md` está reservado por la feature #232 en el árbol principal; por eso este plan es el 062.

## Objetivos

- G1. Cerrar RUSTSEC-2026-0620 sin añadir una excepción a `deny.toml`.
- G2. Preservar el comportamiento observable de la autenticación OIDC (JWK, RS256, validación de claims) y su batería de tests.
- G3. Dejar `just deny` y el CI en verde y desbloquear el PR documental #233.
- G4. Documentar la feature y archivar el change y el plan.

## Mapa técnico

- `Cargo.toml`: sustituir `jsonwebtoken = "^11.1.0"` por la rama 12 con la feature `rust_crypto` (`use_pem` solo si la compilación lo exige).
- `Cargo.lock`: nueva resolución; verificar `curve25519-dalek >= 5.1.0` con `cargo tree -i curve25519-dalek --workspace`.
- Puntos de ajuste de API: `src/auth/oidc.rs` (JwkSet, DecodingKey, Validation, decode, decode_header, get_current_timestamp), `src/state.rs` (JwkSet) y `src/test_support/proveedor_falso.rs` (EncodingKey, Header, encode, Jwk/JwkSet).
- `deny.toml`: sin cambios. No se añade `ignore` porque el advisory es alcanzable y tiene solución.
- Specs: la capability existente `cadena-de-suministro` ya exige cerrar advisories alcanzables; no hay cambio de comportamiento observable, así que el change usa `skip_specs: true` y no lleva delta de spec.

## Decisiones

- D1. Actualizar `jsonwebtoken` a 12 con backend `rust_crypto`, no `aws_lc_rs`: evita cambiar el proveedor criptográfico y añadir un crate nativo. El MSRV del proyecto es 1.94 y el de jsonwebtoken 12 es 1.88, así que es compatible.
- D2. Descartar `cargo update -p curve25519-dalek --precise 5.1.0`: falla porque `ed25519-dalek 2.2.0` exige `curve25519-dalek ^4`. La vía es subir `jsonwebtoken` de la mano: v12 usa `ed25519-dalek 3.x`.
- D3. No declarar excepción en `deny.toml`: la advisory afecta a código alcanzable (cadena `jsonwebtoken → ed25519-dalek → curve25519-dalek`) y la corrección publicada existe.
- D4. Sin delta de spec: el requisito ya existe en `cadena-de-suministro`; inventar uno nuevo violaría la puerta SDD.

## Tareas (TDD)

- T1 [RED]. Ejecutar `just deny` y registrar el fallo con RUSTSEC-2026-0620 y `advisories FAILED`; ejecutar `just check` para confirmar que el resto está verde. Verificación: el log nombra la advisory y la cadena `curve25519-dalek v4.1.3`.
- T2 [SDD]. Escribir proposal.md, design.md, tasks.md y este plan; fijar `skip_specs: true`. Verificación: `openspec status --change 2026-11-29-corregir-advisory-curve25519` y `openspec validate 2026-11-29-corregir-advisory-curve25519`.
- T3 [GREEN]. Cambiar la dependencia en `Cargo.toml` y resolver `Cargo.lock`; ajustar las llamadas de API que exija v12. Verificación: `cargo tree -i curve25519-dalek --workspace` muestra >= 5.1.0 y `cargo check --workspace` termina sin errores.
- T4 [GREEN]. Mantener la batería de autenticación: tests de `src/auth/oidc.rs`, `src/state.rs` y del proveedor falso. Verificación: `cargo test --locked --workspace` en verde, sin reducir el número de tests.
- T5 [REFACTOR]. `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets -- -D warnings` limpios.
- T6 [VERIFY]. `just deny` y `just check-all` en verde; CI del PR en verde y PR #233 desbloqueado.
- T7 [DOCS]. Crear `docs/FEATURE-062-corregir-advisory-curve25519.md`; marcar las tareas; archivar el change y renombrar el plan a `PLAN-062-COMPLETED.md`.

## Gitflow

Rama `feature/234-advisory-curve25519` desde `development`. Commit `⬆️ deps(cargo): cerrar RUSTSEC-2026-0620 actualizando jsonwebtoken a 12`. PR a `development`. Sin tag manual: un merge a `main` es release.

## Definition of done

`just deny` y `just check-all` verdes; OIDC sin regresión; PR mergeado; docs y plan archivados; change archivado; issue #234 cerrado.
