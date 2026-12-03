# restauracion Specification (delta)

## MODIFIED Requirements

### Requirement: La restauración ignora los metacomandos del volcado

El contenido del volcado SHALL tratarse como **no confiable**. Para un target `postgresql`, el motor SHALL **trocear** el volcado en secciones por los metacomandos `\connect <base>` de **primer nivel**, y SHALL entregar cada sección al `stdin` de su propia orden `psql -d <base>`. En cada sección SHALL **descartarse toda línea de metacomando de primer nivel**, conservando únicamente el terminador `\.` de los bloques `COPY`. Una línea de metacomando de primer nivel es la que, **fuera de un literal, de un comentario o de un bloque `COPY`**, tiene una barra invertida como **primer byte no blanco**: el cliente acepta el metacomando precedido de **cualquier** blanco de su juego —`[ \t\n\r\f\v]`, esto es espacio, tabulador, salto de línea, retorno de carro, avance de página y tabulador vertical—, así que NO SHALL reconocerse solo por la columna cero **ni** con un juego de blancos más estrecho: `\f\!`, `\v\!` y `\r\!` ejecutan en el cliente (verificado). A cada sección SHALL anteponerse `\restrict <nonce>`, con un `nonce` aleatorio por restauración.

El troceado SHALL reconocer el estado léxico del volcado —comilla simple (`''`), comilla doble (`""`), dólar (`$tag$`), comentario de línea (`--`), comentario de bloque (`/* */`) y bloque `COPY`— de modo que un `\connect` o un metacomando **dentro de un literal, de un cuerpo de función o de los datos de un `COPY`** NO SHALL confundirse con una frontera ni descartarse. En un literal precedido del prefijo `E` (`E'…'`) SHALL reconocerse la **barra invertida como escape** —`\'` NO SHALL cerrar el literal—, porque el cliente lo lee así y un troceador que cerrara ahí vería una **frontera falsa** y desviaría el resto de la sección a otra base.

La frontera `\connect` SHALL reconocerse como la reconoce el cliente: su **alias `\c`** SHALL aceptarse, y la palabra SHALL terminar ahí —`\connectx`, `\cd`, `\conninfo` o `\copy` NO SHALL ser fronteras—. Un `\connect` **sin nombre** reconecta a la **misma** base (verificado), así que NO SHALL abrir una sección nueva. Dentro de un nombre entrecomillado, `""` SHALL leerse como una comilla escapada (`\connect "a""b"` nombra la base `a"b`), y la etiqueta de un dólar SHALL admitir el juego **no ASCII** del cliente (`dolq_start = [A-Za-z\200-\377_]`), de modo que un `$café$…$café$` no deje pasar el `\connect` que llevara dentro.

El bloque `COPY … FROM stdin` SHALL reconocerse **como lo reconoce `psql`**, no por la subcadena `FROM stdin`: el motor SHALL registrar la **letra inicial de los primeros identificadores de primer nivel** de la sentencia —con el tope de ocho del cliente, y **sin** registrar los de dentro de paréntesis— y SHALL entrar en modo `COPY` cuando la sentencia **termine** en un `;` a profundidad de paréntesis cero. Así, `COPY nope TO STDOUT; -- FROM stdin` y `COPY (SELECT 1 FROM stdin_x) TO STDOUT;` NO SHALL abrir un bloque `COPY`, y una cabecera partida en dos líneas (`COPY t (a)` + `FROM stdin;`) SHALL abrirlo.

El nombre de base que sale de un `\connect` SHALL entregarse como **valor** de la opción `-d`, nunca como un argumento suelto: un nombre que empiece por `-` NO SHALL interpretarse como una opción de `psql` (verificado: `psql -d -c …` busca una base llamada `-c`, y `-d --help` una llamada `--help`). Y un nombre con forma de **cadena de conexión** —con un `=` o con el esquema `postgres://` o `postgresql://`, que es lo que hace que libpq lea el valor como *conninfo* y de ahí saque `host`, `port`, `user`…— SHALL **rechazarse**: la restauración SHALL fallar sin ejecutar esa sección ni las siguientes, y el motivo NO SHALL publicar el valor. La comprobación del esquema SHALL ser **sin distinguir mayúsculas** —libpq reconoce el prefijo literal y es sensible a mayúsculas, así que el motor SHALL ser un **superconjunto** de lo que libpq expande y SHALL rechazar también `POSTGRES://…`, que libpq trataría como nombre plano—: rechazar de más es **fail-closed** y deliberado. La base de la **primera** sección —`db_name` o `postgres`— NO SHALL validarse: la elige el operador en la configuración del target, no viene del volcado.

