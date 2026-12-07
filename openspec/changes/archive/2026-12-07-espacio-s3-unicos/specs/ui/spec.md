# Spec Delta

## MODIFIED Requirements

### Requirement: El Dashboard resume el estado y pinta el avance de la copia en curso

El Dashboard SHALL mostrar tres tarjetas de estadísticas: espacio consumido en S3, número de repositorios y número de tareas activas. El espacio SHALL ser la suma de los **bytes únicos** de cada repositorio —el contenido deduplicado que cada repositorio tiene referenciado, servido por repositorio por `GET /api/v1/repositories/{id}/space`—; NO SHALL calcularse sumando los `bytes` (lógicos) de las instantáneas, que sobrestiman el uso real del destino por la deduplicación. La cifra NO SHALL cruzar repositorios: cada repositorio aporta la suya, con uno o con N endpoints S3. Cuando algún repositorio no se haya podido leer, la cifra SHALL presentarse como **mínimo** («al menos») y NO SHALL presentarse como total. Las tareas activas SHALL ser las tareas con `enabled` en `true`.

El Dashboard SHALL mostrar un `Progress` con el avance de la ejecución en curso alimentado por SSE, y una tabla de tareas con un `Badge` por estado. El estado de una tarea SHALL ser el de su ejecución más reciente —`success`, `processing` o `error`—, y una tarea sin ejecuciones SHALL pintarse como «sin ejecuciones» y no como correcta. El color NO SHALL ser el único portador del estado: el `Badge` SHALL ir acompañado de su texto.

El resumen del Dashboard NO SHALL ser **todo-o-nada**: cuando un repositorio no responda, las tarjetas que **no** dependen de S3 —el número de repositorios y las de tareas activas— SHALL seguir mostrándose, y el fallo SHALL señalarse en un aviso que **nombre el repositorio que falla**. Ese aviso NO SHALL sustituir las tres tarjetas por un error global, porque un repositorio caído no borra la información de los sanos. La cifra de espacio, si algún repositorio no se pudo leer, SHALL declararse como **mínimo**, reutilizando el mismo rótulo («al menos») que ya usa un listado recortado: una suma parcial NO SHALL presentarse como el total. Cuando todos los repositorios respondan, NO SHALL aparecer ningún aviso de fallo.

La consulta del espacio SHALL acotar su espera y su política de reintento: cuando el repositorio no responda, el Dashboard SHALL alcanzar un estado de **error** con una acción de reintentar, y NO SHALL quedarse en el estado de carga de forma indefinida. Reintentar la consulta por encima del tope del backend (el `retry: 3` por defecto de React Query, sin declararlo) multiplica una espera que ya es larga, así que las consultas que dependen del S3 SHALL llevar un `retry` acotado. La política de reintento global del cliente de consultas NO SHALL cambiarse: el acotado vive en cada consulta que depende del S3, para no alterar el comportamiento de las que no dependen de él. La consulta del espacio SHALL cachearse con una clave **por `repositorio.id`**, de modo que volver al Dashboard no repita las peticiones ya frescas y que reintentar alcance todas las variantes de un mismo repositorio; NO SHALL reutilizarse la clave del listado de snapshots, porque lo que hay en esa entrada ya no es un listado.

#### Scenario: Las tarjetas cuentan lo que hay
- **GIVEN** dos repositorios, tres tareas de las cuales dos están activas y los bytes únicos de cada repositorio conocidos
- **WHEN** se carga el Dashboard
- **THEN** la tarjeta de repositorios SHALL mostrar `2`
- **AND** la de tareas activas SHALL mostrar `2`
- **AND** la de espacio SHALL mostrar la suma de los bytes únicos de los dos repositorios

#### Scenario: Un listado recortado se presenta como mínimo
- **GIVEN** un repositorio cuyo listado de instantáneas trae `truncated: true`
- **WHEN** se calcula el espacio consumido
- **THEN** la cifra de espacio NO SHALL depender del recorte del listado: la métrica de bytes únicos no pagina y no hay recorte que declarar
- **AND** el único caso de «al menos» SHALL seguir siendo que algún repositorio no se haya podido leer

