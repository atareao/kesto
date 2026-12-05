# PLAN-064 — Fix: `-v ON_ERROR_STOP=1` llega a psql como un solo argv (e2e global PostgreSQL en rojo)

Issue de entrada: #244 (https://github.com/atareao/kesto/issues/244), asignado a atareao.
Change OpenSpec: `2026-12-01-fix-argv-on-error-stop` (`skip_specs: true` — fix de cumplimiento del spec vivo ya aprobado).
Bloqueante de: release v0.22.0 (PR #243, development→main, E2E (docker) en rojo 2/2).

## Objetivos

- G1. La restauración por secciones de PostgreSQL vuelve a pasar el e2e `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` (CI «E2E (docker)» en verde).
- G2. El argv de `psql` recibe `-v` y `ON_ERROR_STOP=1` como elementos separados; ninguna opción del motor lleva espacios incrustados en un argv.
- G3. La prueba unitaria `on_error_stop_se_inyecta_en_secciones_de_base` exige las fronteras de argv (doble que registra los argumentos uno por línea) y caza esta clase de regresión sin depender del e2e.
- G4. `just check` en verde; CI completo del PR en verde; documentación actualizada (ARQUITECTURA/AGENTS ya no dicen que los errores SQL «no se detectan»).
- G5. Desbloquear y publicar v0.22.0: merge de #243, tag, release.yml, despliegue en co1 y verificación de /ajustes.

## Mapa técnico

- `src/engine/restauracion.rs:1186` — `orden.cmd.push("-v ON_ERROR_STOP=1")` (UN elemento) → dos elementos: `"-v"` y `"ON_ERROR_STOP=1"`. Es el único punto del motor con un espacio incrustado en un argv (`rg '\.cmd\.push\(' src/`).
- `src/engine/restauracion.rs:3792-3863` — `GUION_DEL_DOBLE_CON_ARGS` y `on_error_stop_se_inyecta_en_secciones_de_base`: registrar los argumentos uno por línea (`printf '%s\n' "$@"`) y asertar líneas exactas `-v` y `ON_ERROR_STOP=1`.
- `docs/ARQUITECTURA.md:62` y `AGENTS.md:111` — párrafos heredados que dicen «los errores de SQL dentro de una sección aún no se detectan (#175)»: quedaron desfasados con el change archivado `2026-11-30-on-error-stop-restauracion`; actualizarlos al estado real (se detectan con ON_ERROR_STOP; argv corregido en #244).

## Decisiones

- D1. Sin delta de spec: el spec vivo (`openspec/specs/restauracion/spec.md:218`) ya manda «SHALL ejecutarse con -v ON_ERROR_STOP=1»; el código es quien no lo honra. Fix de cumplimiento, change con `skip_specs: true` (precedente: `2026-11-29-corregir-advisory-curve25519` / PLAN-062).
- D2. La corrección es dos `push` separados; NO `-vON_ERROR_STOP=1` pegado (también válido para psql, pero el argv separado es la forma canónica y la que el test exige).
- D3. El doble de la prueba pasa a registrar args uno por línea: `echo "$@"` unido por espacios es ciego a la frontera de argv — causa por la que el unit dio verde con el código malo.
- D4. Los dos tests `#[ignore]` del motor corren en local contra podman (`DOCKER_HOST=unix:///run/user/1000/podman/podman.sock`, `KESTO_MASTER_KEY` de relleno ≥ 32 caracteres) durante el ciclo RED/GREEN; el CI no los ejecuta y el e2e de CI es la red de seguridad.
- D5. Con el argv corregido, el e2e destapó una segunda capa del mismo bloqueo: en un `pg_dumpall` real (verificado contra `postgres:18-alpine`), el `CREATE DATABASE` de la base *siguiente* viaja en la **cola de la sección anterior** —el `CREATE DATABASE pruebas` cae en la sección `postgres`—, así que con `ON_ERROR_STOP=1` activo el destino debe estar limpio de **todas** las bases que el volcado recrea. El escenario solo borraba `almacen_a`/`almacen_b` y dejaba viva `pruebas` (la `POSTGRES_DB` del contenedor); se completa la limpieza (`["almacen_a", "almacen_b", BASE]`) en el propio escenario, que es la premisa «destino limpio» del change archivado `2026-11-30-on-error-stop-restauracion`. No se toca el motor ni se relaja #175.

## Tareas (TDD)

- [x] T1. RED — `GUION_DEL_DOBLE_CON_ARGS` escribe los args uno por línea; `on_error_stop_se_inyecta_en_secciones_de_base` aserta líneas exactas `-v` y `ON_ERROR_STOP=1` en la última sección. Ejecutarla con motor local (podman) y verificar que FALLA con el código actual.
- [x] T2. GREEN — separar el push en dos elementos en `ejecutar_por_secciones`; la prueba T1 pasa con motor local.
- [x] T3. E2E local — `cargo test --locked --features e2e --test e2e copia_y_restauracion_global_de_postgresql` en verde (la prueba que está roja en CI).
- [x] T4. Puertas — `just check` (fmt/clippy/test del workspace) en verde; sin warnings.
- [x] T5. Docs — actualizar los párrafos desfasados de `docs/ARQUITECTURA.md` y `AGENTS.md` (#175 detectado; argv corregido).
- [ ] T6. PR `feature/244-psql-on-error-stop-argv` → development con CI completo en verde (incluido «E2E (docker)»); merge.
- [x] T7. Auditoría @rust-reviewer del diff. *(Aprobado salvo un hallazgo documental ALTO: la cláusula de `docs/ARQUITECTURA.md` daba por cubierto el volcado de una sola base, cuya única sección corre sin `ON_ERROR_STOP` — hueco spec↔código heredado de #175. Corregido el párrafo y abierto el issue de seguimiento **#246**; sin cambios de código.)*
- [x] T8. Release: verificar que #243 re-corre CI en verde, merge, tag v0.22.0, release.yml publica imagen, despliegue en co1 y verificación de /ajustes. *(Release publicada; imagen verificada por digest de manifiesto (0.22.0/0.22/latest → sha256:f36bc6c2…); /api/v1/health 200; confirmación visual de /ajustes delegada al operador (login OIDC).)*
- [x] T9. Cierre: `openspec archive 2026-12-01-fix-argv-on-error-stop`, renombrar plan a `PLAN-064-COMPLETED.md` (`git mv`), `docs/FEATURE-064-fix-argv-on-error-stop.md`, actualizar `HANDOFF.md`. *(El `HANDOFF.md` es relevo local y no se versiona.)*

## Riesgos

- El e2e local depende de podman y de las imágenes (`postgres:18-alpine`, `seaweedfs`): si alguna falta, el pull es la primera causa de fallo, no el código.
- `release-prepare` puede quedar «skipped» tras el merge a main; el tag `v*` dispara release.yml igualmente (ocurrió en la v0.21).
- Si release.yml falla transitorio (curl/sccache): `gh run rerun <id> --failed`.
