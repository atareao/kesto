# PLAN-065 — ON_ERROR_STOP por estructura: globals tolerante, sección de una sola base estricta

Issue de entrada: #246 (https://github.com/atareao/kesto/issues/246), asignado a atareao.
Change OpenSpec: `2026-12-03-on-error-stop-globals-tolerante`.
Rama: `feature/246-on-error-stop-single-dump`.
PR: #249 (merge `bfb40a9` a `development`, 2026-12-03).
Estado: completado.

## Objetivo

Cerrar el hueco que dejó #175 y que #244 documentó: la restauración por secciones de PostgreSQL decidía **por posición** —la primera sección corría sin `ON_ERROR_STOP`—, así que la única sección de un `pg_dump` de una sola base también corría sin flags y un error de SQL se daba por bueno con `psql` saliendo con `0`. La decisión pasa a ser **por estructura**: solo la sección de globals de un `pg_dumpall` es tolerante; todo lo demás, incluida la sección única de un volcado de una sola base, lleva `-v ON_ERROR_STOP=1` como dos argv separados (#244).

## Historia

- **Intento 1 — inyectar los flags en todas las secciones.** El change `2026-12-03-ON_ERROR_STOP_SINGLE_DUMP` decidió que con `pg_dumpall --clean --if-exists` los `CREATE ROLE`/`CREATE DATABASE` de globals eran idempotentes sobre destino limpio. El e2e `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` lo desmintió: la sección de globals termina con `ERROR: role "postgres" already exists` y la restauración acaba en `failed`.
- **Verificación manual contra `postgres:16-alpine`, con `psql -v ON_ERROR_STOP=1`.** Volcado global **sin** `--clean` → falla en `CREATE ROLE postgres` («already exists»). Volcado global **con** `--clean --if-exists` → falla en `DROP ROLE IF EXISTS postgres` («current user cannot be dropped»). Conclusión: la sección de globals **no tolera** los flags al restaurar como `postgres`, ni con destino limpio. Ese intento no llegó a `development`.
- **Estado en `development`.** La decisión es por posición: la primera sección siempre sin flags. No distingue globals de la sección única de un dump de una sola base, y por eso #246 seguía abierto.

## Decisión final

La clasificación sale de la **estructura** del volcado, no de la posición ni de la cabecera del productor:

- El motor **retiene en memoria** un tramo de la **primera** sección, acotado por `TOPE_DEL_PRIMER_TRAMO` (**1 MiB**) y cortado **entre líneas** —así que cabe en el tope más la línea en curso—, sin materializar el volcado ni escribir ficheros temporales.
- Si dentro del tramo aparece una **frontera `\connect` de primer nivel** → es la sección de globals de un `pg_dumpall` → va **sin** `ON_ERROR_STOP`.
- Si el tramo alcanza el tope sin frontera, o el volcado termina antes sin frontera → es una sección de **base** (la única de un `pg_dump` de una sola base, o una de globals mayor que el tope) → va **con** los flags.
- Toda sección que abre un `\connect` va **con** los flags, siempre.
- El tramo retenido se entrega al `stdin` de `psql` en orden, sin duplicar ni perder bytes; la retención es la ventana de decisión, no una materialización. Memoria acotada al tope más la línea en curso y el búfer del puente.
- **Fail-closed:** un clúster con globals mayores que 1 MiB se trataría como sección de base, chocaría y la restauración fallaría en voz alta, nunca se daría por buena. Los globals de un clúster pelado rondan cientos de bytes, así que 1 MiB es margen de sobra.

## Tareas (TDD)

