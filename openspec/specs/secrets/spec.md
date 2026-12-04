# secrets Specification

## Purpose
El trato de las credenciales: mientras viven en memoria, un tipo que redacta su contenido al formatearse, lo expone solo por un método explícito y lo borra al caer, y el volcado de arranque, que describe la configuración efectiva sin publicar ninguna credencial; y mientras viven en la base, los tres secretos de `repositories` y `backup_targets` cifrados con AES-256-GCM bajo el sobre `v2:<sal>:<nonce>:<cifrado>` —o el `v1:<nonce>:<cifrado>` legacy, que se sigue leyendo—, con nonce aleatorio por valor, sal aleatoria por valor persistida en el sobre para `v2:` y una clave derivada de `KESTO_MASTER_KEY` con Argon2id (`v2:`) o HKDF-SHA256 (`v1:`) y etiqueta constante, más el descifrado que falla en alto en vez de devolver un secreto vacío. Existe porque ese volcado es una funcionalidad deseable —dice de un vistazo con qué está corriendo el servicio— y con un `String` corriente publicaría la clave maestra, la de firma y el secreto del proveedor; y porque un secreto en claro en el fichero de la base lo publica ante cualquiera que lea ese fichero.

## Requirements

### Requirement: `SecretString` no revela su contenido al formatearse

`SecretString` SHALL redactar su contenido en `Display` y en `Debug`, SHALL exponerlo únicamente por un método explícito, y SHALL borrar el contenido de la memoria cuando el valor cae.

#### Scenario: `Debug` no revela el secreto
- **GIVEN** un `SecretString` con el valor `s3cr3t-muy-largo-y-distinguible`
- **WHEN** se formatea con `{:?}`
- **THEN** la salida NO SHALL contener el valor
- **AND** la salida SHALL indicar que está redactado

#### Scenario: `Display` tampoco
- **GIVEN** el mismo `SecretString`
- **WHEN** se formatea con `{}`
- **THEN** la salida NO SHALL contener el valor

#### Scenario: El valor solo sale por el método explícito
- **GIVEN** el mismo `SecretString`
- **WHEN** se pide su valor por el método dedicado
- **THEN** SHALL devolver `s3cr3t-muy-largo-y-distinguible`

### Requirement: El volcado de arranque describe la configuración sin publicar credenciales

El arranque SHALL registrar una sola vez la configuración efectiva, a nivel `info`, y NO SHALL incluir en ella el valor de `KESTO_SECRET`, `KESTO_MASTER_KEY` ni `OIDC_CLIENT_SECRET` —ni el valor, ni truncado, ni su longitud, ni derivado alguno— a ningún nivel de `RUST_LOG`.

El volcado SHALL seguir describiendo el resto de la configuración: es lo que lo hace útil, y es lo que convierte esta restricción en algo comprobable.

#### Scenario: Las tres credenciales aparecen redactadas
- **GIVEN** una configuración con las tres credenciales a valores distinguibles
- **WHEN** se registra el volcado de arranque
- **THEN** ninguna de las tres SHALL aparecer en la salida
- **AND** la salida SHALL mostrar la dirección de escucha y el modo de autenticación efectivos

#### Scenario: El nivel de depuración no las publica tampoco
- **GIVEN** `RUST_LOG=trace`
- **WHEN** la aplicación arranca y carga su configuración
- **THEN** ninguna línea del log SHALL contener el valor de ninguna de las tres credenciales

### Requirement: Un secreto se guarda cifrado y no se puede leer del fichero

Los secretos que viven en la base de datos —`repositories.secret_access_key`, `repositories.passphrase` y `backup_targets.db_password`— SHALL escribirse **cifrados**, con un AEAD AES-256-GCM, y el valor almacenado SHALL llevar un **prefijo de versión** con una de estas dos formas:

```
v1:<nonce en base64>:<texto cifrado en base64>
v2:<sal en base64>:<nonce en base64>:<texto cifrado en base64>
```

El nonce SHALL ser **aleatorio por valor**, nunca fijo ni derivado de la clave: un nonce repetido con la misma clave rompe el AEAD —revela que dos secretos son iguales y permite ataques con texto claro conocido—, así que repetirlo NO SHALL ocurrir ni siquiera entre dos valores idénticos. Como consecuencia, guardar dos veces el mismo secreto SHALL producir dos textos cifrados **distintos**.

