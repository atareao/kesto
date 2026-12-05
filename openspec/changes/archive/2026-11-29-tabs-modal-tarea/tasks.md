# Tasks

## 1. Estructura de pestañas

- [x] 1.1 RED: escribir tests de componente que exijan la cabecera con `name` y `enabled` fuera de las pestañas y las tres pestañas «Información general», «Cron» y «Persistencia» con sus campos, y verificar que `npx vitest run` falla solo por ellos
- [x] 1.2 GREEN: sustituir el bloque apilado por un `Tabs` con `items` de Antd dentro del `Form` existente, dejando la pestaña «Información general» activa por defecto, y verificar que los tests pasan
- [x] 1.3 GREEN: ajustar los tests heredados de `ModalDeTarea.test.tsx` y `ModalDeTarea.stopContainers.test.tsx` para cambiar de pestaña antes de usar cada campo, sin rebajar escenarios, y verificar que toda la suite sigue verde

## 2. Conservación de estado y errores

- [x] 2.1 RED: escribir tests que rellenen un campo de cada pestaña, cambien de pestaña y comprueben que los valores vuelven intactos y que el payload de guardado es idéntico, y verificar que fallan antes del cambio
- [x] 2.2 RED: escribir tests de error de validación en pestaña oculta (`keep_daily/weekly/monthly` a cero) y de errores del API `400` y `503` en `stop_containers` desde otra pestaña, y verificar que fallan antes del cambio
- [x] 2.3 GREEN: añadir el mapa campo a pestaña y activar la pestaña del primer campo con error tras validar o tras recibir un error del API, y verificar que los tests pasan y que los errores generales siguen en el `Alert`
- [x] 2.4 GREEN: añadir el test de navegación por teclado entre pestañas con flechas, Enter y Espacio, y verificarlo con `npx vitest run`

## 3. Integración y cierre

- [x] 3.1 REFACTOR: ejecutar `npx vitest run`, `npx tsc --noEmit`, `npx tsc -p tsconfig.test.json --noEmit` y `pnpm run lint`, corregir avisos y verificar todo en verde
- [x] 3.2 Auditoría `@react-reviewer` del cambio y corrección de sus hallazgos con tests primero
- [x] 3.3 Escribir `docs/FEATURE-061-pestanas-modal-tarea.md`, abrir PR a `development` con commits gitmoji, archivar el change OpenSpec y renombrar `plans/PLAN-061.md` a `plans/PLAN-061-COMPLETED.md`
