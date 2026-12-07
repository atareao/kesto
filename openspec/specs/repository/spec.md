# repository Specification

## Purpose
El trato con la biblioteca de copia: cómo se construye un repositorio a partir de la fila que el panel guardó, cómo se distingue un repositorio que aún no existe de uno que existe y no abre, cómo se archiva el volcado dejando constancia de su procedencia, cómo se aplica la retención y cómo se listan los snapshots. Cubre la traducción de los errores de la biblioteca a algo que el operador pueda leer, y la frontera entre lo que el §3 guarda y lo que la biblioteca sabe hacer. Fuera quedan la extracción de los datos, que es de `extraction`, y el orden de las copias, que es de `engine`.

## Requirements

### Requirement: El repositorio se construye desde la fila, con sus secretos descifrados y sin conocer el cifrado del repositorio de datos

La construcción del repositorio SHALL tomar sus datos de la fila de `repositories` —endpoint, bucket, región, clave de acceso, clave secreta y passphrase—, SHALL recibir la clave secreta y la passphrase **ya descifradas** por la capa de acceso, y NO SHALL descifrar nada por su cuenta ni conocer la clave maestra del proceso. El destino SHALL configurarse con el esquema de almacenamiento que la biblioteca espera y con las opciones que la fila describe.

El destino SHALL configurarse además de modo que una operación contra un destino que no responde falle **rápido** con un error tipado y legible, y NO SHALL reintentar hasta agotar el retroceso exponencial de la biblioteca. El **tope de tiempo** lo impone **Kesto** alrededor de las operaciones que abren o listan el repositorio —no la dependencia, que en la versión fijada no lo admite entre sus opciones ni ofrece punto de inyección—, y el mapa de opciones con el que se construye el backend SHALL llevar un **reintento acotado**, para que el retroceso exponencial no multiplique la espera. El tope SHALL ser lo bastante corto para no hacer esperar al operador ante un destino caído y lo bastante largo para no cortar un destino lento pero vivo.

Un tope agotado NO SHALL ser un desenlace nuevo: es el mismo «el destino no se alcanza» que esta capacidad ya distingue de «la passphrase no abre», y SHALL llegar como el mismo error tipado, sin convertirse en un pánico y sin publicar el motivo crudo de la dependencia ni ningún secreto.

El cifrado en reposo de los tres secretos del §3 es de `db-schema` y está medido: el valor guardado es un sobre y quien lo abre es la capa de acceso. Un módulo de Rustic que además tuviera la clave maestra tendría dos responsabilidades donde hace falta una, y sería el segundo sitio del programa capaz de descifrar credenciales —exactamente lo que la cifra de secretos quiere evitar. La frontera es limpia: la fila entrega el secreto en claro a quien va a usarlo, y nada más.

#### Scenario: El repositorio se construye y abre con la fila
- **GIVEN** una fila de `repositories` con sus tres secretos cifrados en la base
- **WHEN** se construye el repositorio
- **THEN** SHALL abrirse con la clave de acceso y la passphrase descifradas
- **AND** el módulo NO SHALL haber recibido la clave maestra del proceso

#### Scenario: La región y el endpoint de la fila llegan al destino
- **GIVEN** una fila con su `endpoint`, su `bucket` y su `region`
- **WHEN** se construye el destino
- **THEN** SHALL configurarse con esos tres valores
- **AND** NO SHALL tomarse de otra parte

#### Scenario: Una fila cuyo secreto no se puede descifrar falla con un motivo legible
- **GIVEN** una fila cuyo `secret_access_key` fue cifrado con otra clave maestra
- **WHEN** se construye el repositorio
- **THEN** SHALL fallar con un motivo que nombre el repositorio
- **AND** NO SHALL fallar con un pánico

#### Scenario: Un destino que no responde falla rápido con el error del destino inalcanzable
- **GIVEN** una fila que describe un destino donde nadie responde
- **WHEN** se construye el destino y se opera contra él
- **THEN** SHALL fallar en un tiempo **acotado** por el tope, muy por debajo de los 36,9 s medidos del defecto de la biblioteca
- **AND** SHALL llegar como el error tipado de destino inalcanzable
- **AND** NO SHALL confundirse con una passphrase que no abre

