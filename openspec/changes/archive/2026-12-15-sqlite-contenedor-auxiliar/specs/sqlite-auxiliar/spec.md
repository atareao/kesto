# Delta — `sqlite` vía contenedor auxiliar efímero (issue #284)

Este delta cubre los módulos `src/docker/{mod,cliente}.rs`, `src/engine/extraccion.rs`,
`src/engine/restauracion.rs` y, solo si el diseño GREEN lo necesita,
`src/ipc/mensaje.rs`. MariaDB y PostgreSQL quedan **fuera**: siguen por `exec`
en el contenedor destino.

## Decisiones cerradas (usuario, 2026-12-15)

- `KESTO_SQLITE_IMAGE` se exige **solo al ejecutar** una operación `sqlite`
  (backup o restauración), nunca al arrancar el proceso. Ausente o vacía (tras
  recortar espacios) ⇒ error que nombra la variable. Su documentación en
  `docs/ENTORNO.md` se completa al cerrar la feature.
- El auxiliar lleva al crearlo la etiqueta de fuente de copia
  `ETIQUETA_DE_FUENTE_DE_COPIA=VALOR_DE_FUENTE_DE_COPIA`
  (`io.kesto.backup-source=true`): la frontera `exigir_fuente_de_copia` no se
  debilita ni se exime; Kesto lo crea y lo controla. Lleva además la etiqueta
  propia `kesto.auxiliar=sqlite`.
- Fichero `.db` por bytes y `.backup` a fichero temporal quedan prohibidos
  (§4 del SRS): el volcado viaja en streaming, sin temporales, igual que hoy.

## Contratos

### `src/docker/mod.rs` — tipos puros (sin `bollard` en la superficie)

```rust
pub const ETIQUETA_AUXILIAR: &str = "kesto.auxiliar";
pub const VALOR_AUXILIAR_SQLITE: &str = "sqlite";

/// Un montaje ya reducido a lo que el auxiliar necesita: el `Source` del
/// destino y su `Destination` dentro del contenedor destino.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MontajeAuxiliar {
    pub origen: String,   // MountPoint.Source del destino
    pub destino: String,  // MountPoint.Destination del destino
}

/// Configuración pura del contenedor auxiliar `sqlite`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigAuxiliarSqlite {
    pub imagen: String,
    pub nombre: String,
    pub montaje: MontajeAuxiliar,      // único montaje del auxiliar
    pub solo_lectura: bool,            // true backup / false restore
    pub sin_red: bool,                 // siempre true (red `none`)
    pub etiquetas: Vec<(String, String)>,
    pub cmd: Vec<String>,              // proceso principal persistente trivial
}

/// El montaje implicado: el de `destino` más largo que sea prefijo de
/// `db_path` con frontera de ruta (`db_path == destino` o
/// `db_path` empieza por `destino + "/"`). `None` si ninguno contiene
/// `db_path`. Sin fallback.
pub fn seleccionar_montaje_implicado<'a>(
    montajes: &'a [MontajeAuxiliar],
    db_path: &str,
) -> Option<&'a MontajeAuxiliar>;

/// Construye la configuración del auxiliar. Exige imagen no vacía:
/// `Err` nombra `KESTO_SQLITE_IMAGE` y nunca publica el valor.
pub fn construir_config_auxiliar_sqlite(
    nombre: &str,
    imagen: &str,
    montaje: MontajeAuxiliar,
    solo_lectura: bool,
) -> Result<ConfigAuxiliarSqlite, Error>;

/// Valida el valor de `KESTO_SQLITE_IMAGE` en tiempo de operación:
/// ausente, vacía o solo espacios ⇒ `Err` que nombra la variable;
/// en caso contrario devuelve el valor recortado.
pub fn imagen_sqlite_validada(valor: Option<&str>) -> Result<String, Error>;
```

Nuevos `docker::Error` (tipados, estilo existente; nombran
contenedor/campo, nunca secretos ni rutas ajenas más allá de lo necesario):