**Para `v2:`**, la sal SHALL ser **aleatoria por valor** —16 bytes, generada con `OsRng`—, **persistida dentro del sobre** y única por valor cifrado: es lo que hace que dos filas con el mismo secreto no compartan clave derivada. La derivación para `v2:` SHALL usar **Argon2id** con esa sal y parámetros de coste fijos en código. El AEAD para `v2:` SHALL usar **AAD = `kesto/secrets/v2`**, que ata el sobre a su **dominio de uso** —los secretos en reposo frente a los tokens de API, que usan otro esquema— y hace que un sobre de un dominio no valga en el otro. **No** protege contra reordenar columnas de la misma tabla: el AAD es una constante y la sal viaja dentro del sobre, así que copiar `secret_access_key` sobre `passphrase` en la misma fila descifra bien.

El prefijo de versión SHALL permitir que un esquema de cifrado posterior conviva con éste sin migrar las filas ya escritas: la capa de descifrado elige por el prefijo, y por eso el prefijo forma parte del valor y no de la configuración.

**Escritura:** `Clave::cifrar` SHALL escribir **siempre `v2:`**, tanto en las altas como en las actualizaciones.

**Lectura:** `Clave::descifrar` SHALL leer **ambos formatos**, despachando por el prefijo. De ahí sale la **migración perezosa**: el primer `UPDATE` de un secreto lo re-cifra a `v2:`, y una fila `v1:` que nunca se actualiza sigue legible indefinidamente.

La columna SHALL seguir siendo `TEXT` y el texto en claro NO SHALL aparecer en el fichero `.db`, en ninguno de sus ficheros asociados —`-wal` y `-shm`— ni en ninguna copia de seguridad del mismo. La comprobación SHALL hacerse **leyendo el fichero en crudo**, no consultando la capa de acceso: lo que se está afirmando es una propiedad del fichero, y una consulta que pasa por la capa que descifra no la prueba.

#### Scenario: El valor guardado lleva el prefijo de versión
- **GIVEN** un alta de repositorio con su `secret_access_key`
- **WHEN** se lee la columna en crudo desde la base
- **THEN** el valor SHALL empezar por `v2:`
- **AND** SHALL tener **cuatro** partes separadas por `:` —prefijo, sal, nonce y texto cifrado—

#### Scenario: El valor guardado conserva el prefijo `v1:` de las filas anteriores
- **GIVEN** una fila escrita antes de este cambio, con el sobre `v1:`
- **WHEN** se lee la columna en crudo desde la base sin actualizar la fila
- **THEN** el valor SHALL seguir empezando por `v1:`
- **AND** SHALL tener tres partes separadas por `:`

#### Scenario: El secreto no aparece en claro en el fichero
- **GIVEN** una base con un repositorio y un target dados de alta, con secretos de valores distinguibles y largos
- **WHEN** se busca cada uno de esos valores literalmente en el contenido del fichero `.db` y en sus ficheros `-wal` y `-shm`
- **THEN** ninguna de las apariciones SHALL encontrarse
- **AND** la búsqueda SHALL haberse hecho sobre el fichero, no a través de la capa de acceso

#### Scenario: Dos cifrados del mismo secreto son distintos
- **GIVEN** dos altas con el mismo valor de secreto
- **WHEN** se comparan los valores almacenados en las dos filas
- **THEN** los dos textos cifrados NO SHALL ser iguales
- **AND** los dos nonces NO SHALL ser iguales
- **AND** las dos sales del sobre `v2:` NO SHALL ser iguales

#### Scenario: La lectura por la capa de acceso devuelve el valor original
- **GIVEN** un secreto dado de alta con un valor conocido
- **WHEN** se lee la fila por la capa de acceso
- **THEN** el secreto SHALL ser el valor original
- **AND** el prefijo de versión NO SHALL aparecer en el valor devuelto

### Requirement: El descifrado falla en alto y no devuelve un secreto vacío

Descifrar un valor con un **prefijo desconocido**, con una **sal de longitud equivocada** o un **nonce de longitud equivocada**, con un **texto cifrado manipulado** —que el AEAD no autentica, AAD incluido— o con un **valor en claro** SHALL ser un error tipado. En ninguno de esos casos SHALL devolverse un secreto vacío, un secreto truncado ni un valor parcial.

