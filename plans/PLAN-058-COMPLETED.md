# PLAN-058 — Panel en blanco al entrar (listados paginados)

- Issue: #222
- Change OpenSpec: `openspec/changes/panel-listados-paginados/`
- Rama: `feature/panel-listados-paginados` (desde `development`)
- Estado: completado (implementado y verificado en local; PR pendiente de fusión)
- Prioridad: alta — deja el panel inutilizable con sesión iniciada.

## Objetivo
Restaurar el panel autenticado de Kesto: los tres listados que SEC-19 convirtió en respuestas paginadas deben consumirse correctamente en el frontend, sin `TypeError` y sin dejar `#root` vacío.

## Diagnóstico (evidencia ya observada)
- Síntoma del usuario: con sesión iniciada solo se ve el fondo.
- Consola: `(e.data ?? []).filter is not a function` en `index-uh5ZAJsW.js:441` (`Sae`).
- Ordenador: `GET /api/v1/jobs` → `useTareas` (`ui/src/api/tareas.ts:5-7`) → `Sae` (`TablaDeTareasEnCurso`). El backend devuelve `Data::Paginated` (`src/api/jobs.rs:484-499`) = `{items,total,limit,offset,next_page}` (`src/api/response.rs:98-108`), no un array.
- Bucle rojo (artefacto externo, no versionado): `/tmp/opencode/verificar-crash-jobs.cjs`; con `data={items:[]}` da `PANEL=ROJO`, `texto=""` y el mismo `pageerror`. Con un array da `PANEL=VERDE`.
- Causa introducida por `957e5fa` (SEC-19/20/21). El spec `openspec/changes/sec-20-21-19-ci-tags-health-pagination/specs/api/list.spec.md:128` ya exigía que el panel consumiera `items`/`total`. El arreglo previo (#215) cubrió solo el síntoma de `/health` sin `auth_mode`.

## Mapa arquitectónico
- Backend (contrato se mantiene; solo doc):
  - `src/api/jobs.rs:459-500`, `src/api/repositories.rs:488-499`, `src/api/targets.rs:488-498` → `Data::Paginated`.
  - `src/api/response.rs:74-108` → `Data` y `PaginatedResponse`.
  - `src/api/executions.rs`, `src/api/snapshots.rs`, `src/api/restorations.rs` → `Data::Some` con campo array; NO tocar.
- Frontend (capa a cambiar):
  - `ui/src/services/api/envelope.ts:83` (`desenvolver`) y `ui/src/services/api/envelope.test.ts` → nuevo normalizador de listas.
  - `ui/src/api/tareas.ts:5-7`, `ui/src/api/repositorios.ts:5-7`, `ui/src/api/targets.ts:5-7` → funciones `listar*` pasan a devolver arrays normalizados.
  - Consumidores que dejan de recibir un objeto: `ui/src/components/TarjetasDeResumen/TarjetasDeResumen.tsx:39,79`, `ui/src/components/SaludDeRepositorios/SaludDeRepositorios.tsx:54-55`, `ui/src/components/TablaDeTareasEnCurso/TablaDeTareasEnCurso.tsx:61-62`, `ui/src/hooks/useEspacioEnS3.ts:62-70`, `ui/src/pages/{dashboard,tareas,historico,snapshots,restauraciones,ajustes}.tsx`.
- Verificación: `just check`, `just ui-check` y bucle headless con las tres respuestas paginadas.

## Tareas (TDD)
1. [x] RED — tests en `envelope.test.ts` para el normalizador: array plano, `{items:[...]}`, vacío, forma inválida (error visible, no `undefined`).
2. [x] RED — test de integración del panel con `/jobs`, `/repositories` y `/targets` en forma paginada real: verificar que aparece «Dashboard» y la tabla de tareas y que no hay `pageerror`.
3. [x] GREEN — implementar el normalizador y usarlo en las tres funciones `listar*`; tipar el resultado como `T[]`.
4. [x] GREEN — ajustar los consumidores para que reciban arrays y no hagan `.filter`/`.map` sobre un objeto.
5. [x] REFACTOR — corregir el comentario engañoso de `src/api/jobs.rs:461-463` para describir el wrapper paginado; sin cambiar el contrato.
6. [x] Documentar `docs/FEATURE-058-panel-listados-paginados.md` con causa, archivos, decisión y follow-up (paginación server-side completa).
7. [x] Verificar: `just check`, `just ui-check`, bucle headless en verde; PR a `development`.

## Criterios de aceptación
- Con `data={items:[...]}` en los tres listados el panel muestra Dashboard, repositorios y tareas; `body.innerText` no está vacío.
- Sin `pageerror` al entrar con sesión.
- Forma inesperada produce error visible, nunca pantalla en blanco.
- Backend sigue devolviendo el wrapper paginado de SEC-19; no se revierte.
- 100% de tests y checks del workspace en verde.

## Fuera de alcance / follow-up
- Controles de paginación server-side completos (botones `next_page`, `total`) en todas las tablas: se documenta en FEATURE-058; este change solo corrige el consumo de `items` para restaurar el acceso.

## Verificación realizada (2026-11-29)
- `just check`: verde (workspace completo: fmt, clippy y tests).
- `just ui-check`: verde (typecheck, lint, 358 tests y build).
- E2E headless sobre el build local con `/jobs`, `/repositories` y `/targets` en envoltura paginada: `E2E=VERDE`, sin `pageerror`, panel con repositorios y tareas visibles.
- Auditorías: `@rust-reviewer` APPROVE (doc del backend) y `@react-reviewer` APPROVE tras cerrar 3 hallazgos.
