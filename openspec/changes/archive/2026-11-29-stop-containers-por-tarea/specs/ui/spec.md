# Delta de ui — selector de contenedores por tarea

## ADDED Requirements

### Requirement: El formulario de tarea ofrece un selector múltiple de contenedores a parar

El formulario de alta y edición de tarea SHALL ofrecer un selector múltiple con búsqueda para `stop_containers`, alimentado por el catálogo del motor. Solo SHALL ofrecer contenedores en marcha y SHALL excluir el target seleccionado y los contenedores `kesto`, `kesto-motor` y `kesto-ipc-init`. Al guardar SHALL enviarse el array de nombres seleccionados, y un error del API SHALL mostrarse asociado al campo.

#### Scenario: Se selecciona un consumidor para una base de datos
- **GIVEN** el formulario de una tarea con target `gitea-db`
- **AND** el catálogo contiene `gitea` en marcha
- **WHEN** se selecciona `gitea` y se guarda
- **THEN** la petición SHALL incluir `stop_containers: ["gitea"]`

#### Scenario: El target y la infraestructura no aparecen
- **GIVEN** el formulario con target `gitea-db`
- **WHEN** se abre el selector
- **THEN** `gitea-db`, `kesto`, `kesto-motor` y `kesto-ipc-init` NO SHALL aparecer como opciones

#### Scenario: El API rechaza la lista
- **GIVEN** una lista rechazada por el backend
- **WHEN** se guarda la tarea
- **THEN** el error SHALL mostrarse en el formulario sin perder los demás cambios
