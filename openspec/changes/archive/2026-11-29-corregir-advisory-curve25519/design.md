# Design

## Context

Ver `proposal.md` para la motivación. El árbol resuelve hoy `jsonwebtoken 11.1.0 → ed25519-dalek 2.2.0 → curve25519-dalek 4.1.3`, alcanzado por RUSTSEC-2026-0620. La corrección publicada exige `curve25519-dalek >= 5.1.0`. El MSRV declarado del proyecto es 1.94 y el toolchain local es 1.97; jsonwebtoken 12 declara 1.88, así que encaja.

## Goals / Non-Goals

**Goals:** cerrar la advisory sin excepción; conservar la validación OIDC y sus tests; recuperar la puerta de dependencias en CI.

**Non-Goals:** cambiar el proveedor criptográfico; reescribir la lógica de sesión o de tokens; modificar `deny.toml`; tocar la feature #232 ni el PR #233.

## Decisions

- **Subir `jsonwebtoken` a 12 con `rust_crypto`.** v12 obliga a elegir backend (`aws_lc_rs` o `rust_crypto`) o aportar un `CryptoProvider`. Se elige `rust_crypto` para preservar el backends basado en Rust y evitar un crate nativo nuevo. Alternativa descartada: `aws_lc_rs`, porque cambia el proveedor y amplía la superficie de build.
- **No parchear solo `curve25519-dalek`.** `cargo update -p curve25519-dalek --precise 5.1.0` falla: `ed25519-dalek 2.2.0` exige `^4`. La actualización tiene que venir de la cadena `jsonwebtoken → ed25519-dalek`.
- **Sin `ignore` en `deny.toml`.** El camino vulnerable es alcanzable y existe versión correctora; una excepción incumpliría `cadena-de-suministro`.
- **Sin delta de spec.** El comportamiento observable no cambia; el requisito ya está en `cadena-de-suministro`. Se activa `skip_specs: true` en lugar de inventar un requisito.

## Risks / Trade-offs

- [Cambios de API entre jsonwebtoken 11 y 12 en `Validation`, `JwkSet` y `get_current_timestamp`] → Mitigación: `cargo check --workspace` y la batería completa de OIDC; cualquier diferencia semántica en la validación de claims se trata como regresión y se corrige antes de mergear.
- [Nuevas transitive dependencies con licencias no allowlisteadas] → Mitigación: `just deny` comprueba también licenses, bans y sources.
- [El PR #233 queda entrelazado con el fallo] → Mitigación: el cambio se hace en su propia rama y se mergea primero; el PR documental se mergea después con el CI verde.

## Migration Plan

Actualizar `Cargo.toml` y `Cargo.lock` en la rama `feature/234-advisory-curve25519`, compilar, ajustar API, pasar las puertas y abrir PR a `development`. Rollback: revertir el commit de dependencias; no hay migración de datos ni cambio de configuración del despliegue.
