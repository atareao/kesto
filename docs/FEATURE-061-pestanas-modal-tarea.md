# FEATURE-061 — pestanas en el formulario de tarea

## Qué quedó construido

Implementación de las tres pestañas en el formulario de alta y edición de tarea:
- La cabecera muestra siempre `name` y `enabled`, fuera de las pestañas, para que la identificación y el estado sigan siempre visibles.
- El resto de campos se agrupan en exactamente tres pestañas:
  1. **Información general**: `target_id`, `repository_id` y `stop_containers`
  2. **Cron**: `cron_expression` con su generador
  3. **Persistencia**: `keep_daily`, `keep_weekly` y `keep_monthly`
- Un único formulario Antd `Form` envuelve las tres pestañas: cambiar de pestaña no descarta valores ni errores.
- La pestaña activa por defecto es «Información general».
- Si al guardar hay errores en una pestaña no visible (validación local o error del API), se activa esa pestaña y el error se muestra asociado al campo.
- El payload enviado al API, las validaciones y el comportamiento de los errores no cambian. Es un cambio puramente presentacional.

## Contratos

### Requisitos

| Requisito | Descripción |
|---|---|
| `name` y `enabled` | Siempre visibles fuera de las pestañas |
| Tres pestañas | «Información general», «Cron», «Persistencia» con sus campos específicos |
| Conservación de estado | Cambiar de pestaña no descarta valores ni errores |
| Payload idéntico | El cuerpo enviado al API es el mismo que con el formulario de una sola columna |
| Errores locales | Se activan la pestaña correspondiente y se muestra el error asociado al campo |
| Errores del API | Activan la pestaña con el campo que generó el error (ej: `stop_containers`) |
| Navegación con teclado | Las pestañas se recorren con flechas izquierda/derecha, Enter o Espacio |

### Contratos de API y contratos internos

- **DTOs**: sin cambios
- **Endpoints**: sin cambios
- **Tipos de tarea**: sin cambios
- **Servicios**: sin cambios
- **JSX del modal**: modificado (solo `ui/src/components/ModalDeTarea/ModalDeTarea.tsx`)

## Decisiones tomadas

1. **Cabecera fija**: `name` y `enabled` quedan fuera de las pestañas, como primer bloque del `Form`, para que la identificación y el estado sigan siempre visibles.
2. **Tres pestañas con `items` de Antd**: «Información general» (`target_id`, `repository_id`, `stop_containers`), «Cron» (`cron_expression` con su generador) y «Persistencia» (`keep_daily`, `keep_weekly` y `keep_monthly`). Se usa `Tabs` de antd 5 con `items`, sin estilos nuevos ni componentes propios.
3. **Un solo `Form`**: El `Tabs` va dentro del `Form` existente; no se crean formularios por pestaña. Así se conservan valores, validaciones y errores al cambiar de pestaña, y el cuerpo enviado al API es idéntico.
4. **Navegación a errores**: Se mantiene un mapa estático de campo a pestaña. Tras un `validateFields` fallido o un error del API con nombre de campo, se activa la pestaña que contiene el primer campo con error; los errores generales siguen en el `Alert` del modal. Esto evita que un `0/0/0` en retención o un `400` en `stop_containers` queden invisibles.
5. **Sin cambios de contrato**: No se tocan DTOs, endpoints, tipos de tarea ni servicios: solo el JSX del modal y sus tests.
6. **Tests**: React: `@testing-library/react` y `user-event`; tres pestañas presentes, pestaña por defecto, campos accesibles tras cambiar de pestaña, payload idéntico, errores locales y del API activan su pestaña, conservación de valores y navegación con flechas.

## Testing

- **React**: `@testing-library/react` y `user-event`; tres pestañas presentes, pestaña por defecto, campos accesibles tras cambiar de pestaña, payload idéntico, errores locales y del API activan su pestaña, conservación de valores y navegación con flechas.
- **Verificación**: `npx vitest run`, `npx tsc --noEmit`, `npx tsc -p tsconfig.test.json --noEmit` y `pnpm run lint`.

## Open questions

- Ninguna. El reparto de campos y la cabecera los fijó el usuario; la navegación a errores es necesaria para no rebajar la cobertura de las validaciones existentes.

## Impacto

- **Código**: `ui/src/components/ModalDeTarea/ModalDeTarea.tsx` y sus dos ficheros de test.
- **Sin cambios**: Rust, migraciones, DTOs, endpoints, ni envolturas. Es un cambio puramente presentacional en el frontend.
- **Operación**: sin cambios de configuración ni de despliegue.

## Deuda pendiente

- Ninguna. La implementación completa y los tests pasan en verde.