El volcado NO SHALL materializarse: las secciones SHALL entregarse al `stdin` de cada `psql` conforme se leen. La restauración SHALL darse por buena solo si **todas** las secciones acaban con **código de salida cero**, y **cualquier error de SQL dentro de una sección SHALL hacer fallar la restauración entera**: `psql` sin `ON_ERROR_STOP` sale con `0` ante un error de SQL.

El motor SHALL retener en memoria, sin materializar el volcado ni escribir ficheros temporales, un tramo de la **primera** sección acotado por un tope de **1 MiB** y SHALL decidir con él si esa sección es la de globals de un volcado global. El tramo SHALL cortarse **entre líneas**, así que su tamaño SHALL quedar acotado al tope más la línea en curso —una línea mayor que el tope entra entera— y NO SHALL prometer un tamaño exacto de 1 MiB. La primera sección SHALL ejecutarse con `-v ON_ERROR_STOP=1` **salvo** que el tramo retenido contenga una frontera `\connect` de primer nivel: entonces es la sección de globals y SHALL ejecutarse **sin** `ON_ERROR_STOP`. Si el tramo retenido alcanza el tope sin frontera, o el volcado termina antes, la sección SHALL tratarse como sección de base y SHALL ejecutarse con `-v ON_ERROR_STOP=1`. Las secciones que abre un `\connect` SHALL ejecutarse siempre con `-v ON_ERROR_STOP=1`. La retención SHALL limitarse a la ventana de decisión: el tramo se entrega al `stdin` de `psql` en orden y sin duplicar ni perder bytes, y la memoria SHALL quedar acotada al tope más la línea en curso y el búfer del puente.

El porqué de la excepción: la sección de globals **no tolera** `ON_ERROR_STOP` al restaurar como `postgres`, ni con destino limpio. Verificado a mano contra `postgres:16-alpine`: un volcado global sin `--clean` falla en `CREATE ROLE postgres` («already exists») y con `--clean --if-exists` falla en `DROP ROLE IF EXISTS postgres` («current user cannot be dropped»); el e2e de restauración global lo reproduce. La distinción SHALL salir de la **estructura** del volcado —un `pg_dumpall` emite un `\connect` de primer nivel al terminar globals; un `pg_dump` de una sola base no emite ninguno—, no de la posición de la sección ni de la cabecera que escribe el productor: la posición no distingue globals de la única sección de un dump de una sola base, y la cabecera es un comentario que un volcado editado o de otra versión invalida sin que nada lo delate. Superar el tope es fail-closed: la sección se trata como de base y la restauración falla en voz alta, nunca se da por buena.

El porqué: `pg_dumpall` separa las bases con `\connect`, y el único modo de `psql` que rechaza metacomandos —`\restrict`— **bloquea `\connect`**: anteponerlo a un volcado global desvía los datos a la base equivocada. Trocear por base permite ignorar los metacomandos de cada sección sin perder el `\connect`. Ignorarlos es la guarda principal —sin metacomandos que entregar, no hay nada que ejecutar—; `\restrict` es la segunda capa, y el `\unrestrict` que un volcado hostil pudiera traer cae con los demás metacomandos, así que no puede deshacerla. Queda fuera, y se documenta en la frontera de confianza, `COPY … FROM PROGRAM`: es SQL, no un metacomando, y solo lo admite un superusuario. El `ON_ERROR_STOP` es la garantía de que un error de SQL no pase inadvertido: sin él, `psql` sale con `0` ante un error de SQL (verificado) y una sección cuyas sentencias fallaron se daría por buena, dejando la restauración a medias sin que el código de salida lo delate.

#### Scenario: Un `\connect` a primer nivel abre una sección por base

- **GIVEN** un volcado de PostgreSQL con dos bases separadas por un `\connect`
- **WHEN** se restaura
- **THEN** SHALL ejecutarse una orden `psql -d <base>` por cada base
- **AND** cada base SHALL recibir el contenido de su sección