### Requirement: Conectar e inicializar son dos operaciones distintas y se distinguen sin leer mensajes de error

La puesta en marcha de un repositorio SHALL distinguir tres desenlaces —que exista y abra, que no exista todavía, y que exista pero no abra— y SHALL decidirlos **consultando el destino**, no interpretando el texto de un mensaje de error. Si no hay ningún fichero de configuración en el destino, el repositorio SHALL inicializarse; si lo hay, SHALL abrirse y una passphrase equivocada SHALL reportarse como tal; y si el destino no se puede alcanzar, SHALL reportarse como un fallo de acceso al destino.

No es una preferencia: es que la biblioteca no da otra forma de hacerlo. `open()` señala «no hay fichero de configuración» con el **mismo** tipo de error con el que `init()` señala «ya hay uno», así que distinguir los dos casos por el tipo es imposible y hacerlo por el texto sería atarse a una cadena de una dependencia que puede cambiar en cualquier versión menor. Lo que sí es público es el destino: se puede preguntar por los ficheros de configuración que contiene, y esa respuesta —ninguno, uno, o un error— **es** la distinción. Los tres desenlaces tienen además consecuencias distintas para el operador: «no existe, lo he creado», «existe y he conectado» y «existe y no abre, revisa la passphrase» no se arreglan igual.

#### Scenario: Un destino sin configuración se inicializa
- **GIVEN** un destino alcanzable sin ningún fichero de configuración
- **WHEN** se pone en marcha el repositorio
- **THEN** SHALL inicializarse
- **AND** SHALL quedar con un fichero de configuración en el destino

#### Scenario: Un destino con configuración se abre
- **GIVEN** un destino que ya contiene un repositorio con la passphrase de la fila
- **WHEN** se pone en marcha
- **THEN** SHALL abrirse
- **AND** NO SHALL inicializarse de nuevo
- **AND** NO SHALL fallar por «ya existe»

#### Scenario: Una passphrase equivocada no se confunde con un repositorio inexistente
- **GIVEN** un destino que ya contiene un repositorio y una fila con otra passphrase
- **WHEN** se pone en marcha
- **THEN** SHALL fallar diciendo que la passphrase no abre
- **AND** el destino NO SHALL quedar modificado

#### Scenario: Un destino inalcanzable se distingue de las dos anteriores
- **GIVEN** un endpoint de destino que no responde
- **WHEN** se pone en marcha el repositorio
- **THEN** SHALL fallar diciendo que el destino no se alcanza
- **AND** NO SHALL reportarse como repositorio inexistente ni como passphrase equivocada

### Requirement: El snapshot graba su procedencia y no el argv del proceso

El snapshot que se cree SHALL llevar informado el comando que lo produjo, SHALL llevar las rutas que contiene, y NO SHALL heredar la línea de comandos con la que se lanzó el proceso de Kesto. SHALL llevar también la etiqueta que identifique la tarea y el destino del que salió.

La biblioteca tiene un defecto peligroso aquí y está medido: si el campo del comando no se informa, `SnapshotFile::from_options` rellena el campo con `std::env::args_os()`, es decir con **la línea de comandos de Kesto**. El resultado sería un snapshot que dice haberse producido con los argumentos con los que se arrancó el orquestador —y en un arranque con variables por argumento, con secretos dentro—, guardado de forma permanente en el repositorio y visible en el listado. Es un campo de auditoría que, dejado a su defecto, audita lo que no debe.

#### Scenario: El snapshot graba el comando del volcado
- **GIVEN** una copia de una base de datos que termina bien
- **WHEN** se lee el snapshot
- **THEN** su comando SHALL ser el del volcado
- **AND** NO SHALL contener el nombre ni los argumentos del proceso de Kesto

#### Scenario: El snapshot no filtra los argumentos de arranque
- **GIVEN** un proceso de Kesto arrancado con un argumento que lleva una credencial
- **WHEN** la copia acaba y se lee el snapshot
- **THEN** ese argumento NO SHALL aparecer en el snapshot

#### Scenario: El snapshot lleva sus rutas y su etiqueta
- **GIVEN** una copia terminada
- **WHEN** se lee el snapshot
- **THEN** SHALL listar las rutas copiadas
- **AND** SHALL llevar la etiqueta con la que se identificó la tarea

