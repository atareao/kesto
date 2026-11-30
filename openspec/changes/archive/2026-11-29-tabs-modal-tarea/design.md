# Design — pestañas en el modal de tarea

## Context

`ModalDeTarea.tsx` tiene hoy nueve campos en un único `Form` vertical: nombre, target, repositorio, contenedores a parar, expresión cron, tres cifras de retención e interruptor de activación. No hay componente `Tabs` en el panel; la única referencia de `items` es el menú de `Layout.tsx`. La spec `ui` y 19 tests de componente cubren el comportamiento actual, así que sirven como caracterización: no hace falta una spec base nueva.

## Decisions

1. **Cabecera fija.** `name` y `enabled` quedan fuera de las pestañas, como primer bloque del `Form`, para que la identificación y el estado sigan siempre visibles.
2. **Tres pestañas con `items` de Antd.** «Información general» (`target_id`, `repository_id`, `stop_containers`), «Cron» (`cron_expression`), «Persistencia» (`keep_daily`, `keep_weekly`, `keep_monthly`). Se usa `Tabs` de antd 5 con `items`, sin estilos nuevos ni componentes propios.
3. **Un solo `Form`.** El `Tabs` va dentro del `Form` existente; no se crean formularios por pestaña. Así se conservan valores, validaciones y errores al cambiar de pestaña, y el cuerpo enviado al API es idéntico.
4. **Navegación a errores.** Se mantiene un mapa estático de campo a pestaña. Tras un `validateFields` fallido o un error del API con nombre de campo, se activa la pestaña que contiene el primer campo con error; los errores generales siguen en el `Alert` del modal. Esto evita que un `0/0/0` en retención o un `400` en `stop_containers` queden invisibles.
5. **Sin cambios de contrato.** No se tocan DTOs, endpoints, tipos de tarea ni servicios: solo el JSX del modal y sus tests.
6. **Tests.** Los tests heredados buscan campos por etiqueta; se ajustan para pulsar la pestaña correspondiente antes de interactuar. Se añaden escenarios de conservación de valor, error en pestaña oculta y navegación por teclado.

## Testing

- React: `@testing-library/react` y `user-event`; tres pestañas presentes, pestaña por defecto, campos accesibles tras cambiar de pestaña, payload idéntico, errores locales y del API activan su pestaña, conservación de valores y navegación con flechas.
- Verificación: `npx vitest run`, `npx tsc --noEmit`, `npx tsc -p tsconfig.test.json --noEmit` y `pnpm run lint`.

## Open questions

Ninguna. El reparto de campos y la cabecera los fijó el usuario; la navegación a errores es necesaria para no rebajar la cobertura de las validaciones existentes.
