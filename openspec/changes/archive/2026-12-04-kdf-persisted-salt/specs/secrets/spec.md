## MODIFIED Requirements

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

## ADDED Requirements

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