### Requirement: Un volcado de flujo no empareja con el snapshot anterior

El archivado de un volcado SHALL desactivar el emparejamiento con el snapshot anterior, y NO SHALL dejar que la biblioteca empareje el volcado con el mismo destino de la copia previa.

Está medido, y es el hallazgo más grave de este change. El nodo que el puente fabrica para el volcado lleva tamaño cero y no lleva fechas ni inodo, porque no puede llevarlos: la longitud de un volcado por `stdout` no se conoce hasta que termina. Y el emparejamiento de la biblioteca compara exactamente esos campos. El resultado medido es que dos copias del mismo destino comparan igual —tipo, tamaño y fechas—, la segunda empareja, la biblioteca **descarta el lector sin leerlo**, y el snapshot nuevo apunta al contenido del anterior: restaurando la copia de hoy salieron los bytes de ayer, y su resumen declara «un fichero sin modificar» y cero bytes.

Que se pierda la deduplicación con la copia anterior **no** es una pérdida que haya que lamentar aquí: para un origen de flujo no hay nada que deduplicar sin leerlo, porque su nodo no puede probar que no ha cambiado. La propia biblioteca toma esa decisión en su ruta de entrada estándar, donde desactiva el emparejamiento por el mismo motivo; quien llama al archivado directamente —como hace este motor— se la salta, y por eso tiene que desactivarlo él.

#### Scenario: Dos copias del mismo destino llevan cada una su contenido
- **GIVEN** dos copias consecutivas declaradas sobre el mismo destino y la misma etiqueta, con contenido distinto
- **WHEN** se restauran las dos
- **THEN** cada una SHALL devolver su propio contenido
- **AND** la segunda NO SHALL devolver el de la primera

#### Scenario: Un volcado nuevo no reutiliza el contenido anterior
- **GIVEN** una copia anterior del mismo destino ya en el repositorio
- **WHEN** se archiva un volcado nuevo
- **THEN** el contenido del volcado en el snapshot nuevo SHALL ser distinto del de la copia anterior
- **AND** el resumen NO SHALL declarar el volcado como fichero sin modificar

#### Scenario: El tamaño que el nodo declara no es el del volcado
- **GIVEN** una copia terminada de un volcado de flujo
- **WHEN** se lee el nodo del volcado en el snapshot
- **THEN** el tamaño que declara SHALL ser cero, porque el origen no lo conoce de antemano
- **AND** el tamaño real SHALL estar en el resumen de la copia, que es donde se cuenta lo que se procesó

### Requirement: La copia no se da por buena porque el archivado devuelva un resultado correcto

El motor NO SHALL dar una ejecución por buena porque el archivado termine sin error. SHALL comprobar que el volcado se entregó **entero** y que el proceso del que salió terminó bien, y SHALL marcar la ejecución como fallida cuando alguna de las dos cosas no se cumple, aunque el archivado haya devuelto un resultado correcto.

Está medido: el archivado **silencia** el error del lector con un aviso, se lo traga y devuelve un resultado correcto **guardando el snapshot igualmente**, sin el volcado dentro —la entrada que falló no llega al árbol, así que el fichero desaparece—. Y en el peor caso medido —el productor murió y el snapshot anterior sí tenía el nodo del volcado— no hay **ni una línea de aviso**: el archivado devuelve un resultado correcto y el árbol del snapshot nuevo es idéntico al del anterior. Un volcado que no se generó acaba siendo una copia válida de los datos de ayer, y nada lo delata.

Es la peor salida posible de este change —una copia que existe, ocupa sitio y no se puede restaurar— y no se puede arreglar desde dentro del archivado. Por eso el motor comprueba por su cuenta: la señal de que el volcado se entregó entero la escribe el puente y la consulta el motor, y la condición de éxito incluye además el código de salida del proceso de extracción, que es lo que dice si el volcado se generó.

#### Scenario: Un archivado que termina bien con el volcado truncado no se da por bueno
- **GIVEN** un productor del volcado que muere a mitad, de modo que el volcado no se entrega entero
- **WHEN** la ejecución acaba
- **THEN** su estado NO SHALL ser `success`, aunque el archivado haya terminado sin error
- **AND** `error_message` SHALL llevar el motivo

