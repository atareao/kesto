# Checklist TDD — Fix migración 0009 checksum (Issue #292)

## RED (tests que fallan)

- [ ] Test integración: BD con 0009 original aplicada + 0009 modificada en código → `sqlx::migrate!()` falla con `VersionMismatch`.
- [ ] Test migración 0012: aplicar 0009 original + 0012 → tabla resultante tiene CHECK con 7 valores.
- [ ] Test migración 0012: filas existentes se copian y conservan (hashes, fechas, scopes).

## GREEN (implementación mínima)

- [ ] Revertir `migrations/0009_api_tokens.sql` al contenido original (CHECK 3 valores).
- [ ] Crear `migrations/0012_api_tokens_create_scope.sql` con reconstrucción de tabla (patrón 0003).
- [ ] Verificar `cargo test --locked --workspace` pasa (incluye tests de migración).
- [ ] Verificar `cargo check --workspace` pasa.
- [ ] Verificar arranque real contra BD con migración 9 aplicada (manual/smoke).

## REFACTOR

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --locked --workspace` (regression check)

## ARCHIVE

- [ ] `openspec archive fix-migration-0009-checksum`
- [ ] Actualizar `HANDOFF.md` con estado.
