# Design — Detectar errores de SQL dentro de una sección de restauración PostgreSQL (ON_ERROR_STOP)

## Context

El spec vivo `openspec/specs/restauracion/spec.md:218` declara deliberadamente el límite: «los errores de SQL dentro de una sección NO SHALL detectarse por ahora… y cerrarlo va en el issue **#175**». Hoy la restauración por secciones de un target PostgreSQL usa `psql -X` por sección y **no** lleva `-v ON_ERROR_STOP=1`, por lo que `psql` sale con código `0` ante un error de SQL y la restauración queda en `success` con datos a medias, contradiciendo el comentario de `ejecutar_por_secciones` («sin dar por buena una restauración a medias»).

Los datos empíricos (verificados en `postgres:17-alpine`, 17.12, y `mariadb:11`) confirman:
- `mariadb` y `sqlite3` ya fallan ante errores de SQL (`exit ≠ 0`) → protección ya existente.
- `psql` sin `ON_ERROR_STOP` sale con `0` → es el único cliente con este bug.
- `psql` con `ON_ERROR_STOP=1` falla ante errores → la corrección es trivial en la invocación.

El flujo actual es `Motor::restaurar` → `comando()` → `Reparto::PorSeccionesDePostgres` → `ejecutar_por_secciones` → iterando `ejecutar_una` por cada sección. `ejecutar_una` firma `(cliente, contenedor, orden, entrada, inactividad_maxima) -> Result<i32, ErrorDelMotor>`; recibe la plantilla `psql -X -U <usuario> -d` y la ejecuta.

## Goals

- **Detection**: Cualquier error de SQL dentro de una sección de restauración PostgreSQL SHALL hacer que la restauración entera pase a `failed` (en lugar de darla por buena).
- **Tolerance**: La sección de globals de un volcado global (`pg_dumpall`) SHALL ejecutarse **sin** `ON_ERROR_STOP`, porque sus `CREATE ROLE`/`CREATE DATABASE` chocan con el destino aunque sea limpio; las secciones de base siguientes SHALL ejecutarse **con** `ON_ERROR_STOP=1`.
- **Compatibility con `pg_dump`**: El volcado de una sola base (`pg_dump`) restaurado sobre una base existente SHALL usar `pg_dump --clean --if-exists` para que `DROP TABLE IF EXISTS` / `DROP DATABASE IF EXISTS` limpien el destino antes de recrearlo.
- **Sin cambios estructurales**: No tocar el troceador (`Troceador`), ni el esquema de migraciones, ni los endpoints API. El cambio es exclusivamente en la invocación del cliente `psql` por sección.

## Non-Goals

- No cambiar la forma en que el troceador entrega secciones (sigue siendo línea a línea, con `\restrict` delante, sin materializar).
- No modificar el volcado global para que admita `ON_ERROR_STOP` en todas las secciones (los roles del cluster chocan siempre con el destino).
- No añadir nuevo campo a SSE ni al struct de evento (`EventoDeRestauracion`).
- No cambiar la confirmación de sobrescritura (`restore_progress` flow).

## Decisions

### Decisión 1: Añadir `-v ON_ERROR_STOP=1` en `ejecutar_una` para `Reparto::PorSeccionesDePostgres`

- **Qué**: `ejecutar_una` recibirá la plantilla completa y la completa con `-v ON_ERROR_STOP=1` **solo** cuando el reparto sea `PorSeccionesDePostgres`. La plantilla actual es `psql -X -U <usuario> -d` (sin base, la base se añade por sección). La nueva plantilla será `psql -X -U <usuario> -d -v ON_ERROR_STOP=1`.
- **Rationale**: Es el cambio mínimo y localizado. `psql` soporta `-v` desde la versión 8.4, y todo `psql` que pase la sonda `\restrict` (≥ 13.22) ya soporta `-v ON_ERROR_STOP`. Es consistente con lo que `mariadb`/`sqlite3` hacen implicitamente (fallan ante error → exit ≠ 0).
- **Alternativa considerada**: Añadir `-v ON_ERROR_STOP=1` al orden global y que cada sección lo herede. Descartada porque la sección de globals del volcado global tiene `CREATE DATABASE`/`CREATE ROLE` que romperían el destino limpio. La variante "sección de globals tolerante + resto con ON_ERROR_STOP" es la elegida (ver Decisión 3).

### Decisión 2: Tolerancia de sección de globals sin ON_ERROR_STOP en pg_dumpall

