## MODIFIED Requirements

### Requirement: El alta y la edición de un repositorio validan el `endpoint`

`POST /api/v1/repositories` y `PUT /api/v1/repositories/{id}` SHALL validar el campo `endpoint` **antes** de escribir la fila y antes de hablar con el destino. Cuando la validación falle, la petición SHALL contestar `400` nombrando el campo `endpoint` y NO SHALL escribirse ni modificarse ninguna fila.

El `endpoint` SHALL ser una URL absoluta con esquema y host. SHALL aceptarse el esquema `https`; el esquema `http` SHALL rechazarse salvo que la configuración conceda el permiso explícito —ver la capability `config`—.

Sobre el host, con permiso o sin él:

- SHALL rechazarse **siempre** la dirección de enlace local (`169.254.0.0/16`, `fe80::/10`) —que incluye la de metadatos de la nube, `169.254.169.254`—, la de metadatos IPv6 de AWS (`fd00:ec2::254`) y la no especificada (`0.0.0.0`, `::`);
- SHALL rechazarse **salvo permiso explícito** el loopback (`127.0.0.0/8`, `::1`) y un nombre `localhost` o terminado en `.localhost`;
- SHALL aceptarse el rango privado (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7`) y las direcciones públicas.

Esas tres reglas SHALL aplicarse igual a una **dirección literal** del `endpoint` y a **cada una de las direcciones a las que resuelva un nombre**.

Cuando el host sea un nombre que no sea `localhost` ni termine en `.localhost`, SHALL resolverse en el borde, con el puerto del `endpoint` o, si no lo lleva, el del esquema. El valor SHALL rechazarse si **cualquiera** de las direcciones resueltas cae en una clase rechazada: un nombre que resuelva a la vez a una dirección privada y a la de metadatos NO SHALL aceptarse por tener una dirección buena.

Un nombre que **no resuelve** —el resolvedor falla o devuelve una lista vacía— NO SHALL rechazarse por ese solo hecho: no hay dirección que juzgar, y la falta de resolución es un asunto de disponibilidad que el alta ya cubre con su comprobación de conectividad. Un corte de DNS NO SHALL convertir la edición de un repositorio en un `400`.

El nombre `localhost` y los terminados en `.localhost` SHALL rechazarse por su forma, **sin** resolverlos.

Una dirección IPv6 que lleve **embebida** una IPv4 —la forma IPv4-mapeada `::ffff:a.b.c.d` (RFC 4291) y el prefijo NAT64 bien conocido `64:ff9b::/96` (RFC 6052)— SHALL juzgarse por esa IPv4, porque es la dirección que de verdad se alcanza: `https://[::ffff:127.0.0.1]` es loopback y `https://[::ffff:169.254.169.254]` es la dirección de metadatos. La regla SHALL valer igual para una dirección literal y para una que llegue por la resolución de un nombre.

Un `endpoint` que lleve credenciales embebidas (`https://usuario:clave@host`) SHALL rechazarse siempre: acabarían escritas en la fila y en los registros.

El mensaje del `400` SHALL nombrar el campo y NO SHALL repetir el valor recibido. Cuando el rechazo venga de una dirección resuelta, el mensaje SHALL decir la clase —loopback, enlace local, metadatos o no especificada— y NO SHALL incluir la dirección concreta.

El porqué del rango privado permitido: el destino natural de Kesto es un almacén S3 autoalojado —MinIO, SeaweedFS— en la red interna, y rechazarlo dejaría el producto inservible para su uso más común. Lo que se cierra es el **loopback** del propio proceso y la **dirección de metadatos**, donde viven las credenciales de instancia de la máquina.

El porqué del borde y no del motor: la edición NO SHALL conectar con el destino, así que una comprobación dentro del motor no la alcanzaría y una fila podría quedar guardada con un `endpoint` inadmisible. El alta SHALL conservar su comprobación de conectividad: la validación del `endpoint` es una puerta previa, no un sustituto, y NO SHALL uniformarse la respuesta del alta según el destino responda o no.

**Limitación declarada — DNS rebinding.** La validación SHALL entenderse contra el caso estático y NO SHALL presentarse como defensa frente a un cambio de DNS entre la comprobación y la conexión: la dirección con la que el cliente S3 conecta NO SHALL fijarse a la que se resolvió en el borde. Fijarla exige sustituir el transporte HTTP del cliente; `rustic_backend` 0.8.0 construye su propio `reqwest::Client` desde un mapa de opciones, sin clave de resolución y sin constructor desde un `Operator` propio, y el transporte por omisión de `opendal` se instala antes de `main`. Esa ventana se sigue en un issue aparte y NO SHALL cerrarse este issue declarándola resuelta. La consulta de resolución SHALL acotarse en el tiempo; agotado el plazo SHALL tratarse como un nombre que no resuelve. La validación NO SHALL revalidar las filas guardadas antes del cambio: la puerta está en el alta y en la edición. La resolución es una consulta DNS del proceso, así que un operador autenticado SHALL poder provocar consultas a nombres que él elige; eso NO SHALL considerarse una defensa.

#### Scenario: Un endpoint por `http` se rechaza sin permiso
- **GIVEN** un alta cuyo `endpoint` es `http://almacen.example.test:9000` y sin permiso declarado
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`
- **AND** NO SHALL escribirse ninguna fila

#### Scenario: Un endpoint a loopback se rechaza sin permiso
- **GIVEN** un alta cuyo `endpoint` es `http://127.0.0.1:9000` y sin permiso declarado
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: La dirección de metadatos se rechaza incluso con permiso
- **GIVEN** un alta cuyo `endpoint` es `https://169.254.169.254` y el permiso declarado
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Una IPv4 embebida en una IPv6 se juzga por la IPv4
- **GIVEN** un alta cuyo `endpoint` es `https://[::ffff:127.0.0.1]:9000` y sin permiso declarado
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`
- **AND** lo mismo SHALL cumplirse para la forma NAT64 `https://[64:ff9b::7f00:1]:9000`
- **AND** con el permiso declarado, `https://[::ffff:127.0.0.1]:9000` SHALL admitirse como se admite `127.0.0.1`

#### Scenario: Con permiso, un endpoint local y en claro se acepta
- **GIVEN** un alta cuyo `endpoint` es `http://127.0.0.1:9000` y el permiso declarado
- **WHEN** se atiende la petición
- **THEN** la petición SHALL pasar la validación del `endpoint`
- **AND** su desenlace SHALL depender de la conectividad, como en cualquier alta

#### Scenario: El rango privado se acepta por `https`
- **GIVEN** un alta cuyo `endpoint` es `https://192.168.1.10:9000`
- **WHEN** se atiende la petición
- **THEN** la petición SHALL pasar la validación del `endpoint`

#### Scenario: Un esquema que no es `http` ni `https` no vale
- **GIVEN** un alta cuyo `endpoint` es `ftp://almacen.example.test`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Un valor que no es una URL absoluta no vale
- **GIVEN** un alta cuyo `endpoint` es `almacen.example.test:9000`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Un endpoint con credenciales embebidas no vale
- **GIVEN** un alta cuyo `endpoint` es `https://usuario:clave@almacen.example.test`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Un nombre que resuelve a loopback se rechaza sin permiso
- **GIVEN** un alta cuyo `endpoint` es `https://almacen.example.test:9000` y sin permiso declarado
- **AND** `almacen.example.test` resuelve a `127.0.0.1`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint` y la causa —el nombre resuelve a loopback—
- **AND** NO SHALL escribirse ninguna fila

#### Scenario: Un nombre que resuelve a la dirección de metadatos se rechaza incluso con permiso
- **GIVEN** un alta cuyo `endpoint` es `https://almacen.example.test:9000` y el permiso declarado
- **AND** `almacen.example.test` resuelve a `169.254.169.254`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Basta una dirección rechazada entre las resueltas
- **GIVEN** un alta cuyo `endpoint` es `https://almacen.example.test:9000` y sin permiso declarado
- **AND** `almacen.example.test` resuelve a `192.168.1.10` y a `169.254.169.254`
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`

#### Scenario: Un nombre que resuelve a una dirección privada se acepta
- **GIVEN** un alta cuyo `endpoint` es `https://almacen.example.test:9000`
- **AND** `almacen.example.test` resuelve a `192.168.1.10`
- **WHEN** se atiende la petición
- **THEN** la petición SHALL pasar la validación del `endpoint`

#### Scenario: Con permiso, un nombre que resuelve a loopback se acepta
- **GIVEN** un alta cuyo `endpoint` es `https://almacen.example.test:9000` y el permiso declarado
- **AND** `almacen.example.test` resuelve a `127.0.0.1`
- **WHEN** se atiende la petición
- **THEN** la petición SHALL pasar la validación del `endpoint`

#### Scenario: Un nombre que no resuelve no se rechaza por la validación
- **GIVEN** un `endpoint` `https://almacen.example.invalid:9000` y un resolvedor que falla
- **WHEN** se da de alta o se edita el repositorio
- **THEN** la validación del `endpoint` NO SHALL contestar `400`
- **AND** el desenlace SHALL ser el que corresponda por la conectividad —`502` en el alta— o la escritura de la fila —en la edición—

#### Scenario: La edición aplica la misma regla
- **GIVEN** un repositorio existente y un `PUT` que le pone un `endpoint` por `http` sin permiso declarado
- **WHEN** se atiende la petición
- **THEN** SHALL contestar `400` nombrando el campo `endpoint`
- **AND** la fila NO SHALL cambiar

#### Scenario: El alta conserva su comprobación de conectividad
- **GIVEN** un alta con un `endpoint` válido contra un destino que no responde
- **WHEN** se atiende la petición
- **THEN** SHALL contestar el error de destino inalcanzable con la envoltura
- **AND** NO SHALL quedar fila en la base