- [x] T1. Crear el change con `proposal.md` y el delta en `specs/restauracion/spec.md` (política del tramo retenido).
- [x] T2. Aprobación del usuario: elección explícita de esta política frente a inyectar en globals, decidir por cabecera o mantener la excepción por posición.
- [x] T3. RED — tests puros de la decisión sobre el tramo retenido: frontera → globals; tope sin frontera → base; fin del volcado antes del tope y sin frontera → base (`la_primera_seccion_de_un_volcado_global_es_tolerante`, `la_primera_seccion_de_un_volcado_de_una_base_es_estricta`, `un_primer_tramo_que_agota_el_tope_no_es_globals`, `los_metacomandos_no_entran_en_el_tramo_retenido`).
- [x] T4. RED — tests puros de `orden_de_una_seccion` con y sin flags, con la regresión de #244 (`-v` y `ON_ERROR_STOP=1` como dos argv): `orden_de_una_seccion_siempre_lleva_on_error_stop`, `orden_de_una_seccion_puede_ir_sin_on_error_stop`.
- [x] T5. RED — tests con motor (doble de cliente con argv registrado): `on_error_stop_no_se_inyecta_en_la_seccion_de_globals` (globals + `base1`/`base2`) y `on_error_stop_se_inyecta_en_el_volcado_de_una_sola_base`.
- [x] T6. GREEN — `retener_la_primera_seccion` y `PrimerTramo`; `TOPE_DEL_PRIMER_TRAMO` documentado; `SeccionDelVolcado` con `tope`/`entregados` y corte entre líneas.
- [x] T7. GREEN — `orden_de_una_seccion(plantilla, base, con_on_error_stop)` y uso en `ejecutar_por_secciones`: primera sección según el tramo, secciones tras `\connect` siempre con flags; continuación encadenada solo si el tramo se cortó por el tope.
- [x] T8. GREEN — retirada de la decisión por posición (`base_del_volcado` / `debe_inyectar_on_error_stop`) y doc-comments alineados en `src/engine/restauracion.rs`.
- [x] T9. Verificación — `just check` (fmt + clippy + test del workspace) en verde.
- [x] T10. Verificación — tests con motor contra podman en verde (18 passed).
- [x] T11. Docs — delta aplicado a `openspec/specs/restauracion/spec.md` (política, porqué y los cuatro escenarios, en las dos copias del bloque duplicado).
- [x] T12. Docs — `docs/ARQUITECTURA.md:62` y la cláusula de `AGENTS.md:111` actualizados a la política por estructura; `docs/FEATURE-065-on-error-stop-por-estructura.md`.
- [x] T13. PR `feature/246-on-error-stop-single-dump` → `development` con `Closes #246` y CI en verde (#249, merge `bfb40a9`; CI entero verde, incluido `E2E (docker)` en 22m56s).
- [x] T14. Auditoría @rust-reviewer del diff: dos rondas, veredicto final «APTO CON CAMBIOS» con los 4 hallazgos aplicados —composición del tramo sin copia + pruebas puras del camino de bytes, cota real del tope + línea en curso, e2e con el error de SQL real, delta archivado máquina-legible—.

## Verificación

- `just check` en verde: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test --locked --workspace`.
- Suite del workspace: **1005 tests, 0 fallos, 48 ignored**.
- Tests con motor contra podman (`DOCKER_HOST` al socket de podman, `KESTO_MASTER_KEY` de relleno): **18 passed**, incluidos los dos de `ON_ERROR_STOP` por sección.
- `just check-spec` en verde (change proposal activo durante el desarrollo).
- **CI del PR #249 todo en verde**, incluido `E2E (docker)` en **22m56s**: `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` pasa con el error de SQL real.
- `openspec validate --specs`: **27/27** válidos.
- `openspec validate --archived` del change: válido, sin «No deltas found».

## Riesgos

- **Globals mayores que el tope (1 MiB).** La sección se trata como de base, sus `CREATE ROLE`/`CREATE DATABASE` chocan con el destino y la restauración falla en voz alta. Es el lado fail-closed deliberado; queda documentado en el spec y en la feature.
- **Memoria.** La retención añade un tramo de hasta el tope (1 MiB) más la línea en curso por restauración, constante y acotada; no crece con el tamaño del volcado.
- **Regresión de #244.** Los flags siguen yendo como dos argv separados; lo cubren los tests puros y el de motor.
- **Duplicación del spec.** `openspec/specs/restauracion/spec.md` arrastra dos bloques con los mismos escenarios; este plan los deja coherentes pero **no** los deduplica (follow-up aparte).
