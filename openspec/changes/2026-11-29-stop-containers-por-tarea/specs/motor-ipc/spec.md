# Delta de motor-ipc — catálogo de contenedores

## MODIFIED Requirements

### Requirement: La lista blanca de solicitudes es cerrada

`SolicitudMotor` SHALL tener exactamente ocho variantes: `Comprobar`, `CrearContenedor`, `IniciarContenedor`, `CrearExec`, `InspeccionarExec`, `IniciarExec`, `DetenerContenedor` y `ListarContenedores`. Cualquier otra variante, nombre desconocido o estructura que no corresponda a una de ellas SHALL rechazarse con un error tipado antes de llegar al daemon. `RespuestaMotor` SHALL distinguir éxito y error con variantes tipadas, y el error devuelto a la API SHALL NOT incluir la ruta del socket, `DOCKER_HOST` ni credenciales del `env`.

#### Scenario: Una operación fuera de la lista blanca se rechaza
- **GIVEN** un mensaje IPC bien formado con una variante distinta de las ocho permitidas
- **WHEN** llega al motor
- **THEN** SHALL rechazarse con un error tipado
- **AND** NO SHALL emitirse ninguna llamada a bollard

#### Scenario: Las seis operaciones permitidas se ejecutan en el motor
- **GIVEN** solicitudes `Comprobar`, `CrearContenedor`, `IniciarContenedor`, `CrearExec`, `InspeccionarExec`, `IniciarExec`, `DetenerContenedor` y `ListarContenedores` con datos válidos
- **WHEN** llegan al motor con el UID autorizado
- **THEN** cada una SHALL ejecutarse en el proceso motor con su contrato actual
- **AND** la etiqueta de fuente de copia y las rutas confinadas SHALL comprobarse antes de cualquier `exec`

## ADDED Requirements

### Requirement: El motor entrega el catálogo de contenedores sin exponer el socket

`ListarContenedores` SHALL no llevar argumentos y SHALL devolver la lista de contenedores del daemon con nombre, estado y etiquetas, incluidos los detenidos. La API SHALL obtener el catálogo exclusivamente por este mensaje IPC y SHALL NOT abrir ni montar el socket del daemon. ElUID del par SHALL comprobarse igual que en el resto de solicitudes.

#### Scenario: El catálogo incluye contenedores en marcha y parados
- **GIVEN** el daemon tiene contenedores en varios estados
- **WHEN** la API pide `ListarContenedores`
- **THEN** la respuesta SHALL incluir nombre, estado y etiquetas de todos ellos
- **AND** la respuesta SHALL NOT contener la ruta del socket ni `DOCKER_HOST`

#### Scenario: La petición llega con un UID no autorizado
- **GIVEN** una solicitud `ListarContenedores` desde un proceso con UID distinto al configurado
- **WHEN** llega al motor
- **THEN** SHALL rechazarse antes de consultar al daemon