#### Scenario: El aviso del archivado no es la señal
- **GIVEN** el mismo caso, en el que el archivado deja constancia en el registro
- **WHEN** la ejecución acaba
- **THEN** el estado SHALL decidirse por la señal de entrega y por el código de salida
- **AND** NO SHALL decidirse por lo que el archivado haya registrado

#### Scenario: Una copia entera se da por buena
- **GIVEN** un volcado que se entrega entero y un proceso que termina con éxito
- **WHEN** la ejecución acaba
- **THEN** su estado SHALL ser `success`
- **AND** el snapshot SHALL contener el volcado

### Requirement: La retención se aplica en tres operaciones —decidir, retirar y purgar— y solo con los tres `keep_*` que el esquema guarda

Tras un snapshot correcto, la retención SHALL aplicarse con los tres parámetros que el esquema guarda —`keep_daily`, `keep_weekly` y `keep_monthly`— y en **tres** operaciones distinguibles: primero decidir **qué snapshots** se retiran según esas reglas, después retirarlos, y por último reclamar los datos que quedaron huérfanos, calculando el plan de purga **antes** de ejecutarlo. Los parámetros de retención que el §3 no guarda SHALL quedarse con el valor por defecto de la biblioteca, y eso NO SHALL dejarse implícito. Una retención que falle NO SHALL cambiar el resultado de la copia, que ya está hecha y es correcta.

Las tres operaciones son la interfaz de la biblioteca y no un reparto de gusto: los parámetros de retención **no** son parámetros del `prune`. Viven en las reglas de retención, que se evalúan sobre los snapshots para producir la lista de los que hay que retirar; retirarlos es una operación aparte; y reclamar el espacio que ocupaban es el `prune`, que sí se calcula y se **mira** antes de ejecutarlo. Quien los confunda escribe un motor que purga datos que nunca dejaron de estar referenciados, o que retira snapshots sin reclamar nada. El SRS describe el flujo en dos tiempos —«evaluación del árbol de snapshots» y después «eliminación de datos huérfanos»—, que es esta misma secuencia con la retirada de los snapshots implícita en la primera mitad.

Con ninguno de los tres informados la biblioteca rechaza la operación por no tener ninguna regla; aquí no puede pasar, porque las tres columnas del §3 son obligatorias. Y que la retención no tumbe la copia es lo que corresponde: si la copia terminó bien y la purga falla, lo que hay que reportar es que la copia está y la purga no, no que la copia falló. Un cero suelto es una decisión —«de esta regla no conserves ninguna»— y el motor la respeta; lo que no es una decisión es que las **tres** sean cero, porque entonces no hay ninguna regla que conserve nada, la biblioteca acepta el juego por válido y el resultado no es una retención que conserva de menos sino la retirada de **todo** el historial del repositorio, incluida la copia que se acaba de hacer. El esquema, además, no pone cota a esas columnas: pone un valor por defecto, que no es lo mismo.

#### Scenario: Los tres keep_ del esquema deciden qué snapshots se retiran
- **GIVEN** una tarea con `keep_daily = 7`, `keep_weekly = 4` y `keep_monthly = 12` sobre un repositorio con snapshots de varias fechas
- **WHEN** se aplica la retención
- **THEN** los tres valores SHALL llegar a las reglas de retención
- **AND** SHALL producirse la lista de los snapshots que hay que retirar

#### Scenario: La retirada de snapshots y la purga de datos son dos operaciones
- **GIVEN** una retención que decide retirar un snapshot
- **WHEN** la retención se aplica
- **THEN** el snapshot SHALL retirarse en una operación
- **AND** la reclamación de sus datos huérfanos SHALL ser otra
- **AND** la segunda NO SHALL ocurrir antes de la primera

#### Scenario: El plan de purga se calcula antes de tocar nada
- **GIVEN** un repositorio del que se han retirado snapshots
- **WHEN** se reclaman los datos huérfanos
- **THEN** SHALL calcularse un plan antes de borrar nada
- **AND** el borrado SHALL ejecutarse sobre ese plan