#### Scenario: El espacio no se deduce del listado de instantáneas
- **GIVEN** el Dashboard cargándose con repositorios dados de alta
- **WHEN** se resuelve la cifra de espacio
- **THEN** la cifra SHALL salir de la métrica de bytes únicos pedida por repositorio
- **AND** NO SHALL pedirse el listado de instantáneas para sumar sus `bytes`

#### Scenario: El avance en vivo manda sobre el último dato del histórico
- **GIVEN** una ejecución en curso con un `percentage` conocido
- **WHEN** llega un evento `execution_progress`
- **THEN** el `Progress` SHALL mostrar el porcentaje del evento
- **AND** la tabla SHALL mostrar esa tarea como `processing`

#### Scenario: Una tarea sin ejecuciones no se pinta como correcta
- **GIVEN** una tarea activa que nunca se ha ejecutado
- **WHEN** se pinta la tabla
- **THEN** su estado SHALL ser «sin ejecuciones»
- **AND** NO SHALL mostrarse con el color de éxito

#### Scenario: La columna «Tarea» muestra el nombre de la tarea y nunca el del target
- **GIVEN** una tarea de nombre `copia nocturna` sobre un target de nombre distinto
- **WHEN** se pinta la tabla «Tareas activas»
- **THEN** la celda de la columna «Tarea» SHALL mostrar `copia nocturna`
- **AND** NO SHALL mostrar el nombre del target ni su identificador

#### Scenario: La columna «Tarea» nunca queda en blanco
- **GIVEN** una tarea con nombre y otra cuyo `name` llega a `null` o a una cadena en blanco —valores que el contrato ya no admite—
- **WHEN** se pinta la tabla
- **THEN** la primera SHALL mostrar su nombre
- **AND** la segunda SHALL mostrar un marcador explícito y atenuado («sin nombre»)
- **AND** ninguna de las dos SHALL mostrar el nombre de su target

#### Scenario: Dos repositorios con uno caído conservan la información del sano
- **GIVEN** dos repositorios, uno que responde y otro que no
- **WHEN** se carga el Dashboard
- **THEN** SHALL mostrarse un aviso que **nombre el repositorio que falla**
- **AND** las tarjetas que no dependen del S3 —repositorios y tareas activas— SHALL seguir mostrando su cifra
- **AND** las tres tarjetas NO SHALL sustituirse por un error global

#### Scenario: La tarjeta de espacio declara un mínimo cuando un repositorio no se pudo leer
- **GIVEN** varios repositorios de los cuales uno no responde
- **WHEN** se calcula el espacio consumido
- **THEN** la tarjeta de espacio SHALL indicar que la cifra es un **mínimo**
- **AND** NO SHALL presentar la suma parcial como el total

#### Scenario: Con todos los repositorios sanos no aparece ningún aviso
- **GIVEN** dos repositorios que responden
- **WHEN** se carga el Dashboard
- **THEN** NO SHALL mostrarse ningún aviso de fallo de repositorio
- **AND** SHALL mostrarse la suma de los bytes únicos como el total, sin el rótulo de «al menos»

#### Scenario: Un repositorio que no responde da error acotado y no un «cargando» sin fin
- **GIVEN** un repositorio cuya métrica de espacio falla —o cuya espera se agota—
- **WHEN** se carga el Dashboard
- **THEN** SHALL alcanzarse un estado de **error** con una acción de reintentar
- **AND** NO SHALL quedarse el resumen en el estado de carga de forma indefinida

#### Scenario: Las consultas dependientes del S3 acotan su reintento
- **GIVEN** una consulta del espacio en S3 y una consulta que no depende del S3
- **WHEN** ambas fallan
- **THEN** la primera SHALL llevar un `retry` acotado
- **AND** la política de reintento global del cliente NO SHALL haberse cambiado

#### Scenario: La consulta del espacio se cachea por repositorio
- **GIVEN** dos repositorios y el Dashboard ya cargado
- **WHEN** se vuelve al Dashboard sin que nada haya caducado
- **THEN** cada consulta de espacio SHALL reutilizar su entrada de caché, distinta por `repositorio.id`
- **AND** un reintento SHALL invalidar las variantes de un repositorio sin tocar las del otro