Es el requisito que evita el fallo silencioso, y por eso cada caso tiene su escenario. Un descifrado que devuelve la cadena vacía convierte un fichero corrupto, una clave rotada o una fila manipulada en un repositorio que se configura **sin credenciales** y falla más tarde, en el motor, con un error que habla de S3 y no de la base. El AEAD ya autentica el texto cifrado: la regla es no tragarse ese veredicto.

El error SHALL conservar la causa para el registro del servidor y NO SHALL incluir el valor cifrado, la sal ni el nonce en el mensaje que sale del proceso.

#### Scenario: Un prefijo desconocido no se descifra
- **GIVEN** un valor almacenado que empieza por `v3:` o por un prefijo inventado
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error
- **AND** NO SHALL devolverse un secreto vacío ni parcial

#### Scenario: Una sal de longitud equivocada en `v2:` no se descifra
- **GIVEN** un valor `v2:` cuya sal decodifica a una longitud distinta de 16 bytes
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error
- **AND** NO SHALL devolverse un secreto vacío

#### Scenario: Un nonce de longitud equivocada no se descifra
- **GIVEN** un valor `v1:` o `v2:` cuyo nonce decodifica a una longitud distinta de la del algoritmo
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error
- **AND** NO SHALL devolverse un secreto vacío

#### Scenario: Un texto cifrado manipulado no se descifra
- **GIVEN** un valor `v1:` o `v2:` en regla al que se le ha cambiado un byte del texto cifrado
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error, porque el AEAD no autentica
- **AND** NO SHALL devolverse un secreto parcial

#### Scenario: Una sal cambiada en `v2:` no descifra
- **GIVEN** un valor `v2:` en regla al que se le sustituye la sal por otra sal válida de 16 bytes
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error de autenticación
- **AND** NO SHALL devolverse un secreto vacío ni parcial

#### Scenario: Un `v2:` con otro AAD no se descifra (cruce de dominio)
- **GIVEN** un valor `v2:` cifrado con el AAD `kesto/secrets/v2`
- **WHEN** se intenta descifrar con un AAD distinto, como el de los tokens de API
- **THEN** SHALL devolverse un error de autenticación
- **AND** NO SHALL devolverse un secreto vacío ni parcial

#### Scenario: Un valor en claro no se descifra
- **GIVEN** una fila cuyo secreto se ha escrito en claro, sin el sobre de cifrado
- **WHEN** se lee la fila por la capa de acceso
- **THEN** SHALL devolverse un error
- **AND** NO SHALL devolverse ese valor en claro como si fuera un secreto legítimo

#### Scenario: El error no publica el valor cifrado
- **GIVEN** un fallo de descifrado
- **WHEN** se formatea el error
- **THEN** el mensaje NO SHALL contener el valor cifrado, ni la sal, ni el nonce
- **AND** NO SHALL contener el valor en claro

### Requirement: La clave de cifrado se deriva de `KESTO_MASTER_KEY` y nunca acompaña al dato

La clave de cifrado SHALL derivarse de `KESTO_MASTER_KEY` con **dos algoritmos, según el formato del sobre**:

1. **Para `v1:` (compatibilidad):** **HKDF-SHA256**, con una etiqueta `info` **fija y versionada** —`kesto/secrets/v1`— y la sal del propio HKDF (`None`).
2. **Para `v2:`:** **Argon2id** (versión `0x13`, `Algorithm::Argon2id`), con **sal aleatoria por valor de 16 bytes persistida en el sobre** y parámetros de coste **fijos en código**: `m = 19456` KiB (19 MiB), `t = 2`, `p = 1`. La salida SHALL ser de 32 bytes —la clave de AES-256—.

En **ningún caso** la clave derivada SHALL almacenarse junto al dato, ni en la base, ni en una columna, ni en una variable global. Las etiquetas `kesto/secrets/v1` y `kesto/secrets/v2` SHALL ser **constantes en el código** y no configurables: cambiarlas cambia todas las claves derivadas, y una etiqueta que se puede tocar por variable de entorno es una forma de perder los secretos sin haber rotado nada. El dominio de separación de `v2:` SHALL lograrse con la **sal única por valor** y el **AAD = `kesto/secrets/v2`** del AEAD.

`KESTO_MASTER_KEY` NO SHALL guardarse en la base en ninguna forma, y su valor NO SHALL aparecer en ningún registro —ni entero, ni truncado, ni su longitud, ni derivado alguno—, como ya fija el requisito «El volcado de arranque describe la configuración sin publicar credenciales» de esta capability.

