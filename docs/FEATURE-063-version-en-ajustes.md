# FEATURE-063 — Versión del backend en /ajustes vía sesión autenticada

> Issue: #240 · PR: #242 · Change OpenSpec: `2026-12-01-version-sesion-ajustes` (archivado) · Plan: `plans/PLAN-063-COMPLETED.md`

## Qué es

La pantalla de **Ajustes** vuelve a mostrar la versión del backend, que SEC-21 había dejado huérfana: desde el endurecimiento (issue #168), `GET /api/v1/health` ya no publica `version` ni `auth_mode` en `data` (test guardia `la_salud_no_debe_incluir_version_auth_mode`, `src/api/health.rs:134`), así que el item «Versión» quedaba vacío. La versión viaja ahora por el canal **autenticado** `GET /api/v1/auth/session`.

## Ficheros implicados

| Fichero | Cambio |
|---|---|
| `src/api/auth.rs` | la respuesta de sesión añade `version: env!("CARGO_PKG_VERSION")` en `data` (modo OIDC) |
| `src/api/mod.rs` | tests: `la_sesion_incluye_la_version_del_binario`, `la_sesion_sin_cookie_no_filtra_la_version` |
| `ui/src/pages/ajustes.tsx` | item «Versión» pinta `sesion?.version ?? '—'` (antes leía `salud.data.version`) |
| `ui/src/services/api/types.ts` | `Health` pierde `version`; `Sesion` gana `version: string` obligatoria |
| `ui/src/pages/ajustes.test.tsx` · `types.test.ts` · `SoloConSesion.test.tsx` | fixtures y aserciones alineados con el contrato nuevo |
| `openspec/specs/auth/spec.md` · `openspec/specs/ui/spec.md` | deltas MODIFIED archivados desde el change |

## Cómo funciona

- **Con sesión (modo OIDC):** `GET /api/v1/auth/session` contesta `200` con `sub`, `email` y `version` (la del binario que sirve la petición —misma imagen que el panel—). El panel pinta ese valor en Ajustes.
- **Sin cookie:** `401` con la envoltura y `data` sin `version` (guardia: `la_sesion_sin_cookie_no_filtra_la_version`).
- **Modo `Disabled`:** la spec base NO declara las rutas `/api/v1/auth/*` —el `404` es la señal de modo que usa el panel—, así que no hay sesión ni versión; Ajustes pinta «—».

## Variables / config

Ninguna nueva. La versión sale de `CARGO_PKG_VERSION` (la de `Cargo.toml`, fijada por `release-prepare` con vampus).

## Despliegue

Merge a `development` → PR a `main` → release automática (tag v*) → imagen `ghcr.io/atareao/kesto:latest` → `docker compose pull && up -d` en el stack de producción.

## Decisiones

1. **Canal sesión, no endpoint nuevo**: `useSesion` ya es la consulta que el panel hace al montar; añadir `version` ahí evita una segunda petición y un endpoint para un campo.
2. **Fuente `env!("CARGO_PKG_VERSION")`**: la del binario, no configuración ni build de la UI.
3. **Versión solo en sesión OIDC**: en `Disabled` no hay sesión (v1 del design lo asumía mal; corregido antes del GREEN).
4. **`/health` intacto**: contrato público sin versión, guardia de SEC-21 permanente.

## Follow-ups (no bloqueantes)

- Limpieza futura: `Health.auth_mode?` sigue en `ui/src/services/api/types.ts` aunque `/health` ya no lo publica ni nadie lo lee (SEC-21) — retirar con su fixture.
- Aserción explícita del marcador «—» en modo `disabled` en `ajustes.test.tsx` (hoy se ejercita de forma indirecta).
