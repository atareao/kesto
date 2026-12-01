# Proposal — Pestañas en el modal de Nueva/Editar tarea

## Why

Issue #232. El modal de alta y edición de tarea apila nueve campos en una sola columna y ocupa unos 700 px, con lo que los campos de programación y retención obligan a desplazarse. El selector de contenedores añadido en #226 aumenta aún más la altura.

## What Changes

- La cabecera del modal muestra siempre `name` y `enabled`, fuera de las pestañas.
- El resto de campos se agrupa en exactamente tres pestañas: «Información general» (`target_id`, `repository_id`, `stop_containers`), «Cron» (`cron_expression` con su generador) y «Persistencia» (`keep_daily`, `keep_weekly`, `keep_monthly`).
- Un único formulario Antd `Form` envuelve las tres pestañas: cambiar de pestaña no descarta valores ni errores.
- La pestaña activa por defecto es «Información general».
- Si al guardar hay errores en una pestaña no visible (validación local o error del API), se activa esa pestaña y el error se muestra asociado al campo.
- El payload enviado al API, las validaciones y el comportamiento de los errores no cambian. Es un cambio presentacional.
- Los tests de componente se ajustan para localizar los campos tras cambiar de pestaña y cubren la navegación a errores.

## Capabilities

### New Capabilities

- (ninguna)

### Modified Capabilities

- `ui`: organización del formulario de tarea en pestañas, conservación de estado al cambiar de pestaña y navegación al campo con error.

## Impact

- Código: `ui/src/components/ModalDeTarea/ModalDeTarea.tsx` y sus dos ficheros de test.
- Sin cambios en Rust, migraciones, DTOs, endpoints ni envolturas.
- Especificaciones: un delta nuevo en `ui`.
- Operación: sin cambios de configuración ni de despliegue.
