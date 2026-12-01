# Delta de engine — paradas de contenedores por tarea

## ADDED Requirements

### Requirement: La lista de contenedores a parar se decide por tarea

Cada tarea SHALL llevar un campo `stop_containers` con una lista de nombres de contenedores consumidores que han de pararse antes de su copia y reiniciarse después. Una lista vacía SHALL significar que no se para ni se inicia ningún contenedor. El contenedor target de la tarea y los contenedores de infraestructura `kesto`, `kesto-motor` y `kesto-ipc-init` NO SHALL incluirse en esa lista. La API SHALL rechazar cualquier inclusión de ese tipo nombrando el campo `stop_containers` antes de encolar la copia.

#### Scenario: Se paran los consumidores y no la base de datos
- **GIVEN** una tarea con target `gitea-db` y `stop_containers: ["gitea"]`
- **AND** `gitea` está en marcha
- **WHEN** se ejecuta la copia
- **THEN** `gitea` SHALL pararse antes del volcado
- **AND** el volcado SHALL ejecutarse mediante `exec` en el contenedor target, que permanece en marcha
- **AND** `gitea` SHALL reiniciarse al terminar la copia

#### Scenario: El target o la infraestructura se rechazan
- **GIVEN** una tarea cuyo `stop_containers` contiene el `container_name` de su propio target, o `kesto`, `kesto-motor` o `kesto-ipc-init`
- **WHEN** se da de alta, se edita o se dispara
- **THEN** SHALL rechazarse con un error que nombre `stop_containers`
- **AND** NO SHALL pararse ningún contenedor

#### Scenario: Un contenedor ya parado no se toca
- **GIVEN** una tarea con `stop_containers: ["gitea"]`
- **AND** `gitea` ya está parado en el momento de la ejecución
- **WHEN** se ejecuta la copia
- **THEN** `gitea` NO SHALL pararse de nuevo ni SHALL reiniciarse al terminar
- **AND** la copia SHALL transcurrir con normalidad

### Requirement: Las paradas por tarea se serializan y restauran siempre

Cuando una tarea tiene `stop_containers` no vacío, el motor SHALL adquirir un candado global antes de parar y SHALL soltarlo después de reiniciar, de modo que dos copias con paradas NO SHALL solaparse. Si falla la parada de un contenedor, los ya parados SHALL reiniciarse y la ejecución SHALL terminar en `failed` sin archivar snapshot. Si falla la copia, los contenedores parados SHALL reiniciarse igualmente. Si falla el reinicio tras una copia correcta, la ejecución SHALL permanecer en `success` con su `snapshot_id` y SHALL llevar una advertencia en `error_message` y `current_action`.

#### Scenario: Dos tareas con paradas no se solapan
- **GIVEN** dos tareas con listas `stop_containers` no vacías
- **WHEN** ambas vencen al mismo tiempo
- **THEN** la segunda SHALL esperar a que la primera haya reiniciado sus contenedores
- **AND** las tareas sin lista SHALL poder seguir ejecutándose en paralelo

#### Scenario: Fallo parcial al parar
- **GIVEN** una tarea con `stop_containers: ["gitea", "gitea_runner"]`
- **WHEN** parar `gitea_runner` falla después de haber parado `gitea`
- **THEN** `gitea` SHALL reiniciarse
- **AND** la ejecución SHALL terminar en `failed` con un `error_message` que nombre `gitea_runner`
- **AND** NO SHALL archivarse snapshot
