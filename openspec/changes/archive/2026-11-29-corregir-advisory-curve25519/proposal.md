# Proposal

## Why

`cargo deny --workspace check` falla en `development` y en todos los PRs desde que apareció RUSTSEC-2026-0620, que afecta a `curve25519-dalek 4.1.3` en el camino `jsonwebtoken 11.1.0 → ed25519-dalek 2.2.0 → curve25519-dalek`. La puerta de dependencias, que ya exigía cerrar advisories alcanzables, está roja y bloquea también el PR documental #233.

## What Changes

- Actualizar `jsonwebtoken` de la rama 11 a la 12 seleccionando el backend `rust_crypto`, que arrastra `ed25519-dalek 3.x` y `curve25519-dalek >= 5.1.0`.
- Ajustar las llamadas a la API de `jsonwebtoken` en el código de OIDC, el estado de login y el proveedor falso de tests.
- Mantener `deny.toml` sin excepciones nuevas: el advisory se cierra subiendo la dependencia, no silenciándolo.
- Sin cambios en el comportamiento observable de la autenticación ni en los endpoints.

## Capabilities

### New Capabilities

Ninguna.

### Modified Capabilities

Ninguna. El requisito de cerrar advisories alcanzables ya existe en `cadena-de-suministro`; esta propuesta es su aplicación, no un cambio de requisitos. El cambio declara `skip_specs: true` en `.openspec.yaml`.

## Impact

- `Cargo.toml` y `Cargo.lock`.
- `src/auth/oidc.rs`, `src/state.rs`, `src/test_support/proveedor_falso.rs`.
- CI: job `Dependencies (cargo deny)` y, por recompilación, `Backend (fmt, clippy, test)` y `E2E (docker)`.
- No afecta a la API HTTP, al panel ni al esquema SQLite.
