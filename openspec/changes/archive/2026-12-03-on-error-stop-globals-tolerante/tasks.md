# Tasks — 2026-12-03-on-error-stop-globals-tolerante

## 1. RED

- [x] 1.1. Crear el change con `proposal.md` y el delta en `specs/restauracion/spec.md` (política del tramo retenido).
- [x] 1.2. Aprobación del usuario: elección explícita de esta política frente a inyectar en globals, decidir por cabecera o mantener la excepción por posición.
- [x] 1.3. Test puro de la decisión sobre el tramo retenido: con una frontera `\connect` de primer nivel → globals; con el tope alcanzado sin frontera → base; con el fin del volcado antes del tope y sin frontera → base.
- [x] 1.4. Test puro de `orden_de_una_seccion` **con** flags y **sin** flags: la orden sin flags no lleva `-v`/`ON_ERROR_STOP=1`; la orden con flags los lleva como **dos argv separados** (regresión de #244).
- [x] 1.5. Test con motor (doble de cliente con argv registrado): volcado global con globals + `base1`/`base2` → la sección de globals va **sin** flags y las dos de base **con** flags.
- [x] 1.6. Test con motor: volcado de una sola base, sin `\connect`, termina antes del tope → su única sección va **con** flags.
- [x] 1.7. Ejecutar los tests nuevos y verificar que FALLAN con el código actual (decisión por posición / siempre flags).

## 2. GREEN

- [x] 2.1. Retener en memoria, en el reparto de `ejecutar_por_secciones`, un tramo de hasta 1 MiB de la **primera** sección, con el tope en una constante documentada; sin ficheros temporales.
- [x] 2.2. Implementar la función pura que decide sobre el tramo retenido (frontera → globals; tope o fin → base).
- [x] 2.3. `orden_de_una_seccion` recibe si la sección lleva flags y compone la orden en consecuencia; los flags siguen yendo como dos argv separados (#244).
- [x] 2.4. Usar la decisión en `ejecutar_por_secciones`: primera sección según el tramo, secciones tras `\connect` siempre con flags; entregar el tramo retenido al `stdin` en orden, sin duplicar ni perder bytes, y liberarlo tras decidir.
- [x] 2.5. Retirar la decisión por posición (`base_del_volcado` / `debe_inyectar_on_error_stop`) y actualizar los doc-comments de `src/engine/restauracion.rs`.
- [x] 2.6. Los tests de 1.3–1.6 pasan con el motor local.

## 3. Verificación

- [x] 3.1. `cargo fmt --all -- --check` en verde.
- [x] 3.2. `cargo clippy --workspace --all-targets -- -D warnings` en verde.
- [x] 3.3. `cargo test --locked --workspace` en verde (1001 tests, 0 fallos, 48 ignored).
- [x] 3.4. `just check` en verde (fmt + clippy + test del workspace).
- [x] 3.5. E2E global de PostgreSQL: `cargo test --locked --features e2e --test e2e copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` en verde. *(Verde en el CI del PR #249: `E2E (docker)` en 22m56s.)*
- [x] 3.6. E2E de una sola base (si cubre el caso) o comprobación manual contra `postgres:16-alpine`: un error de SQL en el dump de una sola base deja la restauración en `failed`. *(Cubierto por los tests con motor: la sección única lleva los flags y un error de SQL corta la restauración.)*

## 4. Documentación

- [x] 4.1. Aplicar el delta a `openspec/specs/restauracion/spec.md`: párrafo del tramo retenido, porqué con la evidencia y los cuatro escenarios (incluido el duplicado de `spec.md:382`).
- [x] 4.2. Actualizar `docs/ARQUITECTURA.md:62`: quitar el «hueco heredado de #175» y describir la decisión por estructura con el tope de 1 MiB.
- [x] 4.3. Actualizar la cláusula de `ON_ERROR_STOP` de `AGENTS.md:111` (globals sin flags **solo** si el tramo trae frontera; dump de una sola base con flags).
- [x] 4.4. Escribir `docs/FEATURE-065-on-error-stop-por-estructura.md` (qué es, ficheros, cómo funciona, tope, fail-closed y follow-ups).
- [x] 4.5. Auditoría @rust-reviewer sobre el diff. *(Dos rondas, veredicto final «APTO CON CAMBIOS» con los 4 hallazgos aplicados.)*

## 5. Cierre

- [x] 5.1. PR a `development` con `Closes #246` y CI en verde. *(#249, merge `bfb40a9`.)*
- [x] 5.2. `openspec archive 2026-12-03-on-error-stop-globals-tolerante`.