```rust
Error::ImagenSqliteNoConfigurada
    // "la variable de entorno KESTO_SQLITE_IMAGE no está configurada:
    //  sin ella no se puede crear el contenedor auxiliar sqlite"
Error::MontajeImplicadoNoEncontrado { contenedor, campo }
    // nombra contenedor y `db_path`; se devuelve antes de ejecutar nada
```

### `src/docker/cliente.rs` (bollard directo; `API_DEFAULT_VERSION` fijada)

```rust
Cliente::montajes_del_contenedor(&self, contenedor: &str)
    -> Result<Vec<MontajeAuxiliar>, Error>;          // inspect → MountPoint[]
Cliente::crear_contenedor_auxiliar(&self, config: &ConfigAuxiliarSqlite)
    -> Result<String, Error>;                        // create + start; devuelve nombre
Cliente::borrar_contenedor_auxiliar(&self, nombre: &str)
    -> Result<(), Error>;                            // remove forzado, mejor esfuerzo
```

- `crear_contenedor_auxiliar` traduce `ConfigAuxiliarSqlite` a
  `bollard::container::Config` + `HostConfig`: `image`, `cmd` persistente
  (`sleep`), `labels` (fuente de copia + `kesto.auxiliar=sqlite`), un único
  bind `origen:destino:ro|rw`, `network_mode = "none"`.
- El nombre del auxiliar es único por operación (nunca reutilizado entre
  operaciones concurrentes de repos distintos); el borrado es **garantizado**:
  un guard `Drop`-equivalente async borra también en error, antes de devolver
  el resultado. Un fallo al borrar no enmascara el error original: se registra
  y se conserva el desenlace de la operación.
- Reutiliza `ejecutar` / `ejecutar_con_entrada` (mismo drenaje en el mismo
  runtime, misma inactividad máxima `INACTIVIDAD_MAXIMA`). Como el auxiliar
  nace con la etiqueta de fuente de copia, `exigir_fuente_de_copia` pasa sin
  exención.

### `src/engine/extraccion.rs`

- `ruta()` no cambia de forma para `sqlite`: sigue componiendo
  `sqlite3 -readonly <db_path> .dump` con entorno vacío, guarda
  `sin_ser_bandera` sobre `db_path` y errores por campo (`container_name`,
  `db_path` ausente/en blanco). Lo que cambia es **dónde** se ejecuta.
- `Ruta::PorContenedor` conserva `db_path: Some(..)` como marcador `sqlite`.
  `volcar()`, al ver `db_path = Some`, sigue el camino auxiliar y **nunca**
  un `exec` en el destino:

  1. validar `KESTO_SQLITE_IMAGE` (error si ausente/vacía, antes de nada);
  2. `montajes_del_contenedor(destino)` → `seleccionar_montaje_implicado`;
     sin match ⇒ `MontajeImplicadoNoEncontrado` **antes** de crear ni ejecutar;
  3. crear auxiliar ro (imagen validada, único montaje, sin red, etiquetas);
  4. `readlink -f <db_path>` **dentro del auxiliar** y comparación exacta
     (`frontera::coincide_con_su_forma_canonica`); no coincide o no se puede
     comprobar ⇒ error sin volcar;
  5. `sqlite3 -readonly <db_path> .dump` por `ejecutar` (stdout → productor,
     streaming igual que hoy);
  6. borrar el auxiliar en éxito **y** en error.

  Un symlink por encima del montaje implicado es **fuera de la frontera**
  declarada por el operador: `readlink -f` dentro del auxiliar lo resuelve
  dentro del único montaje visible y la comparación exacta juzga el resultado.
- MariaDB/PostgreSQL: camino directo por `exec` en destino, sin cambios.

### `src/engine/restauracion.rs`

- `comando()` no cambia de forma para `sqlite`: retirada
  `rm -f <db_path> <db_path>-wal <db_path>-shm` y después
  `sqlite3 -safe <db_path>` (entorno vacío, `sin_ser_bandera`).