#### Scenario: El nombre de base del `\connect` no se convierte en una opción

- **AND** NO SHALL entregarse al `psql`

#### Scenario: Una sección que falla falla la restauración entera

- **GIVEN** un volcado de dos secciones donde la orden de la segunda sale con un código distinto de cero
- **WHEN** se restaura
- **THEN** la restauración SHALL acabar en `failed` con el motivo del contenedor
- **AND** NO SHALL darse por buena aunque la primera sección haya acabado bien

#### Scenario: Un error de SQL dentro de una sección hace fallar la restauración

- **GIVEN** un volcado de PostgreSQL con un error de SQL dentro de una sección de base (p. ej. `COPY` con datos inválidos, o `INSERT` a tabla inexistente)
- **WHEN** se restaura con `-v ON_ERROR_STOP=1`
- **THEN** `psql` SHALL salir con código de salida ≠ 0
- **AND** la restauración SHALL acabar en `failed` con el motivo del contenedor
- **AND** NO SHALL darse por buena aunque el resto de las secciones no se hubieran ejecutado

#### Scenario: Un volcado limpio sobre destino limpio restaura con ON_ERROR_STOP

- **GIVEN** un volcado de PostgreSQL sin errores de SQL y un destino limpio
- **WHEN** se restaura con `-v ON_ERROR_STOP=1`
- **THEN** todas las secciones SHALL acabar con código de salida cero
- **AND** la restauración SHALL acabar en `success`

#### Scenario: La sección de globals de un volcado global se ejecuta sin ON_ERROR_STOP

- **GIVEN** un volcado global de PostgreSQL (`pg_dumpall`) cuya primera sección contiene `CREATE ROLE`/`CREATE DATABASE` y termina en una frontera `\connect` de primer nivel dentro del tramo retenido
- **WHEN** se restaura sobre un destino limpio como `postgres`
- **THEN** la sección de globals SHALL ejecutarse **sin** `-v ON_ERROR_STOP=1`
- **AND** los `CREATE ROLE`/`CREATE DATABASE` que choquen con el destino (p. ej. `postgres`) NO SHALL hacer fallar la restauración
- **AND** las secciones de base que siguen SHALL ejecutarse con `-v ON_ERROR_STOP=1`

#### Scenario: El volcado de una sola base se ejecuta con ON_ERROR_STOP

- **GIVEN** un volcado de PostgreSQL de una sola base (`pg_dump` de una base, sin ningún `\connect`) que termina antes del tope de 1 MiB
- **WHEN** se restaura
- **THEN** su única sección SHALL ejecutarse con `-v ON_ERROR_STOP=1`
- **AND** un error de SQL dentro de ella SHALL hacer fallar la restauración entera, en vez de darse por buena con `psql` saliendo con `0`

#### Scenario: Las secciones que abre un `\connect` se ejecutan con ON_ERROR_STOP

- **GIVEN** un volcado con una primera sección seguida de dos bases separadas por sendos `\connect` de primer nivel
- **WHEN** se restaura
- **THEN** las secciones de base que abre cada `\connect` SHALL ejecutarse con `-v ON_ERROR_STOP=1`
- **AND** un error de SQL en cualquiera de ellas SHALL hacer fallar la restauración entera

#### Scenario: Una primera sección mayor que el tope falla en voz alta

- **GIVEN** un volcado cuya primera sección supera 1 MiB sin contener una frontera `\connect` de primer nivel
- **WHEN** se restaura
- **THEN** la sección SHALL tratarse como sección de base y SHALL ejecutarse con `-v ON_ERROR_STOP=1`
- **AND** si sus sentencias chocan con el destino, la restauración SHALL acabar en `failed`, nunca en `success`

#### Scenario: La memoria no crece con el tamaño del volcado

- **GIVEN** un volcado de PostgreSQL mucho mayor que el búfer del puente
- **WHEN** la restauración está en curso
- **THEN** los bytes retenidos NO SHALL crecer con el tamaño total del volcado

#### Scenario: Un metacomando precedido de avance de página, tabulador vertical o retorno se descarta