**Rotar `KESTO_MASTER_KEY` deja ilegibles los secretos ya guardados** —los `v1:` y los `v2:`—, y eso es un límite **aceptado** —un non-goal del change—, no un olvido: no hay clave de datos envuelta por una clave maestra rotable, porque eso sería un segundo sistema de claves que nadie ha pedido. La rotación es una **operación con plan** —re-cifrar las filas con la maestra nueva, conservando la vieja para leer—, no un cambio de variable, y se documenta en `docs/ENTORNO.md` y `docs/ARQUITECTURA.md`.

#### Scenario: La clave no se guarda en la base
- **GIVEN** una base con secretos cifrados
- **WHEN** se busca el valor de `KESTO_MASTER_KEY` en el contenido de la base
- **THEN** NO SHALL aparecer
- **AND** NO SHALL existir ninguna columna que lo contenga

#### Scenario: La etiqueta de derivación es fija
- **GIVEN** dos ejecuciones del proceso con la misma `KESTO_MASTER_KEY`
- **WHEN** se deriva la clave de cifrado para `v1:` en cada una
- **THEN** las dos claves derivadas SHALL ser iguales
- **AND** SHALL depender solo de la clave maestra y de la etiqueta constante `kesto/secrets/v1`

#### Scenario: La derivación `v2:` (Argon2id) es determinista dada la misma sal
- **GIVEN** una `KESTO_MASTER_KEY` fija y una sal fija de 16 bytes
- **WHEN** se deriva la clave para `v2:` dos veces con esa sal
- **THEN** las dos claves derivadas SHALL ser iguales
- **AND** SHALL depender de la clave maestra, de la sal y de los parámetros fijos

#### Scenario: Cambiar la sal en `v2:` cambia la clave derivada
- **GIVEN** una `KESTO_MASTER_KEY` fija
- **WHEN** se deriva la clave para `v2:` con dos sales distintas
- **THEN** las dos claves derivadas SHALL ser distintas

#### Scenario: Cambiar la clave maestra deja los secretos ilegibles
- **GIVEN** una base con secretos cifrados, `v1:` y `v2:`, con una `KESTO_MASTER_KEY`
- **WHEN** la aplicación arranca con otra `KESTO_MASTER_KEY` y se lee una de esas filas
- **THEN** SHALL devolverse un error de descifrado
- **AND** NO SHALL devolverse un secreto vacío

#### Scenario: La clave maestra no aparece en el registro al cifrar ni al descifrar
- **GIVEN** `RUST_LOG=trace` y una operación de alta y otra de lectura con secreto `v2:`
- **WHEN** se revisa la salida del registro
- **THEN** ninguna línea SHALL contener el valor de `KESTO_MASTER_KEY` ni el de la clave derivada
- **AND** ninguna línea SHALL contener la sal, el nonce, el texto cifrado ni el valor en claro

### Requirement: Un secreto en tránsito hacia la base no se filtra al registrarlo

El tipo que envuelve un secreto mientras viaja entre la configuración, la capa de acceso y la base NO SHALL revelar su contenido al formatearse con `Display` ni con `Debug`, y SHALL exponerlo únicamente por un método explícito. Es el mismo trato que ya fija el requisito «`SecretString` no revela su contenido al formatearse» de esta capability, y aquí se declara cómo se aplica a los secretos que van y vienen de la base: los tres campos cifrados de `repositories` y `backup_targets` SHALL circular como `SecretString`, no como `String`.

El cumplimiento NO SHALL depender de un cuidado manual en cada llamada de registro: si el secreto es un `String` corriente, basta un `#[derive(Debug)]` en la entidad para publicarlo, y eso no se revisa en una revisión de código. Con el tipo, la redacción la lleva el tipo.

Como consecuencia, el `Debug` de las entidades que contienen secretos NO SHALL publicarlos: o los campos son `SecretString`, o la entidad no deriva `Debug`. Y el valor descifrado SHALL salir de la capa de acceso ya envuelto, no como una cadena suelta que quien llame tenga que acordarse de envolver.

#### Scenario: El `Debug` de la entidad no publica el secreto
- **GIVEN** un repositorio leído de la base, con su `secret_access_key` y su `passphrase`
- **WHEN** se formatea la entidad con `{:?}`
- **THEN** la salida NO SHALL contener ninguno de los dos valores
- **AND** SHALL indicar que están redactados