#### Scenario: Una retención que falla no invalida la copia
- **GIVEN** una copia que ha terminado bien y una retención que falla
- **WHEN** la ejecución acaba
- **THEN** su estado SHALL ser `success`
- **AND** el fallo de la retención SHALL quedar registrado

#### Scenario: Una retención que no conservaría nada se rechaza
- **GIVEN** una tarea con las tres reglas de retención a cero
- **WHEN** se aplica la retención
- **THEN** SHALL fallar con un motivo propio que nombre las tres columnas
- **AND** NO SHALL retirarse ningún snapshot
- **AND** un cero suelto acompañado de otra regla informada SHALL seguir siendo una retención válida

### Requirement: Los snapshots se listan desde el repositorio y no desde la base

`GET /api/v1/snapshots?repository_id=<id>` SHALL obtener los snapshots preguntándole al **repositorio**, y NO SHALL deducirlos de las filas de `job_executions`. SHALL admitir la paginación `limit` y `offset` con los mismos límites y validación que el resto de listados —`200` de tope, `50` por defecto, `400` fuera de rango o no numérico— y SHALL devolver una envoltura con `snapshots`, `total` y `truncated`. Cada snapshot SHALL informar su identificador, su fecha, sus rutas, su etiqueta y su resumen de tamaño y número de ficheros.

`total` SHALL ser el número **exacto** de snapshots del repositorio, no el tamaño de la página ni una aproximación recortada: el paginador del panel pinta el total y el número de páginas a partir de él. Para obtenerlo, la ruta SHALL enumerar el listado del repositorio; esa enumeración es costosa, así que `limit` SHALL acotar **lo que se devuelve** —la página—, no lo que se enumera para contar.

`truncated` SHALL conservarse como aviso: SHALL valer `true` cuando la enumeración se haya topado con un tope alto de seguridad y `total` pueda por eso quedar corto, y `false` en caso contrario. El panel SHALL presentar la lista como completa solo cuando `truncated` sea `false`.

La lectura de la lista SHALL estar acotada también en **tiempo**: cuando el destino no responda, la ruta SHALL fallar rápido con el error tipado de destino inalcanzable en vez de agotar el retroceso exponencial de la biblioteca, y el error SHALL llegar al panel con su motivo legible para que pueda ofrecer reintentar. Acotar la espera es lo que evita que una vista que depende del S3 quede «cargando» durante minutos: un destino caído es un desenlace, no una espera.

El §5 llama a esta ruta «explorador de snapshots en el almacenamiento S3», y esa frase decide de dónde sale la respuesta: del almacenamiento. La base sabe qué copias **se intentaron**; el repositorio sabe qué copias **están**. Son dos listas distintas y la diferencia es justamente lo que hace útil el explorador: un snapshot que está en el repositorio y no en el histórico es una copia que alguien hizo con otra herramienta, y una ejecución en el histórico sin snapshot en el repositorio es una copia que se dio por buena y no está. Deduplicar la segunda lista de la primera escondería ese caso.

Enumerar el repositorio entero es la parte más cara de esta ruta —hay que abrir el repositorio y recorrer su índice—, y es el precio de un `total` exacto: la alternativa, contar solo la página o cortar a una ventana, dejaría al paginador mintiendo sobre cuántas páginas hay. Por eso `limit` acota la respuesta y la enumeración de conteo no: quien pregunte recibe el total real y la página que pidió, o un aviso explícito (`truncated`) si se topó con la guarda de seguridad.

#### Scenario: El listado sale del repositorio
- **GIVEN** un repositorio que contiene snapshots creados por Kesto y alguno creado por otra herramienta
- **WHEN** se pide `GET /api/v1/snapshots?repository_id=<id>`
- **THEN** SHALL listarse los dos
- **AND** NO SHALL listarse solo los que tienen fila en el histórico

#### Scenario: El listado identifica el repositorio del que sale
- **GIVEN** un identificador de repositorio que no existe
- **WHEN** se pide `GET /api/v1/snapshots?repository_id=<id>`
- **THEN** SHALL contestar `404` con la envoltura

