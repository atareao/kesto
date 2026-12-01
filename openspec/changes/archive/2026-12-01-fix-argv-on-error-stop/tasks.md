# Tasks — 2026-12-01-fix-argv-on-error-stop

## 1. RED

- [x] 1.1. Cambiar `GUION_DEL_DOBLE_CON_ARGS` para registrar los args uno por línea (`printf '%s\n' "$@"`).
- [x] 1.2. Cambiar la aserción de `on_error_stop_se_inyecta_en_secciones_de_base` a líneas exactas `-v` y `ON_ERROR_STOP=1` (y ninguna opción con espacio incrustado).
- [x] 1.3. Ejecutarla con motor local (podman) y verificar que FALLA con el código actual.

## 2. GREEN

- [x] 2.1. `ejecutar_por_secciones` (línea 1186): dos `push` separados (`"-v"`, `"ON_ERROR_STOP=1"`).
- [x] 2.2. La prueba 1.2 pasa con motor local.

## 3. Verificación

- [x] 3.1. `cargo test --locked --features e2e --test e2e copia_y_restauracion_global_de_postgresql` en verde.
- [x] 3.2. `just check` en verde (fmt, clippy -D warnings, test del workspace).
- [x] 3.3. CI del PR en verde, incluido «E2E (docker)».

## 4. Documentación

- [x] 4.1. Actualizar los párrafos desfasados de `docs/ARQUITECTURA.md` (#175) y `AGENTS.md`.
- [x] 4.2. Auditoría @rust-reviewer (PR #245): corregir en `docs/ARQUITECTURA.md` la cláusula que daba por cubierto el volcado de una sola base —su única sección corre sin `ON_ERROR_STOP`, hueco heredado de #175— y abrir el issue de seguimiento **#246** para decidir la política.

## 5. Cierre

- [x] 5.1. PR a development y merge; release v0.22.0 desbloqueada (#243). *(PR #245 mergeado en development — ad667d6; release v0.22.0 publicada: PR #243 mergeado, tag `v0.22.0`, `release.yml` success.)*
- [ ] 5.2. `openspec archive 2026-12-01-fix-argv-on-error-stop`.
