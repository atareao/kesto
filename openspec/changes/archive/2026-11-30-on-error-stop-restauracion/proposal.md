# Proposal — Detectar errores de SQL dentro de una sección de restauración PostgreSQL (ON_ERROR_STOP)

## Why

Issue #175. Hoy la restauración de un target PostgreSQL usa `psql -X` por sección, y `psql` **sin** `ON_ERROR_STOP` sale con código `0` ante un error de SQL, de modo que una sección cuyas sentencias fallaron se da por buena y la restauración queda en `success` con datos a medias. `mariadb` y `sqlite3` ya fallan ante errores de SQL (código de salida ≠ 0); el bug es exclusivo de `psql`. El spec vivo declara este límite a propósito (`openspec/specs/restauracion/spec.md:218`) y su cierre se asigna a este issue.

## What Changes

- **`src/engine/restauracion.rs`**: `ejecutar_una` añade `-v ON_ERROR_STOP=1` al orden de ejecución de cada sección PostgreSQL, para que cualquier error de SQL dentro de una sección produzca código de salida ≠ 0 y la restauración entera pase a `failed`.
- **Volcado de una sola base (`pg_dump`)**: al ejecutarse sobre una base con tablas existentes, `CREATE TABLE`/`CREATE DATABASE` chocan. Se usa `pg_dump --clean --if-exists` cuando se restaura sobre una base existente, para que `DROP TABLE IF EXISTS` / `DROP DATABASE IF EXISTS` limpie el destino antes de recrearlo.
- **Volcado global (`pg_dumpall`)**: `CREATE DATABASE` / `CREATE ROLE postgres` emiten errores sobre destino con bases existentes (y `DROP DATABASE template1`/`DROP ROLE postgres` fallan siempre). Con destino limpio —el caso canónico, que el e2e ya limpia antes de restaurar—, la sección de globals se ejecuta sin `ON_ERROR_STOP` (tolerante) y cada sección de base posterior se ejecuta con `ON_ERROR_STOP=1`.
- **Tests**: nuevo escenario vitest/E2E con volcado que incluye un error de SQL en una sección, verificando que la restauración quede en `failed`; y escenario de volcado limpio sobre destino limpio que sigue restaurando.
- **Spec vivo**: se elimina el párrafo del límite «por ahora» en el requisito «La restauración ignora los metacomandos del volcado» y se declara la nueva garantía.

**BREAKING**: ninguno en contrato de API; cambia el comportamiento de éxito/fallo de la restauración PostgreSQL ante errores de SQL dentro de una sección.

## Capabilities

### New Capabilities

- `restauracion/on-error-stop`: detección de errores de SQL dentro de una sección de restauración PostgreSQL mediante `ON_ERROR_STOP=1`, tolerancia de la sección de globals en volcados globales, y uso de `--clean --if-exists` para el volcado de una sola base sobre destino existente.

### Modified Capabilities

- `restauracion`: el requisito «La restauración ignora los metacomandos del volcado» pasa de «los errores de SQL dentro de una sección NO SHALL detectarse por ahora» a «cualquier error de SQL dentro de una sección SHALL hacer fallar la restauración entera».

## Impact

- Código: `src/engine/restauracion.rs` (`ejecutar_una`, `ejecutar_por_secciones`, plantilla de `Reparto::PorSeccionesDePostgres`), `src/engine/troceador.rs` (sólo si fuera necesario para preservar `\.` de COPY; se verifica), `src/motor/servidor.rs` (sin cambios previstos), `tests/e2e/escenarios.rs` (nuevo escenario de error en sección), `ui/src/pages/restauraciones.tsx` (ya muestra `error_message`; sin cambios de contrato).
- Especificaciones: delta en `openspec/specs/restauracion/spec.md`.
- Operación: sin cambios de configuración ni de despliegue. El `pg_dumpall --clean --if-exists` y `-v ON_ERROR_STOP=1` se usan sobre clientes `psql` que ya superan la precondición `\restrict` (≥ 13.22).