#### Scenario: El listado va acotado
- **GIVEN** un repositorio con más snapshots que una página
- **WHEN** se pide el listado con `limit`
- **THEN** la página devuelta NO SHALL superar `limit`
- **AND** la respuesta SHALL indicar cuántos hay en total

#### Scenario: La ventana acota el número y no promete antigüedad
- **GIVEN** un repositorio con varios snapshots
- **WHEN** se pide el listado
- **THEN** lo devuelto SHALL venir ordenado de más reciente a más antigua
- **AND** el subconjunto devuelto NO SHALL prometerse como el de los más recientes

#### Scenario: Cada snapshot trae lo que pide el panel
- **GIVEN** un repositorio con al menos un snapshot
- **WHEN** se pide el listado
- **THEN** cada elemento SHALL traer su identificador, su fecha, sus rutas, su etiqueta y su resumen

#### Scenario: Un repositorio que no responde acota la espera del listado
- **GIVEN** un repositorio cuyo destino no responde
- **WHEN** se pide `GET /api/v1/snapshots?repository_id=<id>`
- **THEN** la petición SHALL fallar en un tiempo **acotado** por el tope, no tras los 36,9 s de reintentos medidos
- **AND** el error SHALL llegar con su motivo legible
- **AND** NO SHALL dejarse la petición colgada hasta agotar el retroceso exponencial de la biblioteca

#### Scenario: El total es exacto y la página va acotada por limit
- **GIVEN** un repositorio con más snapshots que una página
- **WHEN** se pide el listado con `limit=10`
- **THEN** `snapshots` NO SHALL traer más de diez elementos
- **AND** `total` SHALL ser el número exacto de snapshots del repositorio
- **AND** `truncated` SHALL ser `false`

#### Scenario: offset avanza por las páginas
- **GIVEN** un repositorio con más snapshots que una página
- **WHEN** se pide el listado con `limit=10` y después con `limit=10&offset=10`
- **THEN** la segunda página SHALL traer snapshots distintos de los de la primera

#### Scenario: Un limit fuera de rango contesta 400
- **GIVEN** el router con una sesión válida
- **WHEN** se pide el listado con `limit=201` y con `limit=abc`
- **THEN** las dos SHALL contestar `400` con la envoltura

### Requirement: La comprobación de salud es una lectura y no crea ni inicializa el repositorio

La comprobación de salud de un repositorio SHALL consultar el destino **sin inicializarlo**: NO SHALL crear un repositorio donde no lo hay. SHALL distinguir los desenlaces por los **hechos del destino** —no hay configuración, hay configuración y abre, hay configuración y no abre— y por el resultado del listado, y SHALL traducirlos a un estado legible: que responde y lista, que no hay repositorio todavía, que la passphrase no abre, que el destino no se alcanza, o que abre pero el listado falla. Cuando el destino responde y abre, SHALL además **listar instantáneas**, para que un destino alcanzable pero sin permiso de lectura no se dé por sano.

La comprobación SHALL respetar el **tope de tiempo** que esta capacidad ya impone alrededor de las operaciones que abren o listan el repositorio: un tope agotado SHALL llegar como «el destino no se alcanza», el mismo desenlace tipado que ya existe, NO SHALL convertirse en un pánico y NO SHALL publicar el motivo crudo de la dependencia ni ningún secreto. El **motivo** asociado al estado SHALL ser un texto acotado y legible para el operador, sin credenciales.

Esta capacidad NO SHALL decir «sano» sobre la base de un listado que no ocurrió: cada desenlace se decide por el hecho medido, nunca por el texto de un mensaje de error.

#### Scenario: Un destino que responde, abre y lista está sano
- **GIVEN** un destino alcanzable que contiene un repositorio con la passphrase de la fila
- **WHEN** se comprueba su salud
- **THEN** el estado SHALL ser «sano»
- **AND** SHALL haberse listado sus instantáneas

#### Scenario: Un destino sin configuración no se inicializa al comprobarlo
- **GIVEN** un destino alcanzable sin fichero de configuración
- **WHEN** se comprueba su salud
- **THEN** el estado SHALL ser «sin repositorio»
- **AND** el destino NO SHALL quedar inicializado
- **AND** NO SHALL crearse ningún fichero de configuración