#### Scenario: El secreto solo sale por el método explícito
- **GIVEN** un target leído de la base con su `db_password`
- **WHEN** se pide el valor por el método dedicado
- **THEN** SHALL devolver el valor original
- **AND** NO SHALL hacerlo ningún otro camino

#### Scenario: El registro de una lectura no publica el secreto
- **GIVEN** `RUST_LOG=trace`
- **WHEN** se da de alta un repositorio y un target, y después se leen y se actualizan
- **THEN** ninguna línea del registro SHALL contener el valor de ninguno de los tres secretos
- **AND** NO SHALL contener tampoco su forma cifrada

### Requirement: Un secreto que entra por el cuerpo de una petición viaja envuelto y no se puede publicar formateándolo

Los tipos de la API que reciben un cuerpo con credenciales SHALL declarar `secret_access_key`, `passphrase` y `db_password` como `SecretString`, y NO SHALL declararlos como `String`.

Para que lo anterior sea posible, `SecretString` SHALL implementar `Deserialize` **a mano**, y NO SHALL implementarlo derivándolo. El porqué: `SecretString` guarda su valor en un `Zeroizing<String>`, y el `Deserialize` de `Zeroizing` existe en `zeroize` 1.9.1 pero detrás de su feature `serde` —una dependencia **opcional**, hoy apagada—, así que un `#[derive(Deserialize)]` sobre el tipo del cuerpo no compila tal cual. Encender esa feature resolvería el `derive`, pero es una decisión con motivo, no una imposibilidad: activaría la feature para **todo el grafo** que usa `zeroize` —`crypto-bigint`, `elliptic-curve`, `ecdsa`, `p256`, `p384`, `primeorder`…—, porque las features de Cargo son **aditivas y se unifican por crate**, y dejaría una invariante de seguridad de este crate colgando de una feature de terceros. La implementación manual son unas pocas líneas, pasa por `SecretString::new` —así el envoltorio `Zeroizing` no se puede saltar— y deja la redacción del secreto donde se audita: en este crate.

La otra mitad de la pareja es la que sostiene todo el diseño: `Serialize` NO SHALL implementarse. Al no haberlo, un DTO de respuesta que llevara una credencial **no compila** —la fuga deja de depender de que nadie se equivoque al escribir el tipo de respuesta y pasa a ser imposible de escribir—. Este requisito NO lleva escenario propio para esa mitad a propósito, y el porqué hay que dejarlo escrito: es una propiedad de **compilación**, no de ejecución, y comprobarla exigiría una dependencia de comprobación de compilación (`trybuild`) que este change ha declarado **no** añadir. Lo que sí se comprueba en ejecución es la mitad positiva —que el `Debug` del tipo del cuerpo redacta y que el valor solo sale por el método explícito—, que ya tiene sus escenarios.

El porqué es el mismo que ya fija el requisito «Un secreto en tránsito hacia la base no se filtra al registrarlo» de esta capability para las entidades, aplicado al borde nuevo: con un `String` corriente, un `#[derive(Debug)]` en el tipo del cuerpo —lo primero que se escribe al depurar un manejador que no se comporta— publica la credencial en la línea de registro, y eso no se detecta en una revisión de código. Con el tipo, la redacción la lleva el tipo y el valor solo sale por el método explícito, que es un sitio contable.

La consecuencia práctica SHALL ser que el valor llegue a la capa de acceso **ya envuelto**, sin pasar por una cadena suelta: quien llame no tiene que acordarse de envolver lo que acaba de deserializar, porque lo deserializado ya viene envuelto.

Este requisito NO SHALL confundirse con el del vacío: que un campo ausente conserve el valor almacenado y que uno vacío se rechace con `400` lo fija la capability de los recursos, que es donde vive el contrato del cuerpo.

#### Scenario: El Debug del tipo del cuerpo no publica la credencial
- **GIVEN** un cuerpo deserializado con una credencial de valor distinguible
- **WHEN** se formatea el tipo con `{:?}`
- **THEN** la salida NO SHALL contener el valor
- **AND** SHALL indicar que está redactada

#### Scenario: El valor solo sale por el método explícito
- **GIVEN** el mismo cuerpo deserializado
- **WHEN** se pide la credencial por el método dedicado
- **THEN** SHALL devolver el valor original
- **AND** NO SHALL hacerlo ningún otro camino