- **GIVEN** un volcado con un `\!` de primer nivel precedido de `\f`, `\v` o `\r`
- **WHEN** se restaura
- **THEN** el metacomando SHALL descartarse
- **AND** el resto de la sección SHALL entregarse intacto

#### Scenario: El nombre de base del `\connect` no se convierte en una cadena de conexión

- **GIVEN** un volcado cuyo `\connect` nombra una base con forma de cadena de conexión
- **WHEN** la restauración reparte las secciones
- **THEN** SHALL fallar sin ejecutar esa sección ni las siguientes
- **AND** la comprobación NO SHALL distinguir mayúsculas: `POSTGRES://…` SHALL rechazarse igual, aunque libpq lo trataría como un nombre plano (superconjunto deliberado, *fail-closed*)

#### Scenario: Un `\connect` dentro de un literal no es una frontera

- **GIVEN** un volcado con un cuerpo de función que contiene una línea `\connect <base>` dentro de un dólar o de una comilla
- **WHEN** se restaura
- **THEN** ese `\connect` NO SHALL tratarse como frontera
- **AND** el cuerpo de la función SHALL restaurarse íntegro

#### Scenario: Un `\connect` tras una comilla escapada no es una frontera

- **GIVEN** un volcado con un literal `E'…\'…'` que contiene, en una línea, un `\connect <otra>`
- **WHEN** se restaura
- **THEN** ese `\connect` NO SHALL tratarse como frontera
- **AND** la sección SHALL seguir entregándose a la base en curso

#### Scenario: Los metacomandos del volcado no se ejecutan

- **GIVEN** un volcado que contiene una línea `\!` de primer nivel con una orden de shell
- **WHEN** se restaura
- **THEN** la orden de shell NO SHALL ejecutarse
- **AND** la restauración SHALL completar el resto del volcado

#### Scenario: Un metacomando precedido de espacios se descarta igual

- **GIVEN** un volcado con un `\!` de primer nivel precedido de espacios o de un tabulador
- **WHEN** se restaura
- **THEN** ese metacomando SHALL descartarse como cualquier otro
- **AND** NO SHALL entregarse al `psql`

#### Scenario: Los datos de un `COPY` no se descartan

- **GIVEN** un volcado con un bloque `COPY` cuyos datos incluyen una línea que parece un metacomando
- **WHEN** se restaura
- **THEN** esos datos SHALL restaurarse íntegros
- **AND** NO SHALL descartarse ninguna línea del bloque

#### Scenario: El `\unrestrict` del volcado no deshace la guarda

- **GIVEN** un volcado que trae un `\unrestrict <clave>` de primer nivel
- **WHEN** se restaura
- **THEN** ese `\unrestrict` SHALL descartarse como cualquier otro metacomando
- **AND** NO SHALL entregarse al `psql`

#### Scenario: Un `FROM stdin` que no abre un `COPY` no se confunde con uno que sí

- **GIVEN** un volcado con `COPY nope TO STDOUT; -- FROM stdin` y con `COPY (SELECT 1 FROM stdin_x) TO STDOUT;`
- **WHEN** se restaura
- **THEN** NO SHALL entrar en modo `COPY`
- **AND** un `\connect` posterior SHALL seguir tratándose como frontera

#### Scenario: Un `\connect` sin nombre no abre una sección

- **GIVEN** un volcado con un `\connect` sin nombre de base
- **WHEN** se restaura
- **THEN** NO SHALL abrirse una sección nueva
- **AND** la base en curso NO SHALL cambiar

#### Scenario: El alias `\c` abre una sección como `\connect`

- **GIVEN** un volcado con un `\c <base>` de primer nivel
- **WHEN** se restaura
- **THEN** SHALL tratarse como una frontera, igual que `\connect <base>`
- **AND** `\cd` y `\conninfo` NO SHALL tratarse como fronteras

#### Scenario: Un `psql` que no honra `\restrict` falla la restauración

- **GIVEN** un contenedor `postgresql` cuyo `psql` es anterior al mínimo de su rama (por ejemplo, 17.5)
- **WHEN** se restaura un volcado
- **THEN** la restauración SHALL acabar en `failed`
- **AND** el motivo SHALL nombrar el contenedor, la versión leída y el mínimo (17.6, o el de su rama)
- **AND** NO SHALL restaurarse ninguna sección del volcado