#### Scenario: Una passphrase que no abre se distingue del destino inalcanzable
- **GIVEN** un destino que contiene un repositorio y una passphrase equivocada en la fila
- **WHEN** se comprueba su salud
- **THEN** el estado SHALL ser «passphrase»
- **AND** NO SHALL confundirse con «no se alcanza»

#### Scenario: Un destino que no responde falla acotado y sin secretos
- **GIVEN** una fila que describe un destino donde nadie responde
- **WHEN** se comprueba su salud
- **THEN** el estado SHALL ser «no se alcanza» en un tiempo acotado por el tope
- **AND** el motivo NO SHALL contener credenciales ni el texto crudo de la dependencia

#### Scenario: Un destino que abre pero no lista no se da por sano
- **GIVEN** un destino que abre pero cuyo listado de instantáneas falla
- **WHEN** se comprueba su salud
- **THEN** el estado SHALL distinguir el fallo de listado
- **AND** NO SHALL declararse «sano»

### Requirement: Los bytes únicos del repositorio se miden con una lectura que no inicializa el destino

La capacidad `repository` SHALL ofrecer una lectura de los **bytes únicos** del repositorio: el tamaño, en bytes, del contenido deduplicado que las instantáneas **del propio repositorio** tienen referenciado. La cifra SHALL computarse con la misma estadística del plan de purga que ya usa la retención —la de tamaños por tipo de blob del plan calculado con las opciones por defecto— y el plan NO SHALL ejecutarse: calcularlo es una lectura, y calcularlo NO SHALL escribir nada en el destino.

La deduplicación es **per-repositorio** y la métrica NO SHALL cruzar repositorios: dos repositorios que compartan bucket —o incluso credenciales— NO SHALL repartirse ni compensarse blobs entre sí, porque cada uno tiene su propia passphrase y su propio packing. La métrica SHALL ser correcta con uno o con N endpoints S3.

La lectura SHALL seguir la misma regla que la comprobación de salud: NO SHALL crear ni inicializar el repositorio. Un destino sin repositorio SHALL contestar que no hay repositorio —el destino queda intacto—, y quien consuma la métrica SHALL tratar ese desenlace como **cero bytes únicos**, no como un fallo. Un destino que no responde o una passphrase que no abre SHALL seguir siendo fallos de la lectura, no ceros: sustituirlos por un cero sería enseñar una cifra inventada donde hay un problema.

#### Scenario: La métrica cuenta el contenido deduplicado del propio repositorio

- **GIVEN** un repositorio con varias instantáneas que comparten contenido deduplicado
- **WHEN** se mide sus bytes únicos
- **THEN** la cifra SHALL ser la del contenido referenciado por sus instantáneas —los blobs en uso, medidos como los mide el plan de purga—
- **AND** NO SHALL ser la suma del tamaño lógico de cada instantánea

#### Scenario: Calcular la métrica no escribe en el destino

- **GIVEN** un repositorio cuyo destino se pone en solo lectura
- **WHEN** se mide sus bytes únicos
- **THEN** la lectura SHALL terminar con una cifra y sin escribir nada en el destino

#### Scenario: Un destino sin repositorio no se inicializa y vale cero

- **GIVEN** una fila de repositorio cuyo destino no tiene ningún repositorio
- **WHEN** se mide sus bytes únicos
- **THEN** el destino NO SHALL inicializarse
- **AND** la lectura SHALL contestar que no hay repositorio, desenlace que el consumidor SHALL tratar como cero bytes únicos

#### Scenario: Un destino que no responde no se convierte en cero

- **GIVEN** un repositorio cuyo destino no contesta
- **WHEN** se mide sus bytes únicos
- **THEN** la lectura SHALL fallar con su error de destino inalcanzable
- **AND** NO SHALL contestarse una cifra

#### Scenario: Dos repositorios en el mismo bucket no se deduplican entre sí

- **GIVEN** dos repositorios que apuntan al mismo bucket, cada uno con su passphrase y su packing
- **WHEN** se mide los bytes únicos de cada uno
- **THEN** cada cifra SHALL cubrir solo el contenido referenciado por las instantáneas de su propio repositorio
- **AND** ninguna SHALL rebajar ni repartir su cifra por lo que guarda el otro
