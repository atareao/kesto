---
# PLAN-001 — SEC-19 / SEC-20 / SEC-21 (Security Hardening Campaign)

## Overview
Close three low-severity findings (SEC-19, SEC-20, SEC-21) from campaign #168 under security-hardening campaign SEC-19/20/21:
- SEC-19: Pagination for list endpoints (`targets`, `repositories`, `jobs`, `tokens`) — default limit 50, max 200, server-side windowing via common wrapper.
- SEC-20: Pin all GitHub Actions `uses:` to SHA-40 commit SHAs (replace mutable tags).
- SEC-21: Public `/health` response must contain only `{status}`; remove `version` and `auth_mode` keys.

## SEC-19 — Paginación de listados (targets, repositories, jobs, tokens)
### Goal
Add server-side pagination (`limit`/`offset`) to the four list endpoints returning `Data::Paginated(PaginatedResponse<T>)` with fields `{items, total, limit, offset, next_page}`. Default limit 50, max 200. Keep existing contract compatibility where possible.

### Scope / Non-goals
- Only modify the `listado` handlers for `targets`, `repositories`, `jobs`, `tokens`.
- Use existing `ConsultaDelCable.paginacion()` extraction.
- Do NOT change persistence layer; slicing happens in query/mapping.

### Milestones
- M1: Add pagination to `tokens.listado` (currently missing Query & pagination).
- M2: Verify `targets.listado`, `repositories.listado`, `jobs.listado` already return `Data::Paginated` (they appear to already do; confirm).
- M3: Run `cargo test --locked` → GREEN.

### Tasks
- [ ] RED: Write failing contract tests for `GET /api/v1/targets?limit=...&offset=...` expecting plain array (current behavior). Already exist as `el_listado_de_targets_debe_responder_con_paginacion` (RED intentional).
- [ ] RED: Same for `repositories`, `jobs`, `tokens` lists.
- [ ] RED: Confirm `limit` validation (1..=200) and `offset>=0` via `ConsultaDelCable.paginacion()`.
- [ ] GREEN: Implement pagination in `tokens.listado`: extract `Query(consulta)`, compute `(limite, desplazamiento)=consulta.paginacion()?`, map rows, take slice, wrap in `Data::Paginated(PaginatedResponse::new(...))`.
- [ ] GREEN: Ensure `targets`, `repositories`, `jobs` listado already return `Data::Paginated` (verify code paths).
- [ ] REFACTOR: Unify pagination logic across endpoints; adjust UI panel consumption.
- [ ] Update `docs/DEFINITION.md §5` and feature docs contract.

### Risks
- Breaking consumers expecting flat arrays; document wrapper change.
- Off-by-one in next_page calculation.

## SEC-20 — Acciones CI fijadas a SHA
### Goal
Pin every `uses:` in `.github/workflows/*` to a full SHA-40 commit hash (e.g., `actions/checkout@<sha>`). Replace mutable tags like `@v7`, `@main` with `@<sha40> # <tag>` comment.

### Scope
- Audit all workflow YAML files: ci.yml, release.yml, release-prepare.yml.
- Identify non-SHA references.
- Resolve SHAs from git log.

### Milestones
- M1: List non-SHA `uses:` occurrences.
- M2: Resolve SHAs for affected actions.
- M3: Replace tags with `@<sha40> # <tag>` and add comments.
- M4: Run `just check-all` green.

### Tasks
- [ ] RED: Add/adjust CI check that fails if any `uses:` lacks a 40-hex SHA.
- [ ] RED: Execute check against current workflows → RED.
- [ ] GREEN: Resolve SHA for each action used in workflows.
- [ ] GREEN: Substitute `@tag` with `@<sha40> # <tag>`.
- [ ] REFACTOR: Document SHA-pin update procedure in `GIT_FLOW.md`.

### Risks
- Stale SHAs may become obsolete; retain tag in comment.

## SEC-21 — `/health` sin fuga de metadatos
### Goal
Public `/api/v1/health` must return only `{status}`; drop `version` and `auth_mode` keys from payload.

### Scope
- Modify `src/api/health.rs` handler to return `Data::Some(json!({}))` without embedding version/auth_mode.
- Existing tests cover this (already passing).

### Milestones
- M1: Trim health payload to `{status}`.
- M2: Run `cargo test --locked` → GREEN.

### Tasks
- [ ] RED: Test public health no longer includes `version`/`auth_mode`.
- [ ] GREEN: Cut payload to `{status}`.
- [ ] REFACTOR: Remove compose/docs probes depending on `version`/`auth_mode`.

## Cierre
- [ ] `just check` green over workspace.
- [ ] `just check-all` green before PR.
- [ ] Create `docs/FEATURE-NNN-<slug>.md` (feature doc for pagination).
- [ ] Archive change in `openspec/specs/sec-20-21-19-ci-tags-health-pagination/`.
- [ ] Open PR to `development` with `Closes #168`.
