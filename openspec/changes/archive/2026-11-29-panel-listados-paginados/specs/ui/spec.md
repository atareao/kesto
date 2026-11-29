## ADDED Requirements

### Requirement: Listados paginados del API se consumen como colecciones
El panel SHALL normalizar el campo `data` de `GET /api/v1/jobs`, `GET /api/v1/repositories` y `GET /api/v1/targets` antes de distribuirlo a los componentes. Una respuesta con `data.items` SHALL exponerse como array; una forma distinta SHALL producir un error visible y NO SHALL dejar el árbol React desmontado.

#### Scenario: Envoltura paginada con elementos
- **WHEN** `GET /api/v1/jobs` responde `200` con `data = {items: [tarea], total: 1, limit: 50, offset: 0, next_page: null}`
- **THEN** el panel muestra la tabla de tareas con esa tarea y NO se lanza `(e.data ?? []).filter is not a function`

#### Scenario: Envoltura paginada vacía
- **WHEN** `GET /api/v1/repositories` responde `200` con `data = {items: [], total: 0, ...}`
- **THEN** el panel muestra el estado vacío de repositorios y no una pantalla en blanco

#### Scenario: Forma inesperada
- **WHEN** `GET /api/v1/targets` responde `200` con `data` que no es array ni contiene `items` como array
- **THEN** se lanza un error de protocolo con mensaje que nombra el listado y la UI lo muestra, sin pantalla vacía silenciosa

#### Scenario: Compatibilidad con array plano
- **WHEN** un listado responde con `data` como array plano (formato anterior a SEC-19)
- **THEN** el panel consume ese array sin errores
