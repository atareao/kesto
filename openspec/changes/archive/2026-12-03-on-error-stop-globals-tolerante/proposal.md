# Proposal — Distinguir la sección de globals por la estructura del volcado, no por su posición

Issue: #246

## Qué pasa hoy

El change `2026-12-03-ON_ERROR_STOP_SINGLE_DUMP` decidió inyectar `-v ON_ERROR_STOP=1` en **todas** las secciones, globals incluida, con el argumento de que con `pg_dumpall --clean --if-exists` sus `CREATE ROLE`/`CREATE DATABASE` son idempotentes sobre destino limpio. El e2e `copia_y_restauracion_global_de_postgresql_reparte_cada_base_en_la_suya` lo desmintió: la sección de globals termina con `ERROR: role "postgres" already exists` y la restauración acaba en `failed`.

Comprobado a mano contra `postgres:16-alpine`, con `psql -v ON_ERROR_STOP=1`:

- volcado global **sin** `--clean` → falla en `CREATE ROLE postgres` («already exists»);
- volcado global **con** `--clean --if-exists` → falla en `DROP ROLE IF EXISTS postgres` («current user cannot be dropped»).

Conclusión: la sección de globals **no tolera** `ON_ERROR_STOP` al restaurar como `postgres`, ni con destino limpio.

Ese intento no está en `development`: en el árbol actual la decisión se toma **por posición** —la primera sección corre sin flags—, y esa regla no distingue la sección de globals de un `pg_dumpall` de la única sección de un `pg_dump` de una sola base. Por eso **#246 sigue abierto**: un dump de una sola base corre sin flags y un error de SQL se da por bueno, con `psql` saliendo con `0`.

## Decisión

Distinguir la sección de globals **por la estructura del volcado**, no por su posición ni por la cabecera que escribe el productor: un `pg_dumpall` emite un `\connect` de primer nivel al terminar la sección de globals; un `pg_dump` de una sola base no emite ninguno.

El motor retiene en memoria un tramo acotado de la **primera** sección (tope 1 MiB):

- si en ese tramo aparece una frontera `\connect` de primer nivel → es la sección de globals → se ejecuta **sin** `ON_ERROR_STOP`;
- si se alcanza el tope o el fin del volcado sin frontera → es una sección de base (típicamente la única de un dump de una sola base) → se ejecuta **con** `ON_ERROR_STOP=1`;
- las secciones siguientes (las que abre un `\connect`) siempre con `ON_ERROR_STOP=1`.

El tramo retenido se entrega a `psql` antes de seguir con el resto de la sección, en orden y sin duplicar ni perder bytes: la retención es solo la ventana de decisión, no una materialización del volcado.

Fail-closed: si un clúster tuviera globals mayores que el tope, esa sección se trataría como de base, chocaría y la restauración fallaría en voz alta, nunca se daría por buena. Memoria acotada al tope + el búfer del puente; sin ficheros temporales.

## Impacto

- **Spec de restauración** (`openspec/specs/restauracion/spec.md`): el párrafo de política de `ON_ERROR_STOP` del Requirement «La restauración ignora los metacomandos del volcado» (línea 218) y el escenario `La sección de globals de un volcado global se ejecuta sin ON_ERROR_STOP` (línea 255) se sustituyen por la regla del tramo retenido. Delta en `specs/restauracion/spec.md`.
- **`src/engine/restauracion.rs`**: la retención acotada del tramo de la primera sección y la función pura que decide sobre él; `orden_de_una_seccion` pasa a recibir si la sección lleva flags; se retira la decisión por posición (`base_del_volcado` en `development`, `debe_inyectar_on_error_stop` en el intento de la rama) y los doc-comments se alinean.
- **Docs**: el párrafo de `docs/ARQUITECTURA.md:62` que deja el dump de una sola base como «hueco spec↔código heredado de #175, pendiente de decisión en #246», la cláusula equivalente de `AGENTS.md:111` y el doc de la feature.
- Sin cambios de API, esquema SQLite, panel ni de comportamiento observable fuera del `argv` de `psql` por sección.

## Alternativas descartadas

- **Inyectar `ON_ERROR_STOP` también en globals** (decisión del change anterior): rota. La evidencia de arriba muestra que la sección falla con y sin `--clean --if-exists` al restaurar como `postgres`; el e2e lo reproduce.
- **Decidir por la cabecera del productor** (`-- PostgreSQL database cluster dump`): es una heurística sobre un comentario, no sobre la estructura. El texto cambia entre versiones y modalidades de `pg_dumpall`, y un volcado editado, filtrado o generado por otra herramienta la invalida sin que nada lo delate.
- **Excepción por posición** (la primera sección siempre sin flags): es lo que hay hoy y deja #246 abierto; la única sección de un dump de una sola base también es la primera.
- **Materializar el volcado para inspeccionarlo antes de restaurar**: contradice la restricción de streaming en memoria y sin ficheros temporales.

## Riesgos

- **Globals mayores que el tope (1 MiB)**: la sección se trata como de base, sus `CREATE ROLE`/`CREATE DATABASE` chocan con el destino y la restauración falla en voz alta. Es el lado fail-closed deliberado: nunca se da por buena una restauración a medias. El caso queda documentado.
- **Memoria**: la retención añade hasta 1 MiB por restauración en curso, acotado y constante; no crece con el tamaño del volcado. El tope y el búfer del puente son el techo.
