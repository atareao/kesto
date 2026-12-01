# Tasks — 2026-12-01-version-sesion-ajustes

> Artifact: `tasks` (spec-driven). Dependencias: `proposal` (done), deltas `specs/auth/spec.md` y `specs/ui/spec.md`, `design.md` (done).

## Implementation Checklist

- [ ] **RED** — Backend: prueba de que `GET /api/v1/auth/session` con cookie válida incluye `data.version` con el literal de `CARGO_PKG_VERSION`, en el router OIDC y en el router de desarrollo.
- [ ] **RED** — Backend: prueba de que sin cookie la respuesta es `401` con la envoltura y `data` sin `version`.
- [ ] **RED** — Backend: guardia de regresión — `la_salud_no_debe_incluir_version_auth_mode` sigue pasando (`/health` sin `version` ni `auth_mode`).
- [ ] **RED** — UI: `ajustes.test.tsx` mockea `useSesion` con `version` y espera que se pinte; verifica que `useSalud` ya no es la fuente.
- [ ] **GREEN** — Backend: añadir `version: env!("CARGO_PKG_VERSION")` a la construcción de la respuesta de sesión en ambos modos.
- [ ] **GREEN** — UI: `ajustes.tsx` pinta `sesion.data.version`; `types.ts` quita `version` de `Health` y la añade al tipo de sesión; limpiar fixtures (`ajustes.test.tsx`, `SoloConSesion.test.tsx`, `types.test.ts`).
- [ ] **REFACTOR** — `just check` completo (fmt, clippy `-D warnings`, `cargo test --locked --workspace`); en `ui/`: `pnpm run lint`, `npx tsc --noEmit`, `pnpm test`.
- [ ] **SPEC** — Validar el change (`openspec validate`), archivar (`openspec archive 2026-12-01-version-sesion-ajustes`), `git mv plans/PLAN-063.md plans/PLAN-063-COMPLETED.md` y crear `docs/FEATURE-063-version-en-ajustes.md`.
