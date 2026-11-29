# Delta de api-resources — stop_containers por tarea y catálogo

## ADDED Requirements

### Requirement: El alta y la edición de tareas aceptan `stop_containers` validado

El alta y la edición de tareas SHALL aceptar un campo opcional `stop_containers` con un array de nombres de contenedor, y SHALL devolverlo en la respuesta. Un array vacío SHALL ser válido. Cada nombre SHALL usar el juego de caracteres permitido para nombres de contenedor, SHALL existir en el catálogo del motor, SHALL estar en marcha en el momento de configurarlo y NO SHALL ser el target de la tarea ni `kesto`, `kesto-motor` o `kesto-ipc-init`. Un valor inválido SHALL devolverse con `400` que nombre `stop_containers`; si el catálogo del motor no está disponible, SHALL devolverse `503` sin guardar la tarea.

#### Scenario: Se guarda una lista válida
- **GIVEN** una tarea con target `gitea-db` y `stop_containers: ["gitea"]`
- **AND** `gitea` está en marcha
- **WHEN** se da de alta o se edita
- **THEN** la tarea SHALL guardarse y la respuesta SHALL incluir `stop_containers: ["gitea"]`

#### Scenario: Se rechaza el target o la infraestructura
- **GIVEN** una lista que contiene el target de la tarea o uno de los contenedores de Kesto
- **WHEN** se envía el alta o la edición
- **THEN** SHALL responderse `400` nombrando `stop_containers`
- **AND** NO SHALL modificarse la tarea

#### Scenario: El catálogo no responde
- **GIVEN** el motor no contesta a `ListarContenedores`
- **WHEN** se envía una tarea con `stop_containers` no vacío
- **THEN** SHALL responderse `503`
- **AND** NO SHALL guardarse la tarea
