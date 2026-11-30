# FEATURE-062 — Cerrar RUSTSEC-2026-0620 (curve25519-dalek)

## Qué es

Actualización de la cadena de suministro para cerrar la advisory **RUSTSEC-2026-0620** que afectaba a `curve25519-dalek 4.1.3` (llegaba vía `jsonwebtoken 11.1.0 → ed25519-dalek 2.2.0`). El cambio sube `jsonwebtoken` a la rama 12 con backend `rust_crypto`, que arrastra `ed25519-dalek 3.x` y `curve25519-dalek ≥ 5.1.0`. La advisory se cierra **sin añadir una excepción** a `deny.toml`.

## Ficheros implicados

- `Cargo.toml` / `Cargo.lock`: dependencia `jsonwebtoken` actualizada y `features = ["rust_crypto"]`.
- `src/auth/session.rs`: ajustes mínimos en 4 llamadas a `EncodingKey::from_secret` / `DecodingKey::from_secret` para desenvolver el `Result` que devuelve jsonwebtoken 12 (`expect("...")`).
- `src/test_support/proveedor_falso.rs`: mismo ajuste en 1 llamada.
- `plans/PLAN-062.md` y `openspec/changes/2026-11-29-corregir-advisory-curve25519/` (proposal, design, tasks, `.openspec.yaml` con `skip_specs: true`).
- Esta documentación.

## Cómo funciona

- El MSRV del proyecto (1.94) es compatible con jsonwebtoken 12 (requiere 1.88).
- El backend `rust_crypto` preserva el proveedor criptográfico basado en Rust puro; se descarta `aws_lc_rs` para no introducir una dependencia nativa nueva.
- No se cambia el comportamiento observable de la autenticación OIDC: validación RS256, JWK, `iat`/`exp`/`nbf`, `get_current_timestamp` y los tests del proveedor falso siguen pasando sin regresiones.

## Variables y migración

Ninguna variable de entorno nueva ni cambio en la configuración. La migración es transparente: solo `cargo update` del lockfile y el ajuste de las 5 líneas de código arriba. Las sesiones emitidas antes del despliegue siguen válidas porque la clave de firma (`KESTO_SECRET`) no cambia.

## Cómo desplegar y verificar

1. `just deny` → verde (`advisories ok, bans ok, licenses ok, sources ok`).
2. `just check-all` → verde (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace`, UI lint/tsc/test/build).
3. Despliegue habitual (`docker compose pull kesto && docker compose up -d kesto`).
4. Comprobación funcional: login OIDC → cookie `kesto_session` → panel accesible; logout → cookie borrada.
5. Verificación CI: job `Dependencies (cargo deny)` verde en PR y en `development`.

## Decisiones y follow-ups

- **D1**: se actualiza `jsonwebtoken` a 12 con `rust_crypto` (no `aws_lc_rs`).
- **D2**: no se hace parche directo a `curve25519-dalek` porque `ed25519-dalek 2.2.0` exige `^4`; la vía transitiva es la única que funciona.
- **D3**: no se añade `ignore` en `deny.toml`: la advisory es alcanzable y tiene corrección publicada; `cadena-de-suministro` exige cerrarla.
- **D4**: `skip_specs: true` en `.openspec.yaml` porque no hay cambio de requisito observable; `cadena-de-suministro` ya exige cerrar advisories alcanzables.
- **Follow-up**: vigilar futuras advisories en `crypto-bigint` / `elliptic-curve` que entran por `p256/p384` (caminos ECDSA de jsonwebtoken); Kesto solo usa RS256 y HS256 hoy. La entrada `RUSTSEC-2026-0387` en `deny.toml` tiene razón documentada; se revisará cuando jsonwebtoken 13 migre a `aws_lc_rs` por defecto o se añada soporte EdDSA.