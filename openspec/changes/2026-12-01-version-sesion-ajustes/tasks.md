# Tasks — 2026-12-01-version-sesion-ajustes

> Artifact: `tasks` (spec-driven). Dependencias: `proposal` (done), deltas `specs/auth/spec.md` y `specs/ui/spec.md`, `design.md` (done, corregido: versión solo en sesión OIDC).

## Implementation Checklist

- [ ] **RED** — Backend: prueba de que `GET /api/v1/auth/session` con cookie válida incluye `data.version` con el literal de `CARGO_PKG_VERSION` en el router OIDC (falla con `data.version: null`).
- [ ] **RED** — Backend: guardia — sin cookie la respuesta es `401` con la envoltura y `data` sin `version` (pasa ya: `la_sesion_sin_cookie_no_filtra_la_version`).
- [ ] **RED** — Backend: guardia de regresión — `la_salud_no_debe_incluir_version_auth_mode` sigue pasando (`/health` sin `version` ni `auth_mode`).
- [ ] **RED** — UI: `ajustes.test.tsx` mockea `useSesion` con `version: '9.9.9-test'` y espera que se pinte; el mock de salud ya no trae `version` (falla: el item «Versión» sale vacío).
- [ ] **GREEN** — Backend: añadir `version: env!("CARGO_PKG_VERSION")` a la construcción de la respuesta de sesión (modo OIDC). En `Disabled` no hay sesión y no se sirve versión.
- [ ] **GREEN** — UI: `ajustes.tsx` pinta `sesion.data.version` con tolerancia a su ausencia (modo `Disabled`: item vacío o marcador neutro); `types.ts` quita `version` de `Health` y la añade al tipo de sesión; limpiar fixtures (`types.test.ts`, `SoloConSesion.test.tsx`).
- [ ] **REFACTOR** — `just check` completo (fmt, clippy `-D warnings`, `cargo test --locked --workspace`); en `ui/`: `pnpm run lint`, `npx tsc --noEmit`, `pnpm test`.
- [ ] **SPEC** — Validar el change (`openspec validate`), archivar (`openspec archive 2026-12-01-version-sesion-ajustes`), `git mv plans/PLAN-063.md plans/PLAN-063-COMPLETED.md` y crear `docs/FEATURE-063-version-en-ajustes.md`.
