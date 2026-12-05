# Tasks

## 1. Red y marco SDD

- [x] 1.1 Ejecutar `just deny` y dejar registrado el fallo con RUSTSEC-2026-0620 y `curve25519-dalek v4.1.3`, verificando que la salida nombra la advisory y la cadena completa.
- [x] 1.2 Ejecutar `just check` como baseline y verificar que solo falla la puerta de dependencias.

## 2. Especificación y plan

- [x] 2.1 Escribir `proposal.md`, `design.md`, `tasks.md` y `plans/PLAN-062.md` con el contenido acordado, y activar `skip_specs: true`, verificando con `openspec status --change 2026-11-29-corregir-advisory-curve25519` que los artefactos están completos.
- [x] 2.2 Ejecutar `openspec validate 2026-11-29-corregir-advisory-curve25519` y verificar que no añade errores a los dos fallos preexistentes del repositorio.

## 3. Green: dependencia y API

- [x] 3.1 Sustituir `jsonwebtoken = "^11.1.0"` por la rama 12 con `features = ["rust_crypto"]` en `Cargo.toml` y resolver el lockfile, verificando con `cargo tree -i curve25519-dalek --workspace` que la versión es >= 5.1.0.
- [x] 3.2 Ajustar `src/auth/oidc.rs`, `src/state.rs` y `src/test_support/proveedor_falso.rs` a la API de v12 y verificar con `cargo check --workspace` sin errores.

## 4. Green: comportamiento

- [x] 4.1 Mantener y ejecutar los tests de validación OIDC y del proveedor falso, verificando con `cargo test --locked --workspace` que siguen en verde y que no se ha suprimido ningún test.

## 5. Refactor y puertas

- [x] 5.1 Pasar `cargo fmt --all -- --check` y `cargo clippy --workspace --all-targets -- -D warnings` sin avisos.
- [x] 5.2 Pasar `just deny` y `just check-all` y verificar que el CI del PR termina en verde, desbloqueando el PR #233.

## 6. Cierre documental

- [x] 6.1 Escribir `docs/FEATURE-062-corregir-advisory-curve25519.md` con qué es, ficheros implicados, cómo funciona, cómo verificar y decisiones, y verificar que describe el estado desplegado.
- [x] 6.2 Archivar el change y renombrar `plans/PLAN-062.md` a `plans/PLAN-062-COMPLETED.md` con `git mv`, verificando que no queda ninguna tarea sin marcar.
