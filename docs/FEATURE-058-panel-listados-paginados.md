# FEATURE-058 — Panel en blanco con los listados paginados

Issue #222 · change `panel-listados-paginados` · plan `PLAN-058`

## Qué es

Corrección del panel autenticado de Kesto. SEC-19 cambió la forma del `data` de
`GET /api/v1/jobs`, `GET /api/v1/repositories` y `GET /api/v1/targets` de un array
a una envoltura `{items, total, limit, offset, next_page}`. El cliente HTTP
seguía entregando ese objeto a los consumidores, que hacían `.filter`/`.map`
sobre él: un `TypeError` durante el render desmontaba el árbol de React y dejaba
la pantalla en blanco con la sesión ya iniciada.

La corrección normaliza los tres listados en el límite de la capa API, de modo
que los hooks y componentes siguen recibiendo `T[]` y no necesitan saber si el
backend pagina o no.

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `ui/src/services/api/envelope.ts` | Nuevo `listaDe<T>(data, nombre)`: acepta array plano o `{items: [...]}` y lanza `ErrorDeProtocolo` con el nombre del listado en cualquier otra forma. |
| `ui/src/services/api/envelope.test.ts` | Tests del normalizador: array plano, envoltura paginada, `items: []` y forma inválida. |
| `ui/src/api/tareas.ts` | `listarTareas` devuelve `Job[]` a partir de `listaDe`. |
| `ui/src/api/repositorios.ts` | `listarRepositorios` devuelve `Repository[]` a partir de `listaDe`. |
| `ui/src/api/targets.ts` | `listarTargets` devuelve `Target[]` a partir de `listaDe`. |
| `ui/src/pages/dashboard.test.tsx` | Regresión de integración: los tres listados con la envoltura real de SEC-19, Dashboard y tabla de tareas visibles y sin errores de página. |

No hicieron falta cambios en `TarjetasDeResumen`, `SaludDeRepositorios`,
`TablaDeTareasEnCurso`, `useEspacioEnS3` ni en las páginas `dashboard`,
`tareas`, `historico`, `snapshots`, `restauraciones` y `ajustes`: todos ya
consumen el resultado como array; el defecto estaba enteramente en la capa API.
Sí se comprobó que siguen compilando y que sus tests pasan.

## Cómo funciona

1. `peticion()` desenvolve la envoltura `{status, message, data}` y valida el
   código HTTP como antes.
2. Cada función `listar*` pasa el `data` resultante a `listaDe<T>(data, nombre)`.
3. `listaDe` devuelve `data` si ya es un array (compatibilidad con el formato
   anterior a SEC-19), o `data.items` si es una envoltura paginada con `items`
   como array.
4. Cualquier otra forma lanza `ErrorDeProtocolo` con un mensaje que **nombra**
   el listado (`tareas`, `repositorios`, `targets`). No se devuelve un array
   vacío: eso disfrazaría una respuesta inválida como «no hay datos». El error
   llega a React Query y las pantallas ya lo muestran (`TarjetasDeResumen`,
   `SaludDeRepositorios` y `TablaDeTareasEnCurso` para tareas/repositorios;
   `ajustes` para targets), así que no hay pantalla en blanco silenciosa.

La compatibilidad con el array plano se conserva: los tests y los despliegues
que todavía hablen con un backend anterior siguen funcionando.

## Decisión: conservar la paginación del backend

No se revierte SEC-19. El backend sigue publicando `data =
{items, total, limit, offset, next_page}` en los tres listados; solo se
corrige el consumo en el panel. La envoltura es la que permite al backend
acotar respuestas y es la base de la paginación server-side ya presente en
`ejecuciones`, `snapshots` y `restauraciones`. Todo `/api/v1/health`, la sesión
y la gestión de tokens quedan intactos.

## Follow-up

- Añadir controles de paginación **server-side** en las tablas de tareas,
  repositorios y targets: botones alimentados por `next_page` y `total`, con
  `limit`/`offset` en la petición, en lugar de consumir solo la primera página
  con `items`. Es el trabajo registrado como fuera de alcance en `PLAN-058`.
- Un listado con más filas que la página actual seguirá mostrando solo esa
  página hasta que se implementen esos controles; no se ha introducido
  paginación de cliente para no cambiar la lógica de negocio.

## Verificación

- RED: `npx vitest run src/services/api/envelope.test.ts` → 4 tests fallidos
  (`listaDe is not a function`).
- RED: `npx vitest run src/pages/dashboard.test.tsx -t 'sigue pintando el panel'`
  → `TypeError: repositorios.map is not a function` y tabla de tareas ausente.
- GREEN: mismos comandos → 19 tests pasados.
- REFACTOR: `pnpm run lint`, `npx tsc --noEmit` y `npx vitest run` en `ui/` →
  43 ficheros y 354 tests pasados; `just ui-check` desde la raíz → verde
  incluido `pnpm run build`.
