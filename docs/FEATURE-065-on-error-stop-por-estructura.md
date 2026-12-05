# FEATURE-065 — `ON_ERROR_STOP` por estructura: globals tolerante, sección de una sola base estricta

Plan: `plans/PLAN-065-COMPLETED.md` · Issue: #246 · Change OpenSpec: `2026-12-03-on-error-stop-globals-tolerante` · Cierra el hueco documentado en `docs/FEATURE-064-fix-argv-on-error-stop.md`

## Qué es

La restauración por secciones de PostgreSQL inyecta `-v ON_ERROR_STOP=1` —dos argv separados, #244— en cada sección para que un error de SQL no pase inadvertido con `psql` saliendo con `0`. La **única** excepción es la sección de globals de un `pg_dumpall`, que no tolera los flags al restaurar como `postgres`: sin `--clean` choca con `role "postgres" already exists` y con `--clean --if-exists` con `DROP ROLE IF EXISTS postgres` («current user cannot be dropped»), verificado con `postgres:16-alpine`.

Hasta #246 esa excepción se decidía **por posición** —la primera sección siempre sin flags—, lo que dejaba sin proteger la única sección de un `pg_dump` de una sola base. Ahora se decide **por estructura**: si el tramo retenido de la primera sección contiene una frontera `\connect` de primer nivel, es globals y va sin flags; si no, es una sección de base y va con ellos. La sección única de un dump de una sola base deja de ser un hueco spec↔código.

## Ficheros implicados

- `src/engine/restauracion.rs` — `TOPE_DEL_PRIMER_TRAMO` (:1310), `PrimerTramo` (:1318), `retener_la_primera_seccion` (:1346), `orden_de_una_seccion` (:995), `SeccionDelVolcado` (:1558) y el reparto en `ejecutar_por_secciones` (:1168). Doc-comments de `ON_ERROR_STOP` y de la tolerancia por estructura alineados.
- `src/engine/restauracion.rs` (tests) — tests puros de la decisión y de `orden_de_una_seccion` con/sin flags, y dos tests con motor que registran el argv de cada sección: `on_error_stop_no_se_inyecta_en_la_seccion_de_globals` y `on_error_stop_se_inyecta_en_el_volcado_de_una_sola_base`.
- `openspec/specs/restauracion/spec.md` — política del tramo retenido en el Requirement «La restauración ignora los metacomandos del volcado» y los cuatro escenarios, aplicados también a la copia duplicada del bloque.
- `docs/ARQUITECTURA.md`, `AGENTS.md` — párrafo y cláusula de `ON_ERROR_STOP` actualizados: globals sin flags, todo lo demás con flags, decisión por estructura.

## Cómo funciona