- `ejecutar_las_ordenes()` con `db_path = Some` sigue el camino auxiliar rw:

  1. validar `KESTO_SQLITE_IMAGE`;
  2. resolver el montaje implicado (sin match ⇒ error antes de borrar nada);
  3. crear auxiliar rw;
  4. `readlink -f <db_path>` dentro del auxiliar; si no es canónico ⇒ error
     **sin borrar nada**;
  5. `rm -f <db_path> <db_path>-wal <db_path>-shm` por `ejecutar`;
  6. `sqlite3 -safe <db_path>` por `ejecutar_con_entrada` (volcado por stdin);
  7. borrar el auxiliar en éxito y en error.

  `-safe` es obligatorio: el volcado es contenido no confiable.

### `src/ipc/mensaje.rs` (condicional)

La orquestación del auxiliar ha de vivir en el proceso con el socket del
daemon (`kesto-motor`). Si la API (vía `ipc_cliente`) ha de ejecutar el
camino auxiliar en producción, GREEN extiende el contrato IPC con lo mínimo
necesario (inspección de montajes / creación / borrado del auxiliar) manteniendo
la lista blanca cerrada de `SolicitudMotor` y el tope de cuerpo. Si GREEN
demuestra que la orquestación puede vivir entera en el motor sin tocar el
cable, no se toca. Esta decisión se registra en `docs/FEATURE-070` al cerrar.

### `Dockerfile` y `docs/ENTORNO.md` (cierre, no RED)

- Etapa 3 (runtime): añadir el paquete `sqlite3` junto a `postgresql-client`
  y `mariadb-client`.
- `docs/ENTORNO.md`: fila `KESTO_SQLITE_IMAGE` (no obligatoria al arranque;
  obligatoria solo para operar un target `sqlite`; ausente o vacía ⇒ error
  de operación que nombra la variable).

## Escenarios (Given / When / Then)

1. **Backup sin binarios en destino (WAL activo).**
   Given un contenedor destino **sin** `sqlite3` ni `readlink`, con el `.db`
   (modo WAL) bajo un montaje; When corre el backup; Then el volcado se
   produce vía `sqlite3 -readonly <db_path> .dump` **dentro del auxiliar ro**
   y el auxiliar se borra.
2. **Restauración sin binarios en destino.**
   Given un volcado y un destino sin `sqlite3`/`readlink`; When corre la
   restauración; Then dentro del auxiliar rw: `readlink -f`, retirada
   `rm -f db,-wal,-shm` y `sqlite3 -safe <db_path>` por stdin, y el auxiliar
   se borra.
3. **Montaje implicado = prefijo más largo con frontera.**
   Given montajes `/datos` y `/datos/sub` y `db_path=/datos/sub/base.db`;
   When se selecciona; Then el implicado es `/datos/sub`. Given
   `db_path=/datos2/base.db` y montaje `/datos`; Then **sin match** (no hay
   frontera `/`): error antes de ejecutar nada, sin fallback a `exec` en
   destino.
4. **Sin montaje que contenga `db_path`.**
   Given un destino sin montajes que contengan `db_path` (p. ej. todo en la
   capa escribible); When empieza la operación; Then error claro que nombra
   contenedor y `db_path`, sin crear el auxiliar ni ejecutar orden alguna.
5. **Imagen no configurada.**
   Given `KESTO_SQLITE_IMAGE` ausente o vacía; When corre una operación
   `sqlite`; Then error que nombra `KESTO_SQLITE_IMAGE` antes de inspeccionar
   ni crear nada. El arranque global **no** falla por ello.
6. **Configuración del auxiliar.**
   Given un montaje implicado; When se construye la configuración; Then
   imagen = la validada, **un solo** montaje (`origen → destino`), ro en
   backup y rw en restauración, sin red, etiquetas
   `io.kesto.backup-source=true` y `kesto.auxiliar=sqlite`, y `cmd`
   persistente trivial.
7. **Canonicidad dentro del auxiliar.**
   Given un `db_path` no canónico dentro del montaje (enlace o `..`); When
   corre backup; Then error sin volcar. When corre restauración; Then error
   **sin borrar nada**.
8. **Limpieza garantizada.**
   Given una operación que falla a mitad (p. ej. `readlink` con código
   distinto de cero dentro del auxiliar); When termina; Then el auxiliar está
   borrado y el error original se conserva.
