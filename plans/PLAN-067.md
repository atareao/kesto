# PLAN - SEC-19 / SEC-20 / SEC-21 (TDD Campaign)

## Overview

SEC-19, SEC-20 y SEC-21 son tres cambios de seguridad/calidad del servicio de kesto. SEC-19 añade paginación a los listados de la API (targets, repositories, jobs, tokens) con contrato `Data::Paginated(PaginatedResponse<...>)`, límite por defecto 50 y máximo 200. SEC-20 fija todas las referencias `uses:` de los workflows de GitHub a SHA-40 para cadenas de suministro inmutables. SEC-21 verifica que el endpoint `/health` no fuga metadatos (versión ni modo de autenticación) y declara únicamente el modo de autenticación.

## SEC-19 — Paginación de listados

- **GOAL:** Add pagination to targets/repositories/jobs/tokens endpoints
- **SPEC CONTRACT:** The four endpoints must return `Data::Paginated(PaginatedResponse<...>)` with `{items, total, limit, offset, next_page}`
- **DEFAULT LIMIT:** 50, **MAXIMUM:** 200

### Tareas

- [ ] Modify tokens.rs listado function to add Query(ConsultaDelCable) + paginacion + PaginatedResponse wrapper (currently uses contenido(&vistas)? returning Data::Some)
- [ ] Ensure targets, repositories, jobs already have pagination implemented (verify targets.rs, repositories.rs, jobs.rs listado functions)
- [ ] Run tests to confirm GREEN

## SEC-20 — Acciones CI fijadas a SHA

- **GOAL:** Pin all `uses:` in .github/workflows/* to SHA-40

### Tareas

- [ ] Audit all @tag references in ci.yml, release.yml, release-prepare.yml
- [ ] Replace @tag with @<sha40> # <tag> format
- [ ] Add/check test to validate SHA format in workflows
- [ ] Run checks to confirm GREEN

## SEC-21 — /health sin fuga de metadatos

- **STATUS:** Already implemented (health.rs returns Data::Some(json!({})))
- **VERIFICATION:** Ensure cargo test passes with SEC-21 tests

### Tareas

- [ ] Verify tests la_salud_no_debe_incluir_version_auth_mode and la_salud_declara_el_modo_de_autenticacion pass

## Cierre

- [ ] Run just check verde
- [ ] Run just check-all verde
- [ ] Create docs/FEATURE-NNN-<slug>.md
- [ ] Archive change in openspec/specs/
- [ ] Open PR to development with Closes #168