- **`TOPE_DEL_PRIMER_TRAMO`** (`1024 * 1024`) es el **tope** de la retención de la primera sección para clasificarla: el corte es **entre líneas**, así que lo retenido cabe en el tope más la línea en curso, no en 1 MiB exactos. Los globals de un clúster pelado rondan cientos de bytes, así que 1 MiB es margen de sobra; el tope acota la memoria y no crece con el tamaño del volcado.
- **`retener_la_primera_seccion`** drena una `SeccionDelVolcado` sin guarda delante y con `tope: Some(tope)` mediante `read_to_end`. El lector corta en la primera de tres cosas —frontera, fin del volcado o tope— y devuelve un **`PrimerTramo`**: los bytes de contenido (sin la guarda `\restrict` y sin la línea de la frontera) más la bandera `es_globals`, que es `acabada && !fin_del_volcado`. Frontera → globals; fin del volcado o tope sin frontera → sección de base. El `tope` es parámetro y no la constante para poder probar el corte sin un mebibyte de datos.
- **`orden_de_una_seccion(plantilla, base, con_on_error_stop)`** añade la base como valor de `-d` y, solo si `con_on_error_stop`, empuja `-v` y `ON_ERROR_STOP=1` como **dos argv separados** (#244). El `env` se copia de la plantilla: cada sección es un `exec` distinto que necesita la credencial. La tolerancia es un parámetro, no una constante, porque ya no depende de la posición.
- **`SeccionDelVolcado`** lleva `tope: Option<usize>` y `entregados: usize`. El corte por tope se comprueba **entre líneas** —con lo pendiente ya vaciado— y devuelve un fin de fichero **sin** marcar `acabada`: la sección no terminó, se cortó la retención. Así el tramo retenido acaba en un borde de línea y la continuación que lo completa empieza justo ahí, sin partir ninguna sentencia. `entregados` cuenta lo que sale por `buf`, no lo que se leyó del volcado, porque el tope acota la memoria de la retención.
- **Continuación encadenada solo si el tramo se cortó por el tope.** `ejecutar_por_secciones` compone la entrada de la primera orden con la guarda `\restrict` y el tramo retenido, y encadena una continuación solo cuando `!tramo.es_globals && !fin_del_volcado`. Si el tramo terminó en frontera (globals) o en el fin del volcado, la continuación **nace inerte** (`acabada: true`) y entrega un fin de fichero sin tocar el volcado: así la primera orden no se traga la sección siguiente.
- **Secciones del bucle.** Cada sección que abre un `\connect` valida que el nombre de base no tenga forma de cadena de conexión (`parece_cadena_de_conexion`) y falla sin ejecutar esa sección ni las siguientes si la tiene; su orden se compone con `con_on_error_stop = true`, incondicionalmente. La base de la primera sección no se valida: la elige el operador.

## Verificación

- `just check` en verde: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` y `cargo test --locked --workspace`.
- Suite del workspace: **1005 tests, 0 fallos, 48 ignored**.
- Tests con motor contra podman (`DOCKER_HOST` al socket de podman, `KESTO_MASTER_KEY` de relleno ≥ 32 caracteres): **18 passed**, incluidos los dos que registran el argv por sección.
- **E2E global de PostgreSQL verde en el CI del PR #249** (`E2E (docker)`, 22m56s): `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` pasa con el error de SQL real; es el escenario que destapó el intento de inyectar los flags en globals.

## Variables/config

Ninguna: sin cambios de API, esquema SQLite, configuración ni panel. El único cambio observable es el `argv` de `psql` por sección.

## Despliegue

Entregado: entró con el PR #249 (`feature/246-on-error-stop-single-dump` → `development`, merge `bfb40a9`). Sin migraciones ni cambios de configuración; no requiere intervención del operador.

## Decisiones

- **D1. Decisión por estructura, no por posición ni por cabecera.** Un `pg_dumpall` emite un `\connect` de primer nivel al terminar globals; un `pg_dump` de una sola base no emite ninguno. La posición no distingue ambos casos y la cabecera (`-- PostgreSQL database cluster dump`) es un comentario que un volcado editado o de otra versión invalida sin que nada lo delate.
- **D2. Tramo retenido acotado, no materialización.** Se retiene un tramo de la primera sección acotado por un tope de 1 MiB —cortado entre líneas, así que cabe en el tope más la línea en curso— y se entrega al `stdin` en orden; el resto de la sección sigue por una continuación en la misma posición. Sin ficheros temporales y con memoria acotada al tope más la línea en curso y el búfer del puente.
- **D3. Fail-closed en el tope.** Una primera sección que supera 1 MiB sin frontera se clasifica como de base y la restauración falla en voz alta si sus sentencias chocan, nunca se da por buena.
- **D4. La tolerancia es un parámetro.** `orden_de_una_seccion` recibe `con_on_error_stop`; los flags siguen yendo como dos argv separados (#244), con test que lo exige.

## Follow-ups

- **Duplicación de escenarios en el spec.** `openspec/specs/restauracion/spec.md` arrastra dos bloques con los mismos escenarios (bajo «La restauración ignora los metacomandos del volcado» y bajo «La restauración exige un cliente `psql` que honre `\restrict`»). Aquí se mantienen coherentes; deduplicarlos es un cambio aparte.
- **Tope de 1 MiB.** Un clúster con globals mayores que el tope haría fallar la restauración en voz alta (fail-closed). No se ha visto en la práctica —los globals de un clúster pelado rondan cientos de bytes—; si apareciera, la salida sería subir el tope con su justificación, no relajar la clasificación.
- **`pg_dumpall -g` (solo globals) ahora falla.** Un volcado que solo trae la sección de globals y ningún `\connect` no tiene frontera que lo delate, así que se clasifica como sección de base y, al reejecutarse sobre un destino que ya tiene el rol `postgres`, falla con `role "postgres" already exists`. Kesto no produce ese volcado —`src/engine/extraccion.rs` arma `pg_dumpall -U`, no `pg_dumpall -g`—, pero antes se restauraba. Es el precio de decidir por estructura y del lado fail-closed.
- **Un volcado truncado cambia la clase de fallo.** Ahora se detecta al retener la primera sección («no se pudo leer el volcado … antes de restaurarlo»), no como `EntradaNoEntregada` durante el primer `exec`. Cambia la clase del fallo, no el desenlace: la restauración acaba en `failed` igual.