#### Scenario: La credencial que entró por la API no aparece en claro en el fichero
- **GIVEN** un alta hecha **a través de la API** con una credencial de valor distinguible y largo
- **WHEN** se busca ese valor literalmente en el contenido del fichero `.db` y en sus ficheros `-wal` y `-shm`
- **THEN** no SHALL encontrarse ninguna aparición
- **AND** la búsqueda SHALL haberse hecho sobre el fichero, no a través de la capa de acceso

### Requirement: Ningún manejador registra el cuerpo de una petición

Los manejadores de la API NO SHALL registrar el **cuerpo** de una petición —ni en crudo, ni como `serde_json::Value`, ni campo a campo por su valor— a ningún nivel de `RUST_LOG`. Lo que SHALL registrarse es **qué** ocurrió, con la identidad del recurso afectado cuando la haya, y nunca el contenido del cuerpo.

El porqué es que la red de tipo del requisito anterior solo cubre el camino **deserializado**: el cuerpo en crudo —los bytes, o el `Value` de `serde_json` antes de mapearlo— no pasa por ningún `SecretString`, y su `Debug` publica las tres credenciales tal cual. Registrar el cuerpo crudo es, además, lo primero que se improvisa al depurar por qué una petición no se acepta, así que la regla tiene que estar escrita antes de que alguien la necesite.

El texto del intérprete cuando un cuerpo se rechaza NO SHALL registrarse tampoco, y el porqué —puede ecoar el valor del campo— lo fija la capability de la forma de la API, que es donde vive esa frontera; aquí solo se declara que el manejador no lo añade por su cuenta.

#### Scenario: El registro de un alta por la API no publica la credencial
- **GIVEN** `RUST_LOG=trace` y un alta hecha a través de la API con credenciales de valores distinguibles
- **WHEN** se revisa la salida del registro del proceso
- **THEN** ninguna línea SHALL contener ninguna de las credenciales
- **AND** SHALL existir la traza de que la petición se atendió, sin el cuerpo

#### Scenario: Un rechazo de validación no pone el cuerpo en el registro
- **GIVEN** `RUST_LOG=trace` y un alta que no pasa la validación, con una credencial de valor distinguible
- **WHEN** se revisa la salida del registro
- **THEN** SHALL quedar la traza del campo que no cumplía
- **AND** la salida NO SHALL contener la credencial
- **AND** NO SHALL contener el cuerpo de la petición

### Requirement: Una credencial presente y débil impide el arranque

`KESTO_MASTER_KEY` —obligatoria siempre— SHALL medir al menos **32 caracteres**, y una que esté presente y mida menos SHALL ser un error de arranque que nombre la variable y el mínimo. La credencial **vacía** cuenta como débil: una variable definida pero vacía NO SHALL tratarse como ausente ni aceptarse por el solo hecho de estar.

`KESTO_SECRET` SHALL medir esos mismos 32 caracteres **cuando el modo sea `Oidc`**, que es cuando se usa y cuando es obligatoria. Sin proveedor de identidad la variable NO SHALL leerse ni validarse: no hay sesión que firmar, así que no SHALL poder impedir el arranque del modo de desarrollo.

El error NO SHALL incluir el valor de la credencial.

La credencial **ausente** NO SHALL confundirse con una débil: la ausencia la decide `config`, y en modo `Disabled` `KESTO_SECRET` no hace falta.

#### Scenario: Una clave maestra corta no arranca
- **GIVEN** un entorno con `KESTO_MASTER_KEY` de 12 caracteres
- **WHEN** se carga la configuración
- **THEN** SHALL fallar en alto
- **AND** el mensaje SHALL nombrar `KESTO_MASTER_KEY` y el mínimo de 32 caracteres
- **AND** el mensaje NO SHALL incluir el valor de la clave

#### Scenario: Una clave maestra vacía no arranca
- **GIVEN** un entorno con `KESTO_MASTER_KEY=` presente pero vacía
- **WHEN** se carga la configuración
- **THEN** SHALL fallar en alto
- **AND** el mensaje SHALL nombrar `KESTO_MASTER_KEY`

#### Scenario: En modo OIDC una clave de firma corta no arranca
- **GIVEN** un entorno con las tres variables `OIDC_*` y `KESTO_SECRET` de 12 caracteres
- **WHEN** se carga la configuración
- **THEN** SHALL fallar en alto
- **AND** el mensaje SHALL nombrar `KESTO_SECRET` y el mínimo de 32 caracteres