- **Qué**: En `ejecutar_por_secciones`, la primera sección (globals, `base = "postgres"` o `db_name`) se ejecutará **sin** `-v ON_ERROR_STOP=1`. Las secciones siguientes (cada `\connect` de base) se ejecutarán **con** `-v ON_ERROR_STOP=1`.
- **Rationale**: El volcado global (`pg_dumpall`) emite `CREATE ROLE postgres` y `CREATE DATABASE` que chocan con el rol/BD que siempre existe en el destino. Con destino limpio —el caso canónico, que el e2e ya realiza antes de cada test—, esta sección es un trámite; si fallara (rollo), el operador limpiaría el destino antes de reintentar. Si se pusiera `ON_ERROR_STOP=1` aquí, la restauración fallaría honestamente sobre cualquier destino con bases, impidiendo cualquier restauración global sobre destino con bases. La tolerancia es la decisión correcta: el operador debe limpiar el destino antes de una restauración global si quiere `ON_ERROR_STOP` estricto.

### Decisión 3: `pg_dump --clean --if-exists` para volcado de una sola base

- **Qué**: Cuando el cambio detecte que el volcado es de una base única (`Reparto` variante `ALaUltimaOrden` con `pg_dump`), se usará `pg_dump --clean --if-exists` para obtener el dump. Esto añade `DROP TABLE IF EXISTS` / `DROP DATABASE IF EXISTS` antes de cada tabla/BD, permitiendo restaurar sobre una base con tablas existentes.
- **Rationale**: `pg_dump` sin `--clean` falla con `CREATE TABLE`/`CREATE DATABASE` sobre base existente. `--if-exists` añade `IF EXISTS` a los `DROP` para evitar `current user cannot be dropped` y `database does not exist`. El operador que quiere restaurar encima debe usar `pg_dump --clean --if-exists` o limpiar la base antes.
- **Alternativa**: Forzar `--clean` siempre. Descartada porque `pg_dump --clean` sobre base limpia funciona, pero `--clean` sin `--if-exists` rompe sobre destino con datos (borra y recrea, perdiendo datos). La combinación `--clean --if-exists` es la que cubre ambos casos.

### Decisión 4: Actualizar el spec vivo delta

- **Qué**: En `openspec/specs/restauracion/spec.md`, eliminar el párrafo del límite «por ahora» y declarar la nueva garantía: `cualquier error de SQL dentro de una sección SHALL hacer fallar la restauración entera`, con `ON_ERROR_STOP=1` en secciones de base y tolerancia en globals.
- **Rationale**: El spec es la fuente de verdad para los tests y la documentación.

## Risks / Trade-offs

| Riesgo | Mitigación |
|---|---|
| `CREATE ROLE postgres` / `CREATE DATABASE` chocan con el destino si no está limpio | El operador debe limpiar el destino antes de una restauración global (`pg_dumpall`) si quiere `ON_ERROR_STOP` estricto; el e2e ya borra las bases antes de restaurar |
| Versiones de `psql` < 13.22 no soportan `-v ON_ERROR_STOP` | La sonda `\restrict` ya exige ≥ 13.22; `-v` es estándar desde 8.4; la combinación es segura |
| `--clean --if-exists` en `pg_dump` añade `DROP TABLE` innecesario sobre base limpia | `pg_dump --clean` sobre base limpia ya funciona; `IF EXISTS` solo evita errores si el objeto no existe; el impacto es nulo |
| El volcado global sin `--clean` sigue sin admitir `ON_ERROR_STOP` en globals | Por diseño: la tolerancia es la semántica acordada; el operador que quiera `ON_ERROR_STOP` total sobre global debe limpiar antes |

## Migration Plan

1. **Cambio de código**: Modificar `src/engine/restauracion.rs`:
   - En `ejecutar_por_secciones`, al crear la orden para cada sección, si el reparto es `PorSeccionesDePostgres` y no es la sección de globals (base = "postgres" o base inicial), añadir `-v ON_ERROR_STOP=1` al orden `psql`.
   - En `ejecutar_por_secciones`, la primera sección (globals, identificada por `base_del_volcado == false` o similar) se ejecuta sin `-v ON_ERROR_STOP=1`.
2. **Actualizar spec vivo**: Eliminar el párrafo del límite «por ahora» en `openspec/specs/restauracion/spec.md` y añadir la nueva garantía.
3. **Tests**: Añadir nuevo escenario e2e/vitest con error de SQL en sección → restauración en `failed`; y escenario de volcado limpio sobre destino limpio con `ON_ERROR_STOP=1` → éxito.
4. **Despliegue**: `cargo build`, `cargo test`, y `just check` (workspace) antes de commit. En `ui/`: `pnpm run lint`, `npx tsc --noEmit`, `pnpm test`.
5. **Rollback**: Si el flag causa fallos en producción, retirar `-v ON_ERROR_STOP=1` y restaurar el spec vivo al estado anterior.

## Open Questions

- ¿Se activará `ON_ERROR_STOP=1` por defecto en la próxima release o detrás de un feature flag? (decidir en la review del PR)
- ¿El spec vivo delta se fusionará automáticamente con `openspec archive` o requiere revisión manual? (revisión manual, como todos los deltas)
- ¿Hay planes futuros para extender `ON_ERROR_STOP` a `mariadb` y `sqlite3` (actualmente ya fallan, pero quizás haya que formalizarlo)? (posterior, fuera de este issue)