#### Scenario: Dos credenciales largas arrancan sin aviso
- **GIVEN** `KESTO_MASTER_KEY` y `KESTO_SECRET` de 64 caracteres cada una
- **WHEN** la configuración se carga
- **THEN** SHALL ser válida
- **AND** NO SHALL emitir ningún aviso sobre credenciales

#### Scenario: La ausencia no es debilidad
- **GIVEN** un entorno en modo `Disabled` con `KESTO_MASTER_KEY` de 64 caracteres y sin `KESTO_SECRET`
- **WHEN** la configuración se carga
- **THEN** SHALL ser válida
- **AND** NO SHALL fallar por `KESTO_SECRET`

### Requirement: Parámetros Argon2id fijos en código

Los parámetros de Argon2id SHALL ser **constantes en el código** y NO configurables por variable de entorno:

- `ARGON2ID_MEM_COST = 19456` KiB
- `ARGON2ID_TIME_COST = 2`
- `ARGON2ID_PARALLELISM = 1`
- `ARGON2ID_SALT_LEN = 16` bytes
- `ARGON2ID_OUTPUT_LEN = 32` bytes
- `ARGON2ID_VERSION = 0x13`
- algoritmo `Argon2id`

Existe porque el coste de la KDF es una decisión de seguridad, no de despliegue: un operador que pueda bajarlo convierte la resistencia a la fuerza bruta en una promesa que no se cumple. Quien necesite cambiar el coste cambia el código y el prefijo del sobre.

#### Scenario: Los parámetros son los declarados
- **GIVEN** una derivación Argon2id del módulo
- **WHEN** se inspeccionan los parámetros con los que se construye
- **THEN** SHALL ser m = 19456 KiB, t = 2, p = 1, salida 32 bytes, versión `0x13` y algoritmo `Argon2id`

### Requirement: Migración perezosa por escritura

Los secretos `v1:` existentes NO SHALL migrarse en bloque al arranque ni por un comando aparte. La migración SHALL ser **perezosa, por escritura**:

- `Clave::cifrar` SHALL escribir **siempre `v2:`**.
- Al actualizar un repositorio o un target, el valor `v1:` se lee (lectura dual), se descifra y se vuelve a cifrar, y el resultado es `v2:`.
- Un secreto `v1:` que nunca se actualiza sigue legible indefinidamente.

Existe porque un volcado masivo exigiría la clave vieja a mano, convertiría el arranque en una operación con ventana de fallo y no aporta nada: la lectura dual ya hace que los dos formatos convivan.

#### Scenario: Actualizar un secreto `v1:` lo re-cifra a `v2:`
- **GIVEN** una base con un repositorio cuyo `secret_access_key` está guardado como `v1:`
- **WHEN** se actualiza ese repositorio por la API
- **THEN** el `secret_access_key` en la base SHALL empezar por `v2:`
- **AND** SHALL tener cuatro partes
- **AND** SHALL descifrarse al valor original

### Requirement: Los listados no descifran los secretos

El listado de `repositories` y el de `backup_targets` SHALL contestar **sin descifrar** ningún sobre: los booleanos `has_secret_access_key`, `has_passphrase` y `has_db_password` SHALL calcularse **en SQL** sobre la columna almacenada (`COALESCE(columna, '') <> ''`), de modo que el coste del listado NO SHALL depender de la KDF.

Existe porque Argon2id cuesta ~19 MiB y decenas de milisegundos por derivación: un listado que descifrara cada fila antes de paginar haría O(filas totales) derivaciones por cada carga del panel, y el panel refresca ese endpoint con frecuencia. La paginación NO SHALL cambiar de forma: mismo `total` —número de filas totales— y mismo orden (`created_at, id`).

Quien necesite el secreto en claro —la comprobación de salud de los repositorios, el alta, la edición y el detalle— SHALL seguir leyendo la fila con el camino que descifra.

#### Scenario: Un sobre corrupto no tumba el listado
- **GIVEN** una fila de `repositories` o de `backup_targets` cuyo secreto almacenado no es un sobre válido
- **WHEN** se pide `GET /api/v1/repositories` o `GET /api/v1/targets`
- **THEN** la respuesta SHALL ser `200`
- **AND** el campo `has_*` correspondiente SHALL ser `true`, porque la columna guarda algo

#### Scenario: El booleano `has_*` significa «hay secreto guardado»
- **GIVEN** una fila con el secreto guardado, otra con `NULL` y otra con la cadena vacía
- **WHEN** se piden los listados
- **THEN** `has_*` SHALL ser `true` solo en la primera
