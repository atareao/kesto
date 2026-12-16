//! La extracción: por dónde sale la copia y quién la conduce hasta el repositorio.
//!
//! Este módulo responde a dos preguntas y hace una cosa más. La primera pregunta es **por
//! dónde sale la copia** —[`ruta`]—: de un proceso dentro del contenedor de la base, con el
//! comando que le corresponde a su tipo y el alcance que le da `db_name`, o de un directorio
//! del sistema de ficheros, que **no** pasa por Docker. La segunda es **quién conduce ese
//! proceso** —[`volcar`]—: recibe una orden y el productor del puente, y devuelve un
//! [`Resultado`] con el código de salida, los bytes leídos y el motivo que el contenedor
//! escribió por su canal de error. Y lo tercero, que es lo que menos se ve y más importa, es
//! **componer la condición de éxito**, que no se hereda de nadie.
//!
//! # La condición de éxito se compone aquí, en una línea
//!
//! Está medido en `src/rustic`: el archivado de la biblioteca **silencia** el error del
//! lector, sigue y devuelve `Ok` guardando la instantánea **sin el volcado dentro** —y en el
//! peor caso sin una sola línea de aviso—. De un `Ok` del archivado, por tanto, no se deduce
//! que la copia contenga el volcado, y quien mire ese `Ok` aguas abajo dará por buena una
//! copia que existe, ocupa sitio y no se puede restaurar.
//!
//! La forma de componerlo es la que gobierna [`volcar`]: **el productor solo declara el final
//! si el volcado salió bien**. Si el código de salida del `exec` no es `0`, el productor se
//! suelta **sin** llamar a [`terminar`](crate::rustic::ProductorDelVolcado::terminar), y el
//! puente —que falla cerrado— lee ese cierre como un volcado **truncado**. Con eso,
//! [`EntregaDelVolcado::completa`](crate::rustic::EntregaDelVolcado::completa) pasa a ser la
//! **única** señal que el motor necesita: significa «el volcado se entregó entero **y** el
//! proceso terminó bien», las dos cosas a la vez. El código de salida sigue viajando en el
//! [`Resultado`], pero para contarlo y para el motivo —no para decidir—: quien decide es la
//! señal.
//!
//! # El plazo es de inactividad, y hay uno solo para las dos esperas
//!
//! El `timeout` del cliente de la API de Docker **no acota el drenaje** —se resuelve cuando
//! llegan las cabeceras, y el cuerpo lo drena después el bucle del transporte—, así que lo
//! único que acota el trabajo es el silencio del proceso. Ese silencio se mira desde dos
//! sitios: el `stream` del `exec` y el canal del puente. Por eso hay **una** constante para
//! los dos —[`INACTIVIDAD_MAXIMA`]— y no dos: es la misma pregunta, y dos números distintos
//! para la misma pregunta serían dos verdades, con el menor de los dos mandando sin decirlo.
//!
//! # La credencial, en el entorno y fuera del motivo
//!
//! La contraseña de la base viaja en el **entorno** del `exec` —`MYSQL_PWD` para MariaDB y
//! `PGPASSWORD` para PostgreSQL— y **nunca** en su línea de comandos: en un contenedor, el
//! listado de procesos es público, y el `-p<contraseña>` del §4.A dejaba la credencial a la
//! vista donde más gente la mira. Cierra el cabo suelto 4 del SRS.
//!
//! De ahí salen dos consecuencias que este módulo asume. Una: el motivo que se guarda en
//! `job_executions` —que el panel muestra— tiene que salir **sin la credencial**, aunque el
//! contenedor la repita al fallar. Y dos: el valor del entorno no puede acabar en un
//! registro. Lo segundo **no se arregla aquí**: está medido que la biblioteca del motor
//! registra a `DEBUG` el cuerpo serializado de la petición, con el `env` dentro, así que se
//! corta por **filtro** de registro —y de eso se encarga el **arranque declarado**:
//! [`crate::DIRECTIVA_DEL_MOTOR`] lo añade el proceso detrás de lo que pida quien lo lance,
//! de modo que no depende de la receta con la que se arranque—. Ver el `# Seguridad` de
//! [`Orden`] y el de [`Cliente::ejecutar`].

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::db::entities::{Target, TipoDeTarget};
use crate::docker::{Canal, Cliente, Orden, Trozo};
use crate::engine::frontera::{self, FronteraError};
use crate::rustic::ProductorDelVolcado;
use crate::secret::{REDACTED, SecretString};

/// Capacidad del canal del puente, en **trozos**.
///
/// La unidad no es el byte: el canal retiene hasta esta cantidad de mensajes, y un trozo del
/// `exec` mide como mucho 8 KiB —medido: es el `output_capacity` por defecto de la
/// biblioteca, `bollard-0.18.1/src/exec.rs:222`—, así que la memoria retenida por una copia
/// en vuelo es de **1 MiB** (`128 × 8 KiB`). Es un tope que no da risa y que no estorba:
/// despreciable frente al cifrado en reposo y a la red, y suficiente para que el drenaje del
/// `exec` no se pare a esperar mientras el archivado comprime y deduplica el trozo anterior.
///
/// Más grande no compra nada —el consumidor no necesita más colchón— y más pequeño convierte
/// cada compresión de un trozo de 8 KiB en una parada del proceso del contenedor.
///
/// Es `pub` —y no `pub(crate)`, que es lo que pide el mínimo— por la regla de la casa: lo que
/// no es alcanzable desde la superficie pública del crate se considera código muerto, y quien
/// consume esta constante es la orquestación del motor, que llega **después** de esta mitad.
/// Un `pub(crate)` sin usuario hoy dispararía `dead_code` en la compilación del binario, y
/// declararla `pub` es la forma honesta de decir que forma parte del contrato.
pub const CAPACIDAD_DEL_CANAL: usize = 128;

/// Plazo máximo **sin recibir un solo byte**, para las dos esperas del volcado.
///
/// Es una constante y no dos porque son la misma pregunta —cuánto puede callarse el volcado—
/// vista desde dos sitios: el `stream` del `exec`, cuya inactividad acota el transporte, y el
/// canal del puente, cuya inactividad acota el lector. Dos números distintos para la misma
/// pregunta serían dos verdades, y el menor de los dos sería el que manda sin que nada lo
/// dijera.
///
/// El valor: cinco minutos. Un `mariadb-dump` de verdad tarda horas y **no** puede fallar por
/// tardar —lo que se acota es el silencio, no la duración—, pero tampoco puede estar minutos
/// sin escribir nada: un volcado que avanza escribe de forma continua, y el hueco más largo
/// que se le conoce es el de arranque —abrir la conexión y empezar a recorrer la primera
/// tabla—, que no llega a minutos. Un silencio de cinco minutos no es un volcado lento: es un
/// proceso colgado, y a partir de ahí cada minuto de espera es un minuto con el worker
/// secuencial del repositorio ocupado y todo el trabajo de ese repositorio haciendo cola
/// detrás.
///
/// Es `pub` por la misma razón que [`CAPACIDAD_DEL_CANAL`]: quien la pasa al transporte y al
/// puente es la orquestación del motor, que todavía no está.
pub const INACTIVIDAD_MAXIMA: Duration = Duration::from_secs(300);

/// Longitud máxima del motivo del contenedor, en **caracteres**.
///
/// El motivo es el `stderr` del proceso, y `job_executions.error_message` lo guarda y el
/// panel lo muestra: mil caracteres son más de lo que cabe en una fila de un panel y de sobra
/// para lo que un cliente de volcado dice al fallar —el error, la base y el usuario están en
/// las primeras líneas—, así que lo que venga después es texto que nadie va a leer.
const LIMITE_DEL_MOTIVO: usize = 1024;

/// Bytes que puede ocupar un carácter UTF-8: el margen del tope de acumulación.
///
/// Está aquí y no dentro de la cuenta del tope porque es lo que explica el margen: lo que se
/// acumula son **bytes** y el recorte se hace **por carácter**, así que el tope tiene que
/// dejar sitio a los peores caracteres que existen.
const BYTES_POR_CARACTER: usize = 4;

/// Tope de bytes que se acumulan del canal de error del proceso.
///
/// El `stderr` es el motivo, y el motivo se recorta a [`LIMITE_DEL_MOTIVO`] caracteres: lo que
/// hace falta retener es, como mucho, lo que el recorte va a conservar —mil caracteres, que
/// en el peor caso son `LIMITE_DEL_MOTIVO × BYTES_POR_CARACTER` bytes— más un margen de un
/// carácter, que es lo que cubre el caso en que el tope caiga **en mitad** de un carácter de
/// cuatro bytes. Lo que se tira al llegar aquí es lo que no cabría en el motivo: no se pierde
/// ni un carácter que el recorte hubiera conservado, y a cambio un contenedor que escriba sin
/// parar por su canal de error no infla un vector en el proceso del motor sin tope —el resto
/// del diseño ya está acotado: el canal son [`CAPACIDAD_DEL_CANAL`] trozos de 8 KiB—.
///
/// Que el tope pueda partir un carácter multibyte **no importa**: lo que se acumula son bytes
/// y el recorte por carácter va después, y el margen garantiza que el corte caiga más allá de
/// los mil caracteres que se conservan. Decisión escrita aquí para que nadie «arregle» el
/// tope recortando por dentro.
const TOPE_DEL_CRUDO: usize = LIMITE_DEL_MOTIVO * BYTES_POR_CARACTER + BYTES_POR_CARACTER;

/// Contrato del *manifest de cambios* de una fuente.
///
/// El manifest es un hash SHA-256 estable de la estructura y de los datos de la base: dos
/// lecturas del mismo contenido, aunque estén en instantes distintos, tienen que dar el mismo
/// valor. El motor lo usa para decidir si un volcado nuevo cambió de verdad y puede archivarse
/// sin volver a subir bytes. Un fallo al calcularlo **no es un error de la copia**: el trait
/// devuelve `None` y el archivado degrada a una subida completa.
pub trait ChangeDetector {
    /// Devuelve el manifest, o `None` si no se ha podido calcular.
    fn change_manifest(&self) -> Option<String>;
}

/// La salida de un comando de detección, acumulada **en memoria**.
///
/// No hay ficheros temporales: el esquema y cada checksum viajan en `stdout` y se hashesan
/// directamente. `exito` distingue «el comando no se pudo arrancar» de «arrancó y falló», que son
/// dos motivos distintos en el informe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SalidaDeDeteccion {
    /// Si el proceso terminó con código cero.
    pub exito: bool,
    /// Lo que escribió en `stdout`.
    pub stdout: Vec<u8>,
    /// Lo que escribió en `stderr`, recortado por quien ejecuta.
    pub stderr: Vec<u8>,
}

/// Un fallo al calcular el manifest.
///
/// Los motivos no incluyen la URL de conexión: las credenciales de PostgreSQL viajan en el
/// entorno del proceso y un `stderr` que las repite no puede acabar en un registro.
#[derive(Debug, Error)]
pub enum ErrorDeDeteccion {
    /// El comando no se pudo arrancar.
    #[error("no se ha podido ejecutar `{programa}`: {motivo}")]
    Ejecucion {
        /// El binario que se intentó arrancar.
        programa: String,
        /// El motivo dado por el sistema.
        motivo: String,
    },
    /// El comando arrancó pero terminó con error.
    #[error("`{programa}` terminó con error: {motivo}")]
    Fallo {
        /// El binario que falló.
        programa: String,
        /// El motivo leído de `stderr`.
        motivo: String,
    },
    /// La lista de tablas devuelta por PostgreSQL no se puede usar.
    #[error("la lista de tablas no es válida en la línea `{linea}`")]
    Tablas {
        /// La línea que no se ha podido interpretar.
        linea: String,
    },
}

/// La consulta que lista las tablas de usuario, en un orden estable.
const CONSULTA_DE_TABLAS: &str = "SELECT table_schema || '|' || table_name \
     FROM information_schema.tables \
     WHERE table_schema NOT IN ('pg_catalog', 'information_schema') \
     ORDER BY 1;";

/// Plazo de un comando del detector.
///
/// El worker de un repositorio es secuencial: un `pg_dump` colgado sin plazo se lo llevaría por
/// delante y dejaría toda la cola de ese repositorio esperando. El detector no es el volcado —no
/// puede tardar horas—, así que aquí sí se corta.
const PLAZO_DE_DETECCION: Duration = Duration::from_secs(30);

/// Tope de `stdout` acumulado por comando, en bytes.
///
/// Un esquema enorme no tiene por qué inflar la memoria del motor sin límite. Si se alcanza el
/// tope, el manifest se calcula sobre un prefijo recortado y estable, no sobre un volcado
/// distinto en cada ejecución.
const TOPE_DE_SALIDA_DE_DETECCION: usize = 8 * 1024 * 1024;

/// Lee un flujo hasta agotarlo, guardando como mucho `tope` bytes.
///
/// Seguir leyendo después del tope es lo que evita que el productor se quede bloqueado en un
/// pipe lleno: se descarta el exceso, pero el flujo se drena hasta el final.
fn leer_con_tope<R: Read>(mut lector: R, tope: usize) -> std::io::Result<Vec<u8>> {
    let mut acumulado = Vec::new();
    let mut trozo = [0_u8; 8192];
    loop {
        let leidos = lector.read(&mut trozo)?;
        if leidos == 0 {
            return Ok(acumulado);
        }
        if acumulado.len() < tope {
            let cabe = (tope - acumulado.len()).min(leidos);
            acumulado.extend_from_slice(&trozo[..cabe]);
        }
    }
}

/// Ejecuta un comando de detección con salida acotada y plazo.
///
/// Los dos flujos se leen en hilos distintos porque un `stderr` lleno bloquearía al proceso
/// mientras el motor espera el `stdout`, y `Command::output()` no pone ni plazo ni tope.
/// Al vencer el plazo se mata al hijo: degrade a «sin manifest», nunca a un worker colgado.
fn ejecutar_en_el_sistema(
    programa: &str,
    argumentos: &[String],
    entorno: &[(String, String)],
) -> std::io::Result<SalidaDeDeteccion> {
    use std::process::Command;

    let mut orden = Command::new(programa);
    orden.args(argumentos);
    for (clave, valor) in entorno {
        orden.env(clave, valor);
    }
    let mut hijo = orden
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let salida_stdout = hijo
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("el hijo no tiene stdout"))?;
    let salida_stderr = hijo
        .stderr
        .take()
        .ok_or_else(|| std::io::Error::other("el hijo no tiene stderr"))?;
    let (emisor, receptor) = mpsc::channel();
    for (es_stdout, flujo, tope) in [
        (
            true,
            Box::new(salida_stdout) as Box<dyn Read + Send>,
            TOPE_DE_SALIDA_DE_DETECCION,
        ),
        (
            false,
            Box::new(salida_stderr) as Box<dyn Read + Send>,
            TOPE_DEL_CRUDO,
        ),
    ] {
        let emisor = emisor.clone();
        std::thread::spawn(move || {
            // La procedencia viaja **con** el bytes: los dos hilos acaban cuando acaban, y
            // suponer que `stdout` llega primero tiene dado lugar a calcular un manifest a
            // partir de los avisos de `psql`.
            let _ = emisor.send((es_stdout, leer_con_tope(flujo, tope)));
        });
    }
    drop(emisor);

    let limite = Instant::now() + PLAZO_DE_DETECCION;
    let mut stdout = None;
    let mut stderr = None;
    let mut recibidos = 0;
    while recibidos < 2 {
        let restante = limite.saturating_duration_since(Instant::now());
        if restante.is_zero() {
            let _ = hijo.kill();
            let _ = hijo.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("`{programa}` no contestó en {PLAZO_DE_DETECCION:?}"),
            ));
        }
        match receptor.recv_timeout(restante) {
            Ok((es_stdout, salida)) => {
                let salida = salida?;
                if es_stdout {
                    stdout = Some(salida);
                } else {
                    stderr = Some(salida);
                }
                recibidos += 1;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("`{programa}` no contestó en {PLAZO_DE_DETECCION:?}"),
                ));
            }
        }
    }

    let estado = hijo.wait()?;
    Ok(SalidaDeDeteccion {
        exito: estado.success(),
        stdout: stdout.unwrap_or_default(),
        stderr: stderr.unwrap_or_default(),
    })
}

/// Comprueba una respuesta y la devuelve, o convierte su fallo en un error de detección.
///
/// El `stderr` se pasa por la misma red de secretos que el motor: el cliente puede repetir en él
/// la contraseña que recibió por el entorno, y ese texto acaba en el `warn` de degradación.
fn respuesta(
    programa: &str,
    resultado: std::io::Result<SalidaDeDeteccion>,
    entorno: &[(String, String)],
) -> Result<SalidaDeDeteccion, ErrorDeDeteccion> {
    let salida = resultado.map_err(|error| ErrorDeDeteccion::Ejecucion {
        programa: programa.to_owned(),
        motivo: error.to_string(),
    })?;
    if !salida.exito {
        let motivo = quitar_los_valores_del_entorno(
            String::from_utf8_lossy(&salida.stderr).trim(),
            entorno
                .iter()
                .map(|(clave, valor)| (clave.as_str(), valor.as_str())),
        );
        return Err(ErrorDeDeteccion::Fallo {
            programa: programa.to_owned(),
            motivo,
        });
    }
    Ok(salida)
}

/// La consulta que checksuma los datos de una tabla.
///
/// La fila se convierte a texto y se ordena por ese mismo texto antes de agregarla: así el
/// checksum no depende del orden físico en que PostgreSQL devuelva las filas. Los identificadores
/// se entrecomillan y se duplican las comillas que traigan, para que un nombre de tabla no pueda
/// convertirse en SQL.
fn consulta_de_checksum(esquema: &str, tabla: &str) -> String {
    format!(
        "SELECT md5(coalesce(string_agg(fila::text, E'\\n' ORDER BY fila::text), '')) \
         FROM \"{}\".\"{}\" AS fila;",
        esquema.replace('"', "\"\""),
        tabla.replace('"', "\"\"")
    )
}

/// El digest con el que arrancan los dos manifiestos.
///
/// Los dominios van separados por `\0` y en el mismo orden en PostgreSQL y en MySQL: cambiar
/// aquí la cadena cambiaría el manifest de todas las copias ya etiquetadas.
fn hasher_del_manifiesto(esquema: &[u8]) -> Sha256 {
    let mut hasher = Sha256::new();
    hasher.update(b"esquema\0");
    hasher.update(esquema);
    hasher.update(b"\0datos\0");
    hasher
}

/// El manifest hexadecimal de un digest ya plegado.
fn manifiesto_en_hex(hasher: Sha256) -> String {
    format!("{hash:x}", hash = hasher.finalize())
}

/// El `Option<String>` del contrato: un fallo avisa y degrada a subida completa.
///
/// Los dos detectores comparten el mismo mensaje; el `error` conserva el motivo tipificado sin
/// meter credenciales en el registro.
fn manifiesto_o_degradacion(resultado: Result<String, ErrorDeDeteccion>) -> Option<String> {
    match resultado {
        Ok(manifiesto) => Some(manifiesto),
        Err(causa) => {
            tracing::warn!(
                error = %causa,
                "no se ha podido calcular el manifest de cambios: se archiva con subida completa"
            );
            None
        }
    }
}

/// Calcula el manifest con un ejecutor inyectado.
///
/// Es el núcleo de [`PostgresChangeDetector`] y lo que hacen las pruebas deterministas: el
/// ejecutor es una clausura, así que no hace falta ni PostgreSQL ni un binario falso en disco.
fn calcular_manifest_con<F>(
    ejecutar: &F,
    argumentos: &[String],
    entorno: &[(String, String)],
) -> Result<String, ErrorDeDeteccion>
where
    F: Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion>,
{
    let mut argumentos_del_esquema = argumentos.to_vec();
    argumentos_del_esquema.push("--schema-only".to_owned());
    let esquema = respuesta(
        "pg_dump",
        ejecutar("pg_dump", &argumentos_del_esquema, entorno),
        entorno,
    )?;

    let mut argumentos_de_las_tablas = argumentos.to_vec();
    argumentos_de_las_tablas.extend([
        "--no-psqlrc".to_owned(),
        "--tuples-only".to_owned(),
        "--no-align".to_owned(),
        "--command".to_owned(),
        CONSULTA_DE_TABLAS.to_owned(),
    ]);
    let tablas = respuesta(
        "psql",
        ejecutar("psql", &argumentos_de_las_tablas, entorno),
        entorno,
    )?;

    let mut hasher = hasher_del_manifiesto(&esquema.stdout);

    for linea in String::from_utf8_lossy(&tablas.stdout).lines() {
        if linea.trim().is_empty() {
            continue;
        }
        let (esquema_de_la_tabla, tabla) =
            linea
                .split_once('|')
                .ok_or_else(|| ErrorDeDeteccion::Tablas {
                    linea: linea.to_owned(),
                })?;
        if esquema_de_la_tabla.is_empty()
            || tabla.is_empty()
            || esquema_de_la_tabla.contains(|c: char| c == '|' || c.is_control())
            || tabla.contains(|c: char| c == '|' || c.is_control())
        {
            return Err(ErrorDeDeteccion::Tablas {
                linea: linea.to_owned(),
            });
        }

        let mut argumentos_del_checksum = argumentos.to_vec();
        argumentos_del_checksum.extend([
            "--no-psqlrc".to_owned(),
            "--tuples-only".to_owned(),
            "--no-align".to_owned(),
            "--command".to_owned(),
            consulta_de_checksum(esquema_de_la_tabla, tabla),
        ]);
        let suma = respuesta(
            "psql",
            ejecutar("psql", &argumentos_del_checksum, entorno),
            entorno,
        )?;
        hasher.update(linea.as_bytes());
        hasher.update(b"\0");
        hasher.update(String::from_utf8_lossy(&suma.stdout).trim().as_bytes());
        hasher.update(b"\0");
    }

    Ok(manifiesto_en_hex(hasher))
}

/// Detector de cambios para PostgreSQL.
///
/// Combina `pg_dump --schema-only` con un checksum de los datos de cada tabla de usuario, sin
/// escribir nada en disco: la estructura y los checksums se hashean tal y como salen del proceso,
/// en el orden que devuelve `information_schema`. Si algún comando falla, no se calcula manifest
/// y el archivado hace una subida completa.
#[derive(Debug, Clone)]
pub struct PostgresChangeDetector {
    /// Los argumentos de conexión: `-U <usuario> -d <base>`, sin credenciales.
    argumentos: Vec<String>,
    /// Las credenciales, solo en el entorno de los hijos, nunca en `argv`.
    entorno: Vec<(String, String)>,
}

impl PostgresChangeDetector {
    /// Un detector sin argumentos de conexión: usan las variables de entorno de PostgreSQL.
    #[must_use]
    pub fn nuevo() -> Self {
        Self {
            argumentos: Vec::new(),
            entorno: Vec::new(),
        }
    }

    /// Crea un detector con los argumentos de conexión y el entorno dados.
    #[must_use]
    pub fn con_configuracion(argumentos: Vec<String>, entorno: Vec<(String, String)>) -> Self {
        Self {
            argumentos,
            entorno,
        }
    }

    /// Deriva el detector de la orden de volcado de la tarea.
    ///
    /// Solo `pg_dump` tiene una sola base a la que pedirle el esquema; `pg_dumpall` no, así que
    /// en ese caso no hay detector y el motor degrada a subida completa. La contraseña se copia
    /// del entorno del `exec` al entorno de los comandos de detección, sin llegar nunca a una
    /// línea de comandos ni a un registro. `conexion` trae `PGHOST`/`PGPORT` del proceso: sin
    /// ellos el detector intentaría hablar con un PostgreSQL local que no está ahí.
    ///
    /// El nombre de base se rechaza si tiene forma de *conninfo*: `psql -d` desviaría la
    /// conexión con la credencial del entorno, igual que se rechaza en el `\connect` del
    /// volcado. Ante la duda se degrada a subida completa.
    #[must_use]
    pub fn desde_la_orden(orden: &Orden, conexion: &[(String, String)]) -> Option<Self> {
        if orden.cmd.first().map(String::as_str) != Some("pg_dump") {
            return None;
        }
        let base = orden
            .cmd
            .iter()
            .position(|argumento| argumento == "-d")
            .and_then(|posicion| orden.cmd.get(posicion + 1))?;
        if crate::engine::restauracion::parece_cadena_de_conexion(base) {
            return None;
        }

        let mut entorno: Vec<(String, String)> = conexion.to_vec();
        entorno.extend(
            orden
                .env
                .iter()
                .filter_map(|variable| variable.split_once('='))
                .filter(|(clave, _)| *clave == "PGPASSWORD")
                .map(|(clave, valor)| (clave.to_owned(), valor.to_owned())),
        );
        Some(Self {
            argumentos: orden.cmd.iter().skip(1).cloned().collect(),
            entorno,
        })
    }
}

impl ChangeDetector for PostgresChangeDetector {
    fn change_manifest(&self) -> Option<String> {
        manifiesto_o_degradacion(calcular_manifest_con(
            &ejecutar_en_el_sistema,
            &self.argumentos,
            &self.entorno,
        ))
    }
}

/// El binario que entrega el esquema MySQL/MariaDB.
const PROGRAMA_DEL_VOLCADO_MYSQL: &str = "mysqldump";

/// El cliente que lista tablas y pide los checksums.
const PROGRAMA_DEL_CLIENTE_MYSQL: &str = "mysql";

/// La consulta que lista las tablas; el cliente la recibe por `argv`, nunca por un shell.
///
/// `SHOW TABLES` no distingue vistas de tablas base y su orden no está garantizado: checksumar
/// una vista puede dar `NULL` y un orden distinto cambiaría el manifest. `information_schema`
/// con `table_type = 'BASE TABLE'` y `ORDER BY table_name` fija las dos cosas en el servidor;
/// el detector vuelve a ordenar por si un cliente ignorase el `ORDER BY`.
const CONSULTA_DE_TABLAS_MYSQL: &str = "SELECT CONCAT(table_schema, CHAR(9), table_name) \
     FROM information_schema.tables \
     WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
     ORDER BY table_name;";

/// La base indicada en los argumentos de conexión, si la hay.
///
/// Se toma el último argumento que no sea una bandera: en `-h host -u usuario base` la base es
/// `base`, no el valor de `-h`.
fn base_de_los_argumentos(argumentos: &[String]) -> &str {
    argumentos
        .iter()
        .rev()
        .find(|argumento| !argumento.starts_with('-'))
        .map_or("", String::as_str)
}

/// Un nombre de base o tabla que se puede meter en un identificador entre comillas invertidas.
///
/// Las comillas invertidas se duplican al escribirlas, pero un carácter de control o una
/// contrabarra —que en MySQL cambia el significado de lo que sigue— hacen que el nombre no sea
/// representable con seguridad: se rechaza antes de construir la consulta.
fn nombre_seguro(nombre: &str) -> bool {
    !nombre.is_empty()
        && !nombre
            .contains(|caracter: char| caracter.is_control() || caracter == '\\' || caracter == '|')
}

/// Un identificador MySQL con las comillas invertidas del propio nombre duplicadas.
fn identificador_mysql(nombre: &str) -> String {
    nombre.replace('`', "``")
}

/// La forma del ejecutor inyectado en el detector MySQL.
type EjecutorDeDeteccion<'a> =
    dyn Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a;

/// Calcula el manifest de una fuente MySQL/MariaDB con un ejecutor inyectado.
///
/// El esquema sale de `mysqldump --no-data` y los datos de un `CHECKSUM TABLE ... EXTENDED` por
/// tabla, los dos en memoria y sin pasar por un shell. `EXTENDED` es obligatorio: `QUICK` puede
/// usar una cifra guardada y no detecta cambios. La lista de tablas se ordena antes de hashear
/// para que el orden físico del listado de tablas base no cambie el manifest.
fn calcular_manifest_mysql_con(
    ejecutar: &EjecutorDeDeteccion<'_>,
    argumentos: &[String],
    entorno: &[(String, String)],
    banderas_del_volcado: &[String],
    programa_del_volcado: &str,
    programa_del_cliente: &str,
) -> Result<String, ErrorDeDeteccion> {
    // Aplica los mismos topes que el ejecutor del sistema y convierte un desbordamiento en error.
    //
    // La salida que llega intacta se recorta antes de hashearse; la que ya viene más larga que
    // el tope no se usa: un prefijo recortado de un `mysqldump` no es un manifest fiable.
    let ejecutar_acotado = |programa: &str,
                            argumentos: &[String],
                            entorno: &[(String, String)]|
     -> std::io::Result<SalidaDeDeteccion> {
        let salida = ejecutar(programa, argumentos, entorno)?;
        if salida.stdout.len() >= TOPE_DE_SALIDA_DE_DETECCION {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "la salida del detector MySQL excede el tope",
            ));
        }
        Ok(SalidaDeDeteccion {
            exito: salida.exito,
            // El tope ya se comprobó arriba: pasar el `Vec` por un `Cursor` solo lo copiaría.
            stdout: salida.stdout,
            stderr: leer_con_tope(salida.stderr.as_slice(), TOPE_DEL_CRUDO)?,
        })
    };

    let mut argumentos_del_esquema = argumentos.to_vec();
    // Las banderas anti-bloqueo son del volcado; el cliente `mariadb` las rechaza.
    argumentos_del_esquema.extend_from_slice(banderas_del_volcado);
    argumentos_del_esquema.extend([
        "--no-data".to_owned(),
        // Sin esto el dump lleva la fecha de ejecución y el esquema cambia en cada copia.
        "--skip-dump-date".to_owned(),
    ]);
    let esquema = respuesta(
        programa_del_volcado,
        ejecutar_acotado(programa_del_volcado, &argumentos_del_esquema, entorno),
        entorno,
    )?;

    let mut argumentos_de_las_tablas = argumentos.to_vec();
    argumentos_de_las_tablas.extend([
        "--batch".to_owned(),
        "--skip-column-names".to_owned(),
        "--execute".to_owned(),
        CONSULTA_DE_TABLAS_MYSQL.to_owned(),
    ]);
    let tablas = respuesta(
        programa_del_cliente,
        ejecutar_acotado(programa_del_cliente, &argumentos_de_las_tablas, entorno),
        entorno,
    )?;

    let mut lineas: Vec<String> = String::from_utf8_lossy(&tablas.stdout)
        .lines()
        .filter(|linea| !linea.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    lineas.sort();
    lineas.dedup();

    let mut hasher = hasher_del_manifiesto(&esquema.stdout);

    for linea in lineas {
        // La consulta devuelve `esquema<TAB>tabla`. Un tabulador más dentro del nombre no se
        // puede distinguir de un campo nuevo: se rechaza la línea antes de separar los campos.
        if linea.matches('\t').count() != 1 {
            return Err(ErrorDeDeteccion::Tablas { linea });
        }
        let Some((base_de_la_tabla, tabla)) = linea.split_once('\t') else {
            return Err(ErrorDeDeteccion::Tablas { linea });
        };
        let base_de_la_tabla = base_de_la_tabla.trim();
        let tabla = tabla.trim();
        if !nombre_seguro(base_de_la_tabla) || !nombre_seguro(tabla) {
            return Err(ErrorDeDeteccion::Tablas { linea });
        }

        let mut argumentos_del_checksum = argumentos.to_vec();
        argumentos_del_checksum.extend([
            "--batch".to_owned(),
            "--skip-column-names".to_owned(),
            "--execute".to_owned(),
            format!(
                "CHECKSUM TABLE `{}`.`{}` EXTENDED;",
                identificador_mysql(base_de_la_tabla),
                identificador_mysql(tabla)
            ),
        ]);
        let suma = respuesta(
            programa_del_cliente,
            ejecutar_acotado(programa_del_cliente, &argumentos_del_checksum, entorno),
            entorno,
        )?;
        let checksum = String::from_utf8_lossy(&suma.stdout);
        let checksum = checksum.split_whitespace().last().unwrap_or("");
        if checksum.is_empty() || checksum.eq_ignore_ascii_case("NULL") {
            return Err(ErrorDeDeteccion::Tablas { linea });
        }

        hasher.update(base_de_la_tabla.as_bytes());
        hasher.update(b"|");
        hasher.update(tabla.as_bytes());
        hasher.update(b"|");
        hasher.update(checksum.as_bytes());
        hasher.update(b"\n");
    }

    Ok(manifiesto_en_hex(hasher))
}

/// Detector de cambios para MySQL y MariaDB.
///
/// Combina `mysqldump --no-data` con un `CHECKSUM TABLE ... EXTENDED` por tabla, sin ficheros
/// temporales y sin metacomandos: todos los clientes se invocan por `argv`. Ante un fallo hay
/// degradación a subida completa: `change_manifest()` devuelve `None` y avisa, sin abortar la copia.
pub struct MysqlChangeDetector<'a> {
    /// Los argumentos de conexión, sin credenciales y sin banderas del volcado: los entiende
    /// tanto `mariadb-dump` como `mariadb`.
    argumentos: Vec<String>,
    /// Las credenciales, solo en el entorno de los hijos.
    entorno: Vec<(String, String)>,
    /// El ejecutor inyectado en las pruebas; en producción, [`ejecutar_en_el_sistema`].
    ejecutar: Box<EjecutorDeDeteccion<'a>>,
    /// Banderas exclusivas del volcado de estructura: el cliente `mariadb`/`mysql` las rechaza.
    banderas_del_volcado: Vec<String>,
    /// El binario que entrega el esquema.
    programa_del_volcado: &'static str,
    /// El cliente que lista tablas y checksums.
    programa_del_cliente: &'static str,
}

impl<'a> MysqlChangeDetector<'a> {
    /// Crea un detector con un ejecutor inyectado: es el seam determinista de las pruebas.
    #[must_use]
    pub fn con_ejecutor<F>(
        ejecutar: &'a F,
        argumentos: &[String],
        entorno: &[(String, String)],
    ) -> Self
    where
        F: Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a,
    {
        Self {
            argumentos: argumentos.to_vec(),
            entorno: entorno.to_vec(),
            ejecutar: Box::new(ejecutar),
            banderas_del_volcado: Vec::new(),
            programa_del_volcado: PROGRAMA_DEL_VOLCADO_MYSQL,
            programa_del_cliente: PROGRAMA_DEL_CLIENTE_MYSQL,
        }
    }

    /// Crea un detector de producción, con los comandos ejecutados en el sistema.
    #[must_use]
    pub fn con_configuracion(argumentos: Vec<String>, entorno: Vec<(String, String)>) -> Self {
        Self::con_configuracion_y_clientes(
            argumentos,
            entorno,
            Vec::new(),
            PROGRAMA_DEL_VOLCADO_MYSQL,
            PROGRAMA_DEL_CLIENTE_MYSQL,
        )
    }

    /// Crea un detector de producción con los binarios del contenedor: `mariadb-dump` y `mariadb`
    /// donde no hay `mysqldump`/`mysql`. `banderas_del_volcado` solo se añaden al volcado de
    /// estructura; el cliente no las entiende.
    #[must_use]
    pub fn con_configuracion_y_clientes(
        argumentos: Vec<String>,
        entorno: Vec<(String, String)>,
        banderas_del_volcado: Vec<String>,
        programa_del_volcado: &'static str,
        programa_del_cliente: &'static str,
    ) -> Self {
        Self {
            argumentos,
            entorno,
            ejecutar: Box::new(ejecutar_en_el_sistema),
            banderas_del_volcado,
            programa_del_volcado,
            programa_del_cliente,
        }
    }
}

impl MysqlChangeDetector<'static> {
    /// Deriva el detector de la orden de volcado de la tarea, reutilizando su configuración.
    ///
    /// Se conservan el usuario, las banderas que no bloquean la base y la base nombrada. El host
    /// y el puerto se toman de `MYSQL_HOST`/`MYSQL_PORT` —los clientes corren en este proceso,
    /// no dentro del contenedor— y sustituyen a los de la orden si ésta los trajera. La
    /// contraseña se copia del entorno del `exec` al de los comandos del detector, sin llegar
    /// nunca a `argv`. Un volcado global (`--all-databases`) o sin base no tiene una sola base
    /// que checksumar: degrada a subida completa.
    #[must_use]
    pub fn desde_la_orden(orden: &Orden, conexion: &[(String, String)]) -> Option<Self> {
        let (programa_del_volcado, programa_del_cliente) =
            match orden.cmd.first().map(String::as_str) {
                Some("mariadb-dump") => ("mariadb-dump", "mariadb"),
                Some("mysqldump") => ("mysqldump", "mysql"),
                _ => return None,
            };
        if orden
            .cmd
            .iter()
            .any(|argumento| argumento == "--all-databases")
        {
            return None;
        }

        let host = conexion
            .iter()
            .find(|(clave, _)| clave == "MYSQL_HOST")
            .map(|(_, valor)| valor);
        let puerto = conexion
            .iter()
            .find(|(clave, _)| clave == "MYSQL_PORT")
            .map(|(_, valor)| valor);

        let mut argumentos = Vec::new();
        let mut banderas_del_volcado = Vec::new();
        let mut indice = 1;
        while indice < orden.cmd.len() {
            let argumento = &orden.cmd[indice];
            let lleva_valor = matches!(
                argumento.as_str(),
                "-h" | "--host" | "-P" | "--port" | "-u" | "--user"
            );
            let es_host = argumento == "-h"
                || argumento == "--host"
                || argumento.starts_with("--host=")
                || (argumento.starts_with("-h") && argumento.len() > 2);
            let es_puerto = argumento == "-P"
                || argumento == "--port"
                || argumento.starts_with("--port=")
                || (argumento.starts_with("-P") && argumento.len() > 2);
            let es_usuario = argumento == "-u"
                || argumento == "--user"
                || argumento.starts_with("--user=")
                || (argumento.starts_with("-u") && argumento.len() > 2);
            let es_transaccion = matches!(
                argumento.as_str(),
                "--single-transaction" | "--lock-tables=false" | "--skip-lock-tables"
            );
            if es_transaccion {
                // Son del `mariadb-dump`: el cliente `mariadb` las rechazaría en el listado y
                // en los checksums, así que viajan en su propio vector.
                banderas_del_volcado.push(argumento.clone());
                indice += 1;
                continue;
            }
            let conservar = if es_host {
                host.is_none()
            } else if es_puerto {
                puerto.is_none()
            } else {
                es_usuario
            };
            if conservar {
                argumentos.push(argumento.clone());
                if lleva_valor && let Some(valor) = orden.cmd.get(indice + 1) {
                    argumentos.push(valor.clone());
                    indice += 1;
                }
            } else if lleva_valor && indice + 1 < orden.cmd.len() {
                // La bandera la suple el entorno; su valor también se descarta.
                indice += 1;
            }
            indice += 1;
        }

        if let Some(host) = host {
            argumentos.extend(["-h".to_owned(), host.clone()]);
        }
        if let Some(puerto) = puerto {
            argumentos.extend(["-P".to_owned(), puerto.clone()]);
        }

        // El nombre del binario no es la base: solo se miran los argumentos que van detrás.
        let base = base_de_los_argumentos(orden.cmd.get(1..).unwrap_or_default());
        if !nombre_seguro(base) {
            return None;
        }
        argumentos.push(base.to_owned());

        let entorno = pares_del_entorno(&orden.env)
            .filter(|(clave, _)| *clave == "MYSQL_PWD")
            .map(|(clave, valor)| (clave.to_owned(), valor.to_owned()))
            .collect();

        Some(Self::con_configuracion_y_clientes(
            argumentos,
            entorno,
            banderas_del_volcado,
            programa_del_volcado,
            programa_del_cliente,
        ))
    }
}

impl ChangeDetector for MysqlChangeDetector<'_> {
    fn change_manifest(&self) -> Option<String> {
        manifiesto_o_degradacion(calcular_manifest_mysql_con(
            &self.ejecutar,
            &self.argumentos,
            &self.entorno,
            &self.banderas_del_volcado,
            self.programa_del_volcado,
            self.programa_del_cliente,
        ))
    }
}

/// Lo que hay que extraer, ya leído de la fila del §3.
///
/// Es la parte de [`Target`] que decide la extracción, y los campos anulables conservan su
/// `Option` porque **`NULL` y la cadena vacía no son lo mismo**: un target de directorio no
/// tiene contenedor y uno de base no tiene ruta de host, y eso el §3 lo dice con `NULL`, no
/// con `''`.
///
/// El [`Debug`] se deriva y es seguro: el único campo sensible es [`SecretString`], que
/// redacta su contenido en `Debug` y en `Display`. Ver la prueba del §7 en
/// [`crate::db::entities::target`], que fija lo mismo para la fila entera.
#[derive(Debug, Clone)]
pub struct Objetivo {
    /// Tipo de fuente, tal y como lo declara el `CHECK` del §3.
    pub tipo: TipoDeTarget,
    /// Contenedor del que extraer el volcado; `None` si es un directorio.
    pub container_name: Option<String>,
    /// Usuario de la base; `None` si es un directorio.
    pub db_user: Option<String>,
    /// Contraseña de la base, **ya descifrada**; `None` si es un directorio.
    pub db_password: Option<SecretString>,
    /// Base concreta del volcado; `None` implica volcado global.
    pub db_name: Option<String>,
    /// Ruta del directorio tal y como la ve este proceso; `None` si es una base.
    pub host_path: Option<String>,
    /// Ruta del `.db` **dentro** del contenedor; `None` salvo en un `sqlite`.
    pub db_path: Option<String>,
}

impl From<&Target> for Objetivo {
    /// La fila del §3, recortada a lo que la extracción necesita.
    ///
    /// Existe para que nadie copie seis campos a mano: un campo copiado de menos deja la
    /// extracción sin credencial o sin contenedor —y el fallo aparece lejos de aquí—, y uno
    /// copiado **de más** es una extracción del target equivocado, que es peor.
    fn from(fila: &Target) -> Self {
        Self {
            tipo: fila.target_type,
            container_name: fila.container_name.clone(),
            db_user: fila.db_user.clone(),
            db_password: fila.db_password.clone(),
            db_name: fila.db_name.clone(),
            host_path: fila.host_path.clone(),
            db_path: fila.db_path.clone(),
        }
    }
}

/// Por dónde sale la copia.
///
/// El [`Debug`] se deriva y es seguro, y conviene decir por qué: la variante de contenedor
/// lleva una [`Orden`], cuyo `Debug` publica el comando y los **nombres** de las variables de
/// entorno, nunca sus valores —la credencial va en el valor—. Eso es del transporte y está
/// fijado allí; aquí se hereda.
///
/// No se deriva `Clone`: la orden no lo es —es una orden para un `exec`, y una orden copiada
/// es una credencial copiada— y una ruta se construye una vez por copia, así que copiarla no
/// hace falta para nada.
#[derive(Debug)]
pub enum Ruta {
    /// Un proceso dentro del contenedor: el comando y su entorno.
    PorContenedor {
        /// Nombre del contenedor en el que hay que ejecutar la orden.
        contenedor: String,
        /// La orden, con la credencial —si la hay— en su entorno.
        orden: Orden,
        /// El `db_path` declarado cuando el tipo es `sqlite`, para comprobar su forma canónica
        /// dentro del contenedor **antes** de ejecutar el volcado; `None` en los demás tipos.
        ///
        /// No se lleva en la [`Orden`] porque no es parte de lo que se ejecuta: es un dato del
        /// objetivo que el motor necesita para confinar el campo antes de usarlo. La comprobación
        /// es un `readlink -f` **dentro del contenedor auxiliar** —ver
        /// [`comprobar_la_forma_canonica_del_db_path`]—: el target ya no necesita traer
        /// `readlink` ni `sqlite3`; los aporta la imagen de `KESTO_SQLITE_IMAGE`. La frontera
        /// del campo es el sistema de ficheros del auxiliar sobre el montaje implicado, porque
        /// es dentro de él donde el `..` o el enlace cambian a qué fichero llega la orden.
        db_path: Option<String>,
    },
    /// Un directorio del sistema de ficheros, tal como lo ve este proceso.
    ///
    /// Un target de tipo `directory` **no** pasa por Docker: no hay proceso que ejecutar. La
    /// ruta es la de [`Objetivo::host_path`], que el §3 guarda y que el `compose` del §8
    /// monta dentro del contenedor de Kesto; se lee con el origen local de la biblioteca, y
    /// eso se declara como añadido al SRS porque el §4 solo fija los comandos de las dos
    /// bases.
    PorFichero {
        /// Ruta del directorio, en el espacio de ficheros de este proceso.
        ruta: PathBuf,
    },
}

/// Elige la ruta y construye el comando.
///
/// No toca el sistema de ficheros ni habla con nadie: decide **por dónde** sale la copia y
/// con **qué** orden, y nada más. Que el contenedor exista o que la ruta esté ahí se averigua
/// al usarla —al ejecutar el `exec` o al archivar el directorio—, no aquí.
///
/// `raiz_de_copias` es la frontera del `host_path` de un target de directorio: la ruta se
/// **canonicaliza** —resolviendo los enlaces simbólicos de todos sus componentes, también los de
/// un directorio padre— y se rechaza si el resultado no queda bajo esa raíz. Se comprueba con la
/// ruta canónica y se opera con la **declarada**. Ver [`crate::engine::frontera`] para la regla
/// entera.
///
/// # El comando, y `db_name` decidiendo el alcance
///
/// Es el cabo suelto 3 del SRS. El §4.A fija `mariadb-dump --all-databases` y `pg_dumpall`,
/// que vuelcan el servidor **entero** e ignoran `backup_targets.db_name`, de modo que con
/// ellos la columna era decorativa. El esquema ya había declarado qué significa —`NULL` es
/// global, informado es una sola base—, así que lo que faltaba era hacer los comandos
/// coherentes con ella:
///
/// - `mariadb`: `mariadb-dump --single-transaction --quick --lock-tables=false -u<db_user>` y
///   después `--all-databases` —si `db_name` es nulo— o la base nombrada. `--single-transaction`
///   y `--lock-tables=false` son lo que permite volcar una base en producción sin bloquearla.
/// - `postgresql`: `pg_dumpall -U <db_user>` si `db_name` es nulo, y `pg_dump -U <db_user> -d
///   <db_name>` si no. `pg_dumpall` **no puede** volcar una sola base: para el caso concreto
///   hace falta `pg_dump`, que es otro binario.
///
/// # Errors
///
/// Devuelve [`ErrorDeExtraccion::CampoQueFalta`] si el objetivo no trae un campo que su tipo
/// necesita —`host_path` para un directorio, `container_name` y `db_user` para una base,
/// `container_name` y `db_path` para un `sqlite`—, [`ErrorDeExtraccion::CampoEnBlanco`] si lo
/// trae informado y no sirve, y
/// [`ErrorDeExtraccion::ValorQuePareceBandera`] si el valor de un campo que acaba en la línea
/// de comandos empieza por `-` —y entonces el cliente de volcado lo leería como una opción y
/// el alcance del volcado cambiaría sin que nada lo note—. Un `db_user` ausente en un target
/// de base es un objetivo incoherente y **no** un comando a medias: sin usuario, el cliente de
/// volcado no sabe con quién conectar.
///
/// Y devuelve [`ErrorDeExtraccion::FueraDeLaFrontera`] cuando el `host_path` de un directorio
/// queda fuera de `raiz_de_copias` —canonicalizado y comparado por componentes—: el alcance de la
/// ruta es lo que esta función comprueba además de su forma, y se aplica también a las filas
/// anteriores a la regla.
pub fn ruta(raiz_de_copias: &Path, objetivo: &Objetivo) -> Result<Ruta, ErrorDeExtraccion> {
    match objetivo.tipo {
        // Un target de directorio **no pasa por Docker**: no hay ningún proceso que ejecutar,
        // así que `PorContenedor` no se construye por este camino ni por ningún otro. La ruta
        // se interpreta en el espacio de ficheros de este proceso —el `compose` del §8 monta
        // el directorio del host dentro de Kesto—, que es la única lectura que tiene datos
        // detrás: para la otra haría falta un mapeo host→contenedor que nadie ha dado.
        TipoDeTarget::Directory => {
            let declarado = exigido(objetivo, "host_path", objetivo.host_path.as_deref())?;

            // La comprobación es **canónica** —resuelve los enlaces simbólicos de todos los
            // componentes, también los de un directorio padre— y vive en `frontera`, que es el
            // único sitio donde se decide qué es una ruta aceptable. Se comprueba con la ruta
            // canónica y se opera con la **declarada**: lo que se lee es el `host_path` tal cual,
            // que es el que el `compose` del §8 monta dentro de Kesto. Y va **antes** de construir
            // nada: un `host_path` fuera de la raíz no llega a abrir el repositorio ni a leer un
            // byte. Se aplica también a las filas anteriores a la regla, porque la API no es el
            // único camino al motor.
            frontera::confinar_host_path(raiz_de_copias, declarado)?;

            Ok(Ruta::PorFichero {
                ruta: PathBuf::from(declarado),
            })
        }

        TipoDeTarget::Mariadb => {
            let (contenedor, usuario, base) = datos_de_una_base(objetivo)?;

            let mut cmd = vec![
                "mariadb-dump".to_owned(),
                // Volcar una base en producción sin bloquearla: una transacción consistente y
                // sin cerrar las tablas mientras el volcado las recorre.
                "--single-transaction".to_owned(),
                "--quick".to_owned(),
                "--lock-tables=false".to_owned(),
                // El usuario va **pegado** a la bandera, que es como lo escribe el §4.A y
                // como lo entiende el cliente. La contraseña, en cambio, no está aquí: viaja
                // por el entorno y solo por el entorno.
                format!("-u{usuario}"),
            ];

            // Y aquí decide `db_name` el alcance: `NULL` es el servidor entero y un nombre es
            // esa sola base. Es la mitad que cierra el cabo suelto 3 del SRS.
            cmd.push(match base {
                Some(base) => base.to_owned(),
                None => "--all-databases".to_owned(),
            });

            Ok(Ruta::PorContenedor {
                contenedor: contenedor.to_owned(),
                orden: Orden {
                    cmd,
                    env: entorno_del_exec(TipoDeTarget::Mariadb, objetivo.db_password.as_ref()),
                },
                db_path: None,
            })
        }

        TipoDeTarget::Postgresql => {
            let (contenedor, usuario, base) = datos_de_una_base(objetivo)?;

            // `pg_dumpall` no puede volcar una sola base: para el caso concreto hace falta
            // `pg_dump`, que es **otro binario**. Y `-d` no es opcional en `pg_dump`: sin él
            // el volcado se lleva la base por defecto de la conexión, que no es la que el
            // operador nombró.
            let cmd = match base {
                Some(base) => vec![
                    "pg_dump".to_owned(),
                    "-U".to_owned(),
                    usuario.to_owned(),
                    "-d".to_owned(),
                    base.to_owned(),
                ],
                None => vec!["pg_dumpall".to_owned(), "-U".to_owned(), usuario.to_owned()],
            };

            Ok(Ruta::PorContenedor {
                contenedor: contenedor.to_owned(),
                orden: Orden {
                    cmd,
                    env: entorno_del_exec(TipoDeTarget::Postgresql, objetivo.db_password.as_ref()),
                },
                db_path: None,
            })
        }

        // Una fuente `sqlite` se copia **desde dentro** del contenedor con el cliente de la
        // propia base: `sqlite3 -readonly <db_path> .dump`. `.dump` produce un volcado SQL —las
        // sentencias que reconstruyen el esquema y los datos—, no una copia de bytes, y por eso
        // es consistente con la base en uso y con el modo WAL activo: un `cp` del `.db` —y de
        // su `-wal`— sería una copia de bytes en un instante, que puede restaurarse con
        // corrupción o con datos perdidos sin que nada lo delate. Y no es un `.backup`: el
        // volcado sale por `stdout` y viaja en streaming al repositorio, sin fichero temporal
        // en el lado de Kesto, que es lo que el §4 prohíbe.
        //
        // Y el `-readonly` no es decorativo: sin él `sqlite3` **crea** el fichero si la ruta no
        // existe, y `.dump` sobre una base recién creada —vacía— no emite nada y sale con
        // código 0. La ejecución acabaría en `success` con un volcado vacío, que es la peor
        // clase de fallo: una copia que existe, ocupa sitio y no se puede restaurar. Con
        // `-readonly` una ruta inexistente falla y el código de salida deja de mentir.
        //
        // El comando no lleva credenciales —un fichero SQLite no tiene usuario ni contraseña—,
        // así que su entorno va vacío y no hay nada que ocultar en la línea de comandos.
        TipoDeTarget::Sqlite => {
            let contenedor = exigido(
                objetivo,
                "container_name",
                objetivo.container_name.as_deref(),
            )?;
            let db_path = exigido(objetivo, "db_path", objetivo.db_path.as_deref())?;

            // La ruta acaba en la línea de comandos como argumento posicional, y un `db_path`
            // que empezara por `-` lo leería `sqlite3` como una opción —`-help`, `-version`— y
            // el volcado cambiaría sin que nada lo note. La guarda es la misma que la del
            // usuario y el nombre de base.
            let db_path = sin_ser_bandera(objetivo, "db_path", db_path)?;

            Ok(Ruta::PorContenedor {
                contenedor: contenedor.to_owned(),
                orden: Orden {
                    cmd: vec![
                        "sqlite3".to_owned(),
                        "-readonly".to_owned(),
                        db_path.to_owned(),
                        ".dump".to_owned(),
                    ],
                    env: Vec::new(),
                },
                // El `db_path` viaja con la ruta para que el motor compruebe su forma canónica
                // dentro del contenedor antes de volcar: un `..` o un enlace —en el último
                // componente o en un directorio padre— cambian lo que `sqlite3` leería.
                db_path: Some(db_path.to_owned()),
            })
        }
    }
}

/// Los tres campos que un target de base necesita, o el error del que falta.
///
/// Se comprueban **antes** de construir nada y en este orden: un objetivo al que le falta el
/// usuario o el contenedor no es un comando a medias, es un objetivo incoherente, y el motivo
/// tiene que decir cuál de los tres falta. El orden es el mismo para las dos bases, así que el
/// error de un objetivo al que le faltan dos campos no depende del tipo.
fn datos_de_una_base(objetivo: &Objetivo) -> Result<(&str, &str, Option<&str>), ErrorDeExtraccion> {
    let contenedor = exigido(
        objetivo,
        "container_name",
        objetivo.container_name.as_deref(),
    )?;
    let usuario = exigido(objetivo, "db_user", objetivo.db_user.as_deref())?;
    let base = campo_opcional(objetivo, "db_name", objetivo.db_name.as_deref())?;

    // Y los dos campos que acaban en la línea de comandos pasan por la guarda de las banderas:
    // el usuario y la base son argumentos de un `argv`, y uno que empiece por `-` no es un
    // nombre sino una opción. El `container_name` **no** pasa por ahí —es un parámetro de la
    // API, no un argumento— y por eso no se le aplica.
    let usuario = sin_ser_bandera(objetivo, "db_user", usuario)?;
    let base = base
        .map(|base| sin_ser_bandera(objetivo, "db_name", base))
        .transpose()?;

    Ok((contenedor, usuario, base))
}

/// Rechaza un valor que la línea de comandos leería como una bandera.
///
/// Es la guarda de los campos que acaban en el `cmd` —`db_user`, `db_name` y `db_path`—: no hay
/// intérprete de por medio, así que un `db_name` como `--all-databases` se pega como argumento
/// suelto y **el cliente lo lee como una opción**, de modo que el alcance que decidió la fila
/// del §3 se salta sin que nada lo note. Un nombre de base o de usuario que empiece por `-` no
/// es un nombre: se rechaza con un error propio —no se cita, ni se recorta, ni se escapa—,
/// porque una corrección silenciosa convertiría un error de la fila en un comando distinto al
/// que el operador cree haber pedido.
fn sin_ser_bandera<'a>(
    objetivo: &Objetivo,
    campo: &'static str,
    valor: &'a str,
) -> Result<&'a str, ErrorDeExtraccion> {
    if valor.starts_with('-') {
        return Err(ErrorDeExtraccion::ValorQuePareceBandera {
            tipo: nombre_del_tipo(objetivo.tipo),
            campo,
        });
    }

    Ok(valor)
}

/// Lo que dejó una extracción.
///
/// El [`Debug`] se deriva, y es seguro porque el motivo **ya viene depurado**: se guarda sin
/// la credencial —ver [`motivo_para_guardar`]—, así que publicarlo no publica un secreto. Lo
/// que **no** se puede publicar nunca es el `stderr` crudo, y no hay ningún sitio donde
/// sobreviva.
#[derive(Debug)]
pub struct Resultado {
    /// El código con el que salió el proceso.
    pub codigo: i32,
    /// Los bytes que se leyeron del proceso: es lo que el panel publica como
    /// `bytes_processed`, y **no** son los bytes que llegaron al repositorio.
    pub bytes_leidos: u64,
    /// Lo que el contenedor escribió por su canal de error, ya recortado y ya **sin la
    /// credencial**.
    pub motivo_del_contenedor: String,
}

/// Comprueba que el `db_path` declarado es su propia forma canónica **dentro del contenedor**.
///
/// Es la comprobación de alcance del campo, y su frontera no es una raíz de Kesto —el `.db` vive
/// en el sistema de ficheros de otro contenedor, del que Kesto no conoce la disposición—, sino el
/// contenedor declarado fuente de copia. La comprobación es un `exec` de `readlink -f <db_path>`
/// **sin `sh -c`**: el `argv` se construye entero, con el binario y sus argumentos, porque este
/// repositorio no mete una shell en medio de nada. El `stdout` de esa orden es la forma canónica
/// de la ruta, y la comparación —exacta— la hace [`frontera::coincide_con_su_forma_canonica`], que
/// es el único sitio donde se decide qué forma canónica vale.
///
/// Va **antes** de la orden que usa el `db_path` —el `.dump` de la extracción y la retirada más la
/// reimportación de la restauración—: un `..` o un enlace —en el último componente o, el
/// peligroso, en un directorio **padre**— cambian a qué fichero llega la orden, y la retirada de la
/// restauración **borra**, así que se comprueba antes de borrar nada.
///
/// # El `readlink` que falta es un fallo, no un «sigue»
///
/// Un contenedor sin `readlink` hace que la orden salga con un código distinto de cero, y eso se
/// trata como cualquier otro fallo de orden: se lee lo que el contenedor dijo por su canal de
/// error y se devuelve, sin ejecutar la orden de verdad. Hoy el `readlink` lo aporta el
/// contenedor auxiliar (`KESTO_SQLITE_IMAGE`), no el target: el requisito es de la imagen
/// auxiliar, no del contenedor destino.
///
/// # Visibilidad
///
/// **`pub(crate)`** porque la restauración lo reutiliza tal cual: el reverso de un volcado tiene
/// delante el mismo `db_path`, el mismo contenedor y el mismo cliente. Una segunda copia sería una
/// segunda verdad sobre qué es una forma canónica y sobre cómo se lee el canal de error.
///
/// # Errors
///
/// Devuelve [`ErrorDeExtraccion::FueraDeLaFrontera`] cuando la salida no coincide con el declarado,
/// [`ErrorDeExtraccion::FormaCanonicaNoSePudoComprobar`] cuando la orden sale con un código
/// distinto de cero —el `readlink` que falta— y [`ErrorDeExtraccion::Transporte`] cuando falla el
/// transporte, con lo que el contenedor alcanzó a decir por su canal de error ya depurado.
pub(crate) async fn comprobar_la_forma_canonica_del_db_path(
    cliente: &Cliente,
    contenedor: &str,
    db_path: &str,
    inactividad_maxima: Duration,
) -> Result<(), ErrorDeExtraccion> {
    let orden = Orden {
        cmd: vec!["readlink".to_owned(), "-f".to_owned(), db_path.to_owned()],
        env: Vec::new(),
    };

    // La forma canónica cabe en el declarado más un salto de línea: en cuanto llegue más que eso
    // ya no puede coincidir, así que se acota a ese tamaño y un contenedor que escriba sin parar
    // no infla memoria. El acotado no cambia el veredicto —lo que sobre no haría coincidir nada—,
    // y el motivo del canal de error se acumula por su cuenta con [`acumular_el_motivo`].
    let tope = db_path.len() + 2;
    let mut forma: Vec<u8> = Vec::new();
    let mut crudo: Vec<u8> = Vec::new();

    let codigo = {
        let mut al_llegar = |trozo: Trozo| match trozo.canal {
            Canal::Salida => {
                if forma.len() < tope {
                    let libres = tope - forma.len();
                    forma.extend_from_slice(&trozo.bytes[..libres.min(trozo.bytes.len())]);
                }
            }
            Canal::Error => acumular_el_motivo(&mut crudo, &trozo.bytes),
        };

        cliente
            .ejecutar(contenedor, &orden, inactividad_maxima, &mut al_llegar)
            .await
    };

    let dijo = motivo_para_guardar(crudo, &orden);

    match codigo {
        Ok(0) => frontera::coincide_con_su_forma_canonica(db_path, &forma).map_err(Into::into),
        // El `readlink` que falta, o un `readlink` que no pudo resolver la ruta: el código no es
        // cero y lo que el contenedor dijo es la pista. La orden de verdad no se ejecuta.
        Ok(codigo) => Err(ErrorDeExtraccion::FormaCanonicaNoSePudoComprobar {
            contenedor: contenedor.to_owned(),
            codigo,
            motivo: dijo,
        }),
        Err(causa) => Err(ErrorDeExtraccion::del_transporte(contenedor, causa, dijo)),
    }
}

/// Pide al motor crear el contenedor auxiliar efímero de una operación `sqlite`.
///
/// El engine no lee `KESTO_SQLITE_IMAGE` ni inspecciona montajes: pasa solo el
/// contenedor destino y el `db_path` al motor, que valida la imagen, elige el
/// montaje implicado y construye la configuración (etiquetas/cmd/red fijos).
pub(crate) async fn crear_auxiliar_sqlite(
    cliente: &Cliente,
    contenedor: &str,
    db_path: &str,
    solo_lectura: bool,
) -> Result<String, crate::docker::Error> {
    cliente
        .crear_contenedor_auxiliar(contenedor, db_path, solo_lectura)
        .await
}

/// Conduce el `exec`, alimenta el productor con su salida y devuelve lo que dejó.
///
/// El productor se **consume**: solo declara el final si el volcado salió bien. Ver el
/// encabezado del módulo para el porqué —es la composición de la condición de éxito— y aquí
/// solo la forma:
///
/// ```text
/// let resultado = volcar(&cliente, &contenedor, &orden, None, productor, INACTIVIDAD_MAXIMA).await?;
/// // …
/// if entrega.completa() { /* el volcado se entregó entero Y el proceso terminó bien */ }
/// ```
///
/// # Qué es un éxito y qué no
///
/// Devuelve `Ok` siempre que el `exec` **haya llegado a su término**, con cualquier código de
/// salida: un proceso que sale con `3` es un hecho que hay que poder contar —el código, los
/// bytes leídos y el motivo del contenedor—, y devolverlo como error perdería las tres cosas.
/// Lo que decide si la copia vale es
/// [`EntregaDelVolcado::completa`](crate::rustic::EntregaDelVolcado::completa), y el
/// productor se ha encargado de que signifique las dos cosas a la vez.
///
/// Devuelve `Err` cuando la extracción **no se pudo completar**: el transporte falló, el
/// contenedor no está, o el archivado se rindió y el volcado se quedó sin destino. En los
/// tres casos no hay hechos que devolver —la cuenta de bytes está a medias— y el productor se
/// suelta sin declarar el final, así que el puente lee el cierre como un volcado truncado:
/// falla cerrado.
///
/// Y en los dos últimos desenlaces —el transporte que se rompe y el archivado que se rinde— el
/// error se lleva además lo que el contenedor alcanzó a decir por su canal de error **ya sin
/// la credencial** (ver [`motivo_para_guardar`]): en un fallo a mitad de volcado, esa última
/// frase suele ser la única pista de por qué se quedó a medias, y hasta esta corrección se
/// tiraba con el `return`. El desenlace del contenedor ausente no lleva nada, y no es un
/// olvido: cuando el `exec` no llega a arrancar no hay canal de error del que leer, y en cuanto
/// lo hay el `404` viaja con el motivo en vez de por el camino del contenedor ausente —ver
/// [`ErrorDeExtraccion::del_transporte`]—.
///
/// # El runtime que conduce esto tiene que seguir vivo
///
/// Es la restricción medida del transporte y no se repite aquí: el hilo que lanza el `exec`
/// tiene que drenarlo con **su** runtime vivo, porque si el runtime muere mientras se drena,
/// el drenaje falla con «A Tokio 1.x context was found, but it is being shutdown». Ver el
/// `# Seguridad` de [`Cliente::ejecutar`](crate::docker::Cliente::ejecutar).
///
/// # La cuenta de bytes
///
/// [`Resultado::bytes_leidos`] cuenta lo que llegó por el **canal de salida**, que es el
/// volcado. El canal de error **no** suma: es el motivo de un fallo, y contarlo como datos
/// copiados diría que se leyó algo que no se archivó.
///
/// # Errors
///
/// Devuelve [`ErrorDeExtraccion::ContenedorQueNoEsta`] si el motor contesta que el contenedor
/// no existe, [`ErrorDeExtraccion::Transporte`] para el resto de fallos del transporte y
/// [`ErrorDeExtraccion::ArchivadoSeRindio`] si el productor descubre que ya nadie lee.
pub async fn volcar(
    cliente: &Cliente,
    contenedor: &str,
    orden: &Orden,
    db_path: Option<&str>,
    productor: ProductorDelVolcado,
    inactividad_maxima: Duration,
) -> Result<Resultado, ErrorDeExtraccion> {
    // SQLite no se vuelca en el contenedor destino: se materializa un contenedor
    // auxiliar efímero sin red con el montaje implicado en solo lectura, se
    // comprueba la forma canónica dentro de él y se ejecuta allí el `.dump`.
    // El `None` es el de los tipos que no tienen `db_path`.
    if let Some(db_path) = db_path {
        let auxiliar = crear_auxiliar_sqlite(cliente, contenedor, db_path, true)
            .await
            .map_err(|causa| ErrorDeExtraccion::del_transporte(contenedor, causa, String::new()))?;
        let comprobada = comprobar_la_forma_canonica_del_db_path(
            cliente,
            &auxiliar,
            db_path,
            inactividad_maxima,
        )
        .await;
        let resultado = match comprobada {
            Ok(()) => volcar_stream(cliente, &auxiliar, orden, productor, inactividad_maxima).await,
            Err(error) => Err(error),
        };
        if let Err(error) = cliente.borrar_contenedor_auxiliar(&auxiliar).await {
            tracing::warn!(
                auxiliar = %auxiliar,
                %error,
                "no se pudo borrar el contenedor auxiliar tras el volcado"
            );
        }
        return resultado;
    }
    volcar_stream(cliente, contenedor, orden, productor, inactividad_maxima).await
}

/// Volcado directo por streaming en un contenedor (sin comprobación de `db_path`).
async fn volcar_stream(
    cliente: &Cliente,
    contenedor: &str,
    orden: &Orden,
    productor: ProductorDelVolcado,
    inactividad_maxima: Duration,
) -> Result<Resultado, ErrorDeExtraccion> {
    let mut bytes_leidos: u64 = 0;
    let mut crudo: Vec<u8> = Vec::new();
    let mut sin_destino: Option<crate::rustic::Error> = None;

    // El cierre va **prestado** al transporte —un `&mut` de un `FnMut` es `FnMut`— y vive en
    // su propio bloque para que el préstamo acabe con la llamada: el productor se consume
    // después.
    let codigo = {
        let mut al_llegar = |trozo: Trozo| match trozo.canal {
            Canal::Salida => {
                bytes_leidos += trozo.bytes.len() as u64;

                // El primer envío que falle significa que el archivado se rindió y ya nadie
                // lee: se recuerda y **no** se vuelve a intentar.
                //
                // Y no se corta el `exec`, porque no se puede: el cierre que el transporte
                // acepta no devuelve nada, así que no hay forma de decirle «basta» desde
                // aquí. El proceso se drena hasta el final y sus bytes se descartan. Lo que
                // importa se cumple igual —el error no se pierde, el productor no declara el
                // final y la extracción acaba en fallo—.
                if sin_destino.is_none()
                    && let Err(causa) = productor.enviar(trozo.bytes)
                {
                    sin_destino = Some(causa);
                }
            }
            // El canal de error **no** es volcado: es el motivo de un fallo, y va al sitio de
            // los motivos. Se acumula tal cual —sin recortar y sin normalizar, que de eso se
            // encarga el final— pero **acotado**: el recorte llega cuando el proceso ya acabó,
            // así que sin tope este vector crecería mientras el contenedor escriba. El tope y
            // su margen están en [`acumular_el_motivo`].
            //
            // Y no se registra nada de lo que llega por aquí: el `Debug` de `Trozo` publica
            // sus bytes —está escrito en `src/docker`—, así que un trozo de este canal en un
            // registro sería el `stderr` del contenedor —con la credencial dentro, si el
            // contenedor la repite— escrito en el registro de Kesto.
            Canal::Error => acumular_el_motivo(&mut crudo, &trozo.bytes),
        };

        cliente
            .ejecutar(contenedor, orden, inactividad_maxima, &mut al_llegar)
            .await
    };

    // Un fallo del transporte no deja hechos que devolver: no hay código de salida y la
    // cuenta de bytes está a medias. El productor se suelta aquí mismo —sin `terminar`, que es
    // lo que hace el `drop` al volver—, así que el puente lee el cierre como un volcado
    // truncado: falla cerrado.
    let codigo = match codigo {
        Ok(codigo) => codigo,
        // Y el error se lleva el motivo acumulado —ya depurado, sin la credencial, y vacío si
        // el contenedor no llegó a decir nada—: es el desenlace en el que más tiene que decir,
        // porque el transporte se rompió con un volcado en marcha.
        Err(causa) => {
            return Err(ErrorDeExtraccion::del_transporte(
                contenedor,
                causa,
                motivo_para_guardar(crudo, orden),
            ));
        }
    };

    // El archivado se rindió a mitad: el volcado no tiene destino y lo que ocurra con el
    // proceso ya no cambia nada de la copia. El `Err` se lleva la causa para que el motivo que
    // acabe en la base diga **por qué** la ejecución no acabó, en vez de un «no se entregó», y
    // el motivo del contenedor por la misma razón que arriba: es la última frase que se
    // escribió antes de que el volcado se quedara sin destino.
    if let Some(causa) = sin_destino {
        return Err(ErrorDeExtraccion::ArchivadoSeRindio {
            contenedor: contenedor.to_owned(),
            causa,
            motivo: motivo_para_guardar(crudo, orden),
        });
    }

    // Y **aquí** está la condición de éxito, en una línea: el productor declara el final solo
    // si el proceso salió con cero. Cualquier otro código suelta el productor sin declararlo,
    // y el puente —que falla cerrado— lee ese cierre como un volcado **truncado**. Por eso
    // `EntregaDelVolcado::completa()` significa las dos cosas a la vez —el volcado se entregó
    // entero **y** el proceso terminó bien— y el motor no tiene que consultar el código por
    // separado para decidir si la copia vale. El código sigue viajando en el resultado, pero
    // para contarlo y para el motivo.
    if codigo == 0 {
        productor.terminar();
    } else {
        // Sin `terminar`. El `drop` va explícito porque el **instante** importa: es lo que
        // cierra el canal sin la señal del final, y con él se desbloquea el lector del puente,
        // que estaba esperando su trozo siguiente o su cierre.
        drop(productor);
    }

    Ok(Resultado {
        codigo,
        bytes_leidos,
        motivo_del_contenedor: motivo_para_guardar(crudo, orden),
    })
}

/// El error de la extracción: lo que puede fallar antes de tener un volcado que copiar.
///
/// Se llama [`ErrorDeExtraccion`] y **no** `Error` a propósito, aunque `src/rustic` llame así
/// al suyo: este módulo va a reexportarlo desde [`crate::engine`] junto a los tipos de la
/// orquestación —y el motor tendrá que nombrar a la vez su error, el del transporte y el de
/// la biblioteca—, así que un `Error` a secas obligaría a alias en cada import y dejaría el
/// nombre más corto para el que menos lo merece. Los tres errores de esta casa se llaman
/// distinto y se leen sin ambigüedad.
///
/// Cada variante conserva lo que hace falta para diagnosticar, y los motivos que vienen de
/// fuera —el mensaje del motor— se conservan tal cual, porque son del motor.
#[derive(Debug, Error)]
pub enum ErrorDeExtraccion {
    /// El objetivo no trae un campo que su tipo necesita.
    #[error(
        "a un objetivo de tipo `{tipo}` le falta `{campo}`: sin él no hay extracción que valga"
    )]
    CampoQueFalta {
        /// Tipo del objetivo, con el texto que guarda el `CHECK` del §3.
        tipo: &'static str,
        /// El campo sin informar.
        campo: &'static str,
    },

    /// El objetivo trae el campo, pero no sirve para nada.
    ///
    /// Informado y en blanco **no** es lo mismo que ausente: un `container_name` con espacios
    /// llegaría al motor y el fallo aparecería como «ese contenedor no existe», que manda a
    /// buscar el problema en el motor en vez de en la fila que se editó mal. Se distingue para
    /// que el motivo diga cuál de las dos cosas pasa.
    #[error(
        "el `{campo}` de un objetivo de tipo `{tipo}` está informado y en blanco: no nombra nada"
    )]
    CampoEnBlanco {
        /// Tipo del objetivo, con el texto que guarda el `CHECK` del §3.
        tipo: &'static str,
        /// El campo informado y vacío.
        campo: &'static str,
    },

    /// El objetivo trae un valor que la línea de comandos leería como una bandera.
    ///
    /// Los campos que acaban en la línea de comandos —`db_user`, `db_name` y `db_path`— los escribe un
    /// operador autenticado, pero eso no los hace inofensivos: no hay intérprete de por medio,
    /// así que un valor como `--all-databases` se pega como argumento suelto y **el cliente lo
    /// lee como una opción**, y el alcance que había decidido la fila del §3 se salta sin que
    /// nada lo note. No es una inyección de shell —no hay shell—, es una entrada que se
    /// interpreta como control, y se rechaza en vez de citarse: no hay forma de escribir un
    /// nombre de base o de usuario que empiece por `-` que sea legítima, y una cita silenciosa
    /// convertiría un error de la fila en un comando distinto al que el operador cree.
    ///
    /// El valor **no** se publica —ni aquí ni en el motivo—: lo que se nombra es el campo, que
    /// es lo que hace falta para encontrar la fila que se editó mal. El valor es una cadena
    /// que empieza por `-`, y publicarla sería meter un trozo de línea de comandos en el
    /// registro y en `job_executions.error_message`; `CampoEnBlanco` toma la misma decisión y
    /// por la misma razón.
    #[error(
        "el `{campo}` de un objetivo de tipo `{tipo}` empieza por `-`: la línea de comandos lo \
         leería como una bandera y el alcance del volcado cambiaría sin que nada lo note"
    )]
    ValorQuePareceBandera {
        /// Tipo del objetivo, con el texto que guarda el `CHECK` del §3.
        tipo: &'static str,
        /// El campo cuyo valor parece una bandera.
        campo: &'static str,
    },

    /// El contenedor del objetivo no está en el motor de contenedores.
    ///
    /// El motivo del motor se conserva —hoy dice «no such container», y es su texto—, y el
    /// nombre del contenedor se pone aquí porque es lo que el operador tiene que poder
    /// reconocer en la fila del §3.
    #[error("el contenedor `{contenedor}` no está: {motivo}")]
    ContenedorQueNoEsta {
        /// Contenedor al que se refería la extracción.
        contenedor: String,
        /// Mensaje del motor, tal cual.
        motivo: String,
    },

    /// El transporte con la API de Docker no llegó a completar la extracción.
    ///
    /// Cubre los otros desenlaces del transporte: el socket que no está, el motor que no
    /// contesta, y la orden que deja de producir salida. Los distingue el transporte, y aquí
    /// se conservan: el diagnóstico de cada uno se hace en un sitio distinto.
    ///
    /// Y lleva además lo que el contenedor alcanzó a escribir por su canal de error **ya
    /// depurado** —la salida de [`motivo_para_guardar`], nunca el `stderr` crudo, así que
    /// aquí no hay credencial que publicar—: en un fallo a mitad de volcado, la última frase
    /// del contenedor suele ser la única pista de por qué se quedó a medias. Vacío cuando no
    /// dijo nada, que es el caso del socket que se cae antes de arrancar el `exec`.
    ///
    /// No se deriva `#[from]` desde [`crate::docker::Error`] a propósito: el `?` construiría
    /// esta variante con el motivo vacío **sin que nadie se entere**, que es exactamente la
    /// pérdida que esta corrección viene a cerrar. Se construye por
    /// [`ErrorDeExtraccion::del_transporte`], que sí recibe el motivo.
    #[error("{causa}{}", lo_que_dijo_el_contenedor(.motivo))]
    Transporte {
        /// La causa del transporte, tal y como la informó la biblioteca.
        #[source]
        causa: crate::docker::Error,
        /// Lo que el contenedor dijo por su canal de error, sin la credencial; vacío si no
        /// llegó a decir nada.
        motivo: String,
    },

    /// El archivado dejó de leer y el volcado se quedó sin destino.
    ///
    /// No es un fallo del contenedor ni del proceso: es que el otro extremo del puente se
    /// rindió. La extracción lo detecta en cuanto un envío falla, y esta variante lleva la
    /// causa para que el motivo que se guarde diga **por qué** la ejecución no acabó —y el
    /// motivo del contenedor, depurado igual que en [`ErrorDeExtraccion::Transporte`], porque
    /// su última frase es la pista de qué estaba pasando cuando el volcado se quedó sin
    /// destino—.
    #[error(
        "la extracción de `{contenedor}` se ha quedado sin destino: el archivado del volcado dejó de leer ({causa}){}",
        lo_que_dijo_el_contenedor(.motivo)
    )]
    ArchivadoSeRindio {
        /// Contenedor del que se estaba extrayendo.
        contenedor: String,
        /// La causa, tal y como la informó el puente.
        #[source]
        causa: crate::rustic::Error,
        /// Lo que el contenedor dijo por su canal de error, sin la credencial; vacío si no
        /// llegó a decir nada.
        motivo: String,
    },

    /// La ruta de un campo no se puede usar: queda fuera de su frontera.
    ///
    /// Es el desenlace de [`frontera::confinar_host_path`] cuando el `host_path` de un directorio
    /// no queda bajo la raíz de copias —resueltos sus enlaces simbólicos— y el de
    /// [`frontera::coincide_con_su_forma_canonica`] cuando el `db_path` de un `sqlite` no es,
    /// dentro del contenedor, su propia forma canónica.
    ///
    /// El motivo de [`FronteraError`] **nombra el campo** —`host_path` o `db_path`— y **no**
    /// publica ninguna ruta: es la parte que el operador necesita para encontrar la fila que se
    /// editó mal, y lo que no escribió no sale de aquí. Se construye con el `?` desde el error de
    /// la frontera, que es lo que conserva el campo sin reescribirlo.
    #[error("{causa}")]
    FueraDeLaFrontera {
        /// El motivo de la frontera, con el campo nombrado y sin publicar la ruta.
        #[from]
        causa: FronteraError,
    },

    /// No se pudo comprobar la forma canónica del `db_path` dentro del contenedor.
    ///
    /// La comprobación es un `exec` de `readlink -f <db_path>` —sin `sh -c`— y este es el
    /// desenlace de que ese `exec` **no salga con cero**: lo más probable es que el contenedor no
    /// traiga `readlink`, que es un requisito del target `sqlite` junto a `sqlite3`. El motivo del
    /// contenedor viaja dentro, depurado como en cualquier otra orden, para que el operador sepa
    /// si fue un binario que falta o un contenedor que no está.
    ///
    /// Sin esta comprobación no se ejecuta el volcado: una ruta cuya forma canónica no se pudo
    /// leer no se puede dar por confinada, y suponer que coincide sería confiar en el campo que
    /// se está intentando acotar.
    #[error(
        "no se ha podido comprobar la forma canónica de `db_path` en `{contenedor}`: la orden \
         salió con el código {codigo}{}",
        lo_que_dijo_el_contenedor(.motivo)
    )]
    FormaCanonicaNoSePudoComprobar {
        /// Contenedor en el que se intentó la comprobación.
        contenedor: String,
        /// Código de salida de la orden de comprobación.
        codigo: i32,
        /// Lo que el contenedor dijo por su canal de error, sin la credencial; vacío si no dijo
        /// nada.
        motivo: String,
    },
}

/// Lo que un error añade con lo que dijo el contenedor, si dijo algo.
///
/// Es la mitad de la decoración de [`ErrorDeExtraccion::Transporte`] y de
/// [`ErrorDeExtraccion::ArchivadoSeRindio`], y vive aquí para que las dos variantes lo digan
/// igual: vacío cuando no hay nada que decir —un motivo que no existe no puede dejar un «el
/// contenedor dijo:» colgado en el mensaje, que se leería como que sí dijo—, y con el motivo
/// detrás cuando lo hay.
///
/// Lo que entra aquí ya viene de [`motivo_para_guardar`]: sin la credencial y recortado. Es la
/// única forma de que un error pueda llevar lo que dijo el contenedor sin publicar un secreto.
pub(crate) fn lo_que_dijo_el_contenedor(motivo: &str) -> String {
    if motivo.trim().is_empty() {
        return String::new();
    }

    format!("; el contenedor dijo: {motivo}")
}

impl ErrorDeExtraccion {
    /// Traduce un fallo del transporte, reconociendo el caso del contenedor que no está.
    ///
    /// El transporte ya distingue un `404` del motor de un problema del socket, y aquí se
    /// conserva esa distinción en el vocabulario de la extracción porque los dos desenlaces
    /// no se arreglan igual: uno es un `container_name` que no corresponde a ningún
    /// contenedor en marcha —se corrige la fila del §3— y el otro es un motor al que no se
    /// llega —se corrige el despliegue—.
    ///
    /// El `motivo` es lo que el contenedor dijo por su canal de error, ya depurado. Y decide el
    /// desenlace del `404`: cuando el `exec` no llegó a arrancar —el `create_exec` contesta que
    /// el contenedor no está, y entonces el búfer del canal de error está vacío por
    /// construcción— el desenlace es «el contenedor no está». Un `404` que llegue **con** algo
    /// escrito por el canal de error es otro caso —el contenedor desapareció a mitad del
    /// drenaje, o al preguntarle por el código— y ahí lo que el contenedor dijo tiene el mismo
    /// valor que en cualquier otro fallo del transporte, así que va con él: el `404` sigue
    /// dicho dentro de la causa, que es lo que el diagnóstico necesita.
    fn del_transporte(contenedor: &str, causa: crate::docker::Error, motivo: String) -> Self {
        match causa {
            // El 404 es el motor diciendo que ese contenedor no está. Se reconoce aquí para
            // que el operador lea «el contenedor `x` no está» y no un código de estado: el
            // diagnóstico es mirar la fila del §3, no el motor.
            crate::docker::Error::MotorContesta {
                status_code: 404,
                message,
                ..
            } if motivo.is_empty() => Self::ContenedorQueNoEsta {
                contenedor: contenedor.to_owned(),
                motivo: message,
            },

            // Todo lo demás se conserva tal cual, con la variante del transporte: es donde
            // están el socket que no existe, el motor que no contesta y la orden que dejó de
            // producir salida, y cada uno se diagnostica en un sitio distinto. Con lo que el
            // contenedor alcanzó a decir, que es la mitad que faltaba para diagnosticarlo.
            causa => Self::Transporte { causa, motivo },
        }
    }
}

/// El texto con el que se nombra un tipo de target: el mismo que guarda el `CHECK` del §3.
///
/// El motivo se lee en el panel y nombra el tipo como lo nombra la base —`mariadb`, no
/// `Mariadb`—, que es como el operador lo ve al mirar la columna. Un `sqlite` se nombra
/// `sqlite`, no `sqlite3`: el segundo es el binario.
///
/// # Visibilidad
///
/// **`pub(crate)`** porque la restauración lo comparte: sus motivos nombran el tipo igual, y dos
/// bocas que escribieran el mismo vocabulario podrían separarse el día que se añada un tipo.
pub(crate) fn nombre_del_tipo(tipo: TipoDeTarget) -> &'static str {
    match tipo {
        TipoDeTarget::Mariadb => "mariadb",
        TipoDeTarget::Postgresql => "postgresql",
        TipoDeTarget::Directory => "directory",
        TipoDeTarget::Sqlite => "sqlite",
    }
}

/// Un campo que el tipo exige: o su valor, o el error que dice cuál falta.
///
/// El valor se devuelve **tal cual se informó**: se rechaza el que está en blanco —no puede
/// nombrar un contenedor ni una ruta—, pero no se recorta por dentro. Recortar una ruta o un
/// nombre de base sería cambiar en silencio lo que el operador escribió, y esta casa no
/// corrige en silencio.
fn exigido<'a>(
    objetivo: &Objetivo,
    campo: &'static str,
    valor: Option<&'a str>,
) -> Result<&'a str, ErrorDeExtraccion> {
    let tipo = nombre_del_tipo(objetivo.tipo);

    match valor {
        None => Err(ErrorDeExtraccion::CampoQueFalta { tipo, campo }),

        // El que solo tiene espacios no nombra nada: un contenedor `" "` no es un contenedor y
        // una ruta `"   "` no es una ruta. Se distingue del ausente para que el motivo mande a
        // la fila del §3 —el campo está informado— y no a un «no existe» del motor, que es
        // donde el operador buscaría el problema si los dos desenlaces dijeran lo mismo.
        Some(valor) if valor.trim().is_empty() => {
            Err(ErrorDeExtraccion::CampoEnBlanco { tipo, campo })
        }

        // Y se devuelve **tal cual se informó**: recortar por dentro una ruta o un nombre de
        // base sería cambiar en silencio lo que el operador escribió.
        Some(valor) => Ok(valor),
    }
}

/// Un campo que el §3 declara anulable: `None` es legítimo y significa lo que dice el §3.
///
/// `db_name` es el caso: `NULL` significa volcado global y no es un hueco que rellenar. Lo
/// que sí se rechaza es un `Some` en blanco, que no es `NULL` ni una base: sería un volcado
/// sin alcance declarado.
fn campo_opcional<'a>(
    objetivo: &Objetivo,
    campo: &'static str,
    valor: Option<&'a str>,
) -> Result<Option<&'a str>, ErrorDeExtraccion> {
    match valor {
        None => Ok(None),

        Some(valor) if valor.trim().is_empty() => Err(ErrorDeExtraccion::CampoEnBlanco {
            tipo: nombre_del_tipo(objetivo.tipo),
            campo,
        }),

        Some(valor) => Ok(Some(valor)),
    }
}

/// El entorno del `exec`: la contraseña, **nunca** en la línea de comandos.
///
/// La variable es la del cliente que va a volcar —`MYSQL_PWD` para MariaDB y `PGPASSWORD`
/// para PostgreSQL—, y las dos las entienden sus clientes de toda la vida. Sin contraseña no
/// se añade variable ninguna.
///
/// Y una contraseña **vacía** tampoco: `MYSQL_PWD=` no significa «sin contraseña», significa
/// «con contraseña vacía», que no es lo mismo y haría fallar la conexión por un camino que no
/// dice nada de esto. Como la capa de datos no deja guardar un secreto vacío, la guarda es la
/// mitad simétrica de aquélla.
///
/// El valor sale de [`SecretString::expose`], que es el único camino por el que el contenido
/// del tipo sale —y por eso es un método con nombre: cada sitio que lo usa se ve—. Lo que se
/// construye es el `CLAVE=valor` que el `exec` necesita, y esa cadena vive en una [`Orden`],
/// cuyo `Debug` publica el nombre de la variable y nunca su valor.
///
/// # Visibilidad
///
/// **`pub(crate)`** porque la restauración lo reutiliza tal cual: el reverso de un volcado se
/// ejecuta con el mismo cliente y la misma credencial por el mismo camino. Una segunda copia de
/// esta función sería una segunda verdad sobre el nombre de la variable y sobre qué significa una
/// contraseña vacía.
pub(crate) fn entorno_del_exec(
    tipo: TipoDeTarget,
    contrasena: Option<&SecretString>,
) -> Vec<String> {
    // Sin contraseña no se añade **nada**: el `env` es aditivo sobre el del contenedor, así
    // que una variable de más es una variable de más.
    let Some(contrasena) = contrasena else {
        return Vec::new();
    };

    // `expose` es el único camino por el que el valor sale del `SecretString`, y está aquí y
    // en ningún otro sitio de este fichero.
    let valor = contrasena.expose();

    // Una contraseña vacía tampoco entra: `MYSQL_PWD=` no significa «sin contraseña»,
    // significa «con contraseña vacía», que no es lo mismo y haría fallar la conexión por un
    // camino que no dice nada de esto.
    if valor.is_empty() {
        return Vec::new();
    }

    let variable = match tipo {
        TipoDeTarget::Mariadb => "MYSQL_PWD",
        TipoDeTarget::Postgresql => "PGPASSWORD",

        // Un directorio no pasa por Docker: no hay `exec` al que darle un entorno. No se
        // puede alcanzar desde `ruta` —el directorio sale por el sistema de ficheros— y se
        // contesta con el entorno vacío en vez de con un pánico: un motor no se cae por un
        // camino que no debía recorrerse.
        TipoDeTarget::Directory => return Vec::new(),

        // Un `sqlite` no tiene credenciales de base: un fichero SQLite no guarda usuario ni
        // contraseña. La rama existe para que el `match` sea exhaustivo y para que un día que
        // alguien le dé contraseña a este tipo —cosa que el §3 no contempla— lo vea aquí y no
        // en un `MYSQL_PWD` que ningún cliente leería.
        TipoDeTarget::Sqlite => return Vec::new(),
    };

    // Lo que se construye aquí es la credencial en claro dentro de una cadena, y es
    // inevitable: es lo que el `exec` necesita. Esa cadena vive en una `Orden`, cuyo `Debug`
    // publica el nombre de la variable y nunca su valor; y la exposición que no se puede
    // cortar por tipo —la petición que serializa la biblioteca a `DEBUG`— se corta por filtro
    // de registro en el arranque.
    vec![format!("{variable}={valor}")]
}

/// Acumula lo que el proceso escribió por su canal de error, hasta [`TOPE_DEL_CRUDO`].
///
/// Acotado y no «todo lo que llegue»: el motivo se recorta al final —cuando el proceso ya
/// acabó—, así que retener más de lo que el recorte va a conservar no compra nada y sí deja a
/// un contenedor que escriba sin parar inflando memoria en el proceso del motor. Lo que se
/// tira aquí es exactamente lo que no cabría en el motivo, y el margen de [`TOPE_DEL_CRUDO`]
/// cubre que el corte caiga en mitad de un carácter: el recorte por carácter va después y el
/// margen garantiza que ese corte quede más allá de los caracteres que se conservan.
pub(crate) fn acumular_el_motivo(crudo: &mut Vec<u8>, bytes: &[u8]) {
    let libres = TOPE_DEL_CRUDO.saturating_sub(crudo.len());
    let hasta = libres.min(bytes.len());

    crudo.extend_from_slice(&bytes[..hasta]);
}

/// El motivo del contenedor listo para guardarse: **sin la credencial** y **recortado**.
///
/// El orden de las dos cosas no es indiferente, y por eso están en la misma función: primero
/// se quita la credencial y **después** se recorta. Al revés, un motivo cuya contraseña
/// estuviera justo en el borde del límite se cortaría **por dentro de la credencial**, el
/// valor buscado ya no aparecería entero y se guardarían sus primeros caracteres —que es
/// publicar media credencial creyendo haberla quitado—. Con este orden, lo único que puede
/// quedar cortado a medias es la marca que la sustituye, y la marca no dice nada de nadie.
///
/// El búfer crudo entra **por valor** y no sale de aquí: es lo único que lleva el `stderr` sin
/// depurar, y consumirlo en esta función deja claro que no sobrevive a ella. Lo que sale es un
/// [`String`] que ya no lleva la credencial.
///
/// Y de dónde viene: lo acumula [`acumular_el_motivo`], que lo deja acotado a
/// [`TOPE_DEL_CRUDO`]. Lo que se tiró allí es lo que no cabría en el motivo, así que esta
/// función nunca ve el `stderr` entero sino su principio —que es justo lo que el recorte
/// conservaría— y el llamante no tiene que acordarse de nada.
///
/// # Visibilidad
///
/// **`pub(crate)`** porque el motor la reutiliza: es la red que quita los valores del entorno y
/// recorta, y el motor tiene motivos que vienen de fuera —el de un error de la biblioteca de
/// copia— que se guardan en la misma columna que éste. Reimplementarla allí sería tener dos
/// redes, y el día que una se ampliara la otra seguiría con el agujero.
pub(crate) fn motivo_para_guardar(crudo: Vec<u8>, orden: &Orden) -> String {
    // El `stderr` de un contenedor no tiene por qué ser UTF-8 válido —una base puede
    // escribirlo en la codificación de su idioma—, así que lo que no lo sea se sustituye en
    // vez de rechazarse: perder el motivo entero por un byte raro dejaría al operador sin el
    // único texto que dice qué pasó.
    let texto = String::from_utf8_lossy(&crudo);

    // Primero la credencial, después el recorte. Ver el encabezado de la función.
    recortar(&quitar_los_valores_del_entorno(
        &texto,
        pares_del_entorno(&orden.env),
    ))
}

/// El texto **sin** los valores que llegaron por el entorno.
///
/// Recibe pares `(clave, valor)` en vez de una [`Orden`] porque la misma red la necesitan los
/// detectores: su entorno es un `&[(String, String)]` y el `stderr` de un cliente puede repetir
/// la contraseña que se le entregó. Tener dos redes —una para el motor y otra para el detector—
/// dejaría un agujero en la que se olvidara ampliar.
///
/// Se quitan **todos** los valores, no solo los de las dos variables que hoy llevan una
/// contraseña: el día que una orden o un detector lleve otra credencial —un fichero de
/// credenciales, un testigo— la red es la misma sin que nadie tenga que acordarse de ampliarla.
///
/// Un valor **vacío** no se quita: sustituir la cadena vacía insertaría la marca entre todos
/// los caracteres del motivo y lo dejaría ilegible. Y como una contraseña vacía no llega a
/// entrar en el entorno (ver [`entorno_del_exec`]), las dos mitades van juntas.
///
/// Lo que **no** se hace con el valor: copiarlo. La comparación y la sustitución trabajan
/// sobre el `&str` que ya vive en la orden, sin pasar por ninguna estructura nueva que un
/// `Debug` pueda publicar y sin construir una segunda copia del secreto.
///
/// # El orden: de mayor a menor longitud
///
/// La sustitución va del valor **más largo** al más corto, y no en el orden del entorno. La
/// razón es concreta: dos valores en los que uno es **prefijo** del otro —`Zq7-clave` y
/// `Zq7-clave-de-base`— dejan la punta del largo en el texto si primero se sustituye el corto,
/// porque después la sustitución del largo ya no encuentra su cadena entera y lo que sobrevive
/// es su cola. Del más largo al más corto, el largo se va antes de que nadie le corte nada y
/// lo que queda del corto son sus apariciones de verdad.
///
/// Hoy no es alcanzable —una orden lleva cero o una variable—, pero el contrato de esta red es
/// el día en que una orden lleve otra credencial, y una red que no cubre ese caso es peor que
/// no tenerla: se creería cubierto. Dos valores de la **misma** longitud no pueden ser prefijo
/// uno del otro, así que el orden entre iguales da igual.
fn quitar_los_valores_del_entorno<'a, I>(texto: &str, pares: I) -> String
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let mut limpio = texto.to_owned();

    let mut valores: Vec<&str> = pares
        .into_iter()
        .map(|(_clave, valor)| valor)
        // El valor vacío se salta: `replace("")` insertaría la marca **entre todos** los
        // caracteres del motivo y lo dejaría ilegible. Y como una contraseña vacía no llega a
        // entrar en el entorno, las dos mitades van juntas.
        .filter(|valor| !valor.is_empty())
        .collect();
    valores.sort_by_key(|valor| std::cmp::Reverse(valor.len()));

    for valor in valores {
        // Y el valor se usa **prestado**, desde el `&str` que ya vive en la orden o en el
        // detector: no se construye ninguna copia del secreto que pueda acabar en un `Debug` o
        // en un registro, y la única cadena nueva es la que sale con la marca dentro.
        limpio = limpio.replace(valor, REDACTED);
    }

    limpio
}

/// Los pares `(clave, valor)` del entorno de una orden.
///
/// Una variable sin `=` no tiene valor que quitar y se descarta: no es una variable de
/// entorno, es una cadena que alguien puso donde no iba.
fn pares_del_entorno(env: &[String]) -> impl Iterator<Item = (&str, &str)> {
    env.iter().filter_map(|variable| variable.split_once('='))
}

/// Corta el motivo a [`LIMITE_DEL_MOTIVO`] caracteres, y lo dice cuando lo corta.
///
/// **Por carácter y no por byte**: el `stderr` de un contenedor lleva acentos y, con acentos,
/// caracteres de más de un byte. Un corte por byte parte el carácter por la mitad —en Rust ni
/// siquiera compila, porque un `&str` no puede quedar desalineado— y lo que quedaría no es un
/// texto más corto: es un texto roto.
///
/// El `…` final no es adorno: es la única señal de que el motivo está incompleto. Sin él, un
/// error cortado se leería como el error entero y el operador buscaría una frase que no está
/// en ninguna parte.
///
/// Y el borde, escrito para que no lo «arregle» nadie: un motivo que mida **exactamente** el
/// límite no se toca —cabe—, y uno que mida uno más se corta a [`LIMITE_DEL_MOTIVO`] caracteres
/// contando el `…`, así que pierde un carácter respecto a lo que traía. El resultado mide el
/// límite en los dos casos, que es lo que el campo de la base puede guardar.
///
/// # Visibilidad
///
/// **`pub(crate)`** por lo mismo que [`motivo_para_guardar`]: el motor tiene motivos que **ya
/// vienen depurados** —el del contenedor, que sale de [`volcar`]— y lo único que les falta es
/// el recorte. Volver a pasarlos por la red de los valores del entorno no haría daño, pero
/// exigiría inventar una orden que no existe; el recorte sí es el mismo, y por eso se
/// comparte.
pub(crate) fn recortar(motivo: &str) -> String {
    if motivo.chars().count() <= LIMITE_DEL_MOTIVO {
        return motivo.to_owned();
    }

    // Un carácter del límite se reserva para el `…`, así que el resultado mide exactamente el
    // límite. Y el corte es por carácter —`take` avanza por caracteres—, así que ningún
    // carácter de más de un byte puede quedar partido: en Rust un `&str` no puede quedar
    // desalineado, así que la alternativa ni siquiera compila; el riesgo real sería la de
    // tratar los bytes a mano, y ésa es la que esta línea descarta.
    let mut recortado: String = motivo.chars().take(LIMITE_DEL_MOTIVO - 1).collect();
    recortado.push('…');

    recortado
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Read;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{
        CAPACIDAD_DEL_CANAL, CONSULTA_DE_TABLAS, ChangeDetector, ErrorDeDeteccion,
        ErrorDeExtraccion, INACTIVIDAD_MAXIMA, LIMITE_DEL_MOTIVO, MysqlChangeDetector, Objetivo,
        PostgresChangeDetector, Resultado, Ruta, SalidaDeDeteccion, TOPE_DEL_CRUDO,
        acumular_el_motivo, calcular_manifest_con, consulta_de_checksum, ejecutar_en_el_sistema,
        entorno_del_exec, motivo_para_guardar, nombre_del_tipo, recortar, ruta, volcar,
    };
    use crate::db::entities::{Target, TipoDeTarget};
    use crate::docker::{Cliente, Orden};
    use crate::engine::frontera::{Campo, FronteraError};
    use crate::rustic::{ProductorDelVolcado, TunelDelVolcado, tunel_del_volcado};
    use crate::secret::{REDACTED, SecretString};
    use crate::test_support::{
        BufferDeLog, ContenedorDePrueba, TIMEOUT_DEL_MOTOR, capturar_log, cliente_del_motor,
        directorio_de_prueba, lector_del_volcado, socket_del_motor,
    };
    use tracing_subscriber::EnvFilter;

    /// Contraseña distinguible: si aparece en una salida, la salida es el fallo.
    ///
    /// Empieza por caracteres que no aparecen en ningún otro texto de estas pruebas, porque
    /// una de ellas busca los **prefijos** de la contraseña y un prefijo que coincidiera con
    /// el texto de al lado daría un falso positivo.
    const CONTRASENA: &str = "Zq7-clave-de-base-distinguible";

    /// Plazo de inactividad del estancamiento: tiene que vencer, así que es corto.
    ///
    /// Dos segundos y no los 500 ms que usa el transporte: aquí la prueba necesita que el
    /// contenedor alcance a escribir su motivo por el canal de error **antes** de callarse, y
    /// lo que mide es el estancamiento, no la carrera de arranque del `exec`.
    const PLAZO_ESTANCADO: Duration = Duration::from_secs(2);

    // ── Ayudantes ────────────────────────────────────────────────────────────

    /// La raíz de copias de las pruebas que no miden el alcance de una ruta.
    ///
    /// No hace falta que exista: la comparación por componentes de [`super::ruta`] es de texto
    /// para las filas que no traen `host_path`, y los casos de directorio que sí miden el alcance
    /// declaran su propia raíz.
    const RAIZ: &str = "/backup_sources";

    /// La raíz de copias de las pruebas de forma, como `&Path`.
    fn raiz() -> &'static Path {
        Path::new(RAIZ)
    }

    /// El texto de una ruta de prueba, que el arnés construye siempre en UTF-8.
    fn texto(ruta: &Path) -> &str {
        ruta.to_str().expect("las rutas de prueba son UTF-8")
    }

    /// Un `SecretString` con el valor dado.
    fn secreto(valor: &str) -> SecretString {
        SecretString::new(valor.to_owned())
    }

    /// La línea de comandos como la escribiría un `argv`, para poder compararla entera.
    ///
    /// Comparar el `cmd` **completo** y no solo la presencia de una bandera es deliberado: lo
    /// que la spec fija es el comando, con su orden, y una bandera de más o de menos que no
    /// se nombre en la prueba pasaría desapercibida con una aserción de pertenencia.
    fn argv(argumentos: &[&str]) -> Vec<String> {
        argumentos
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect()
    }

    /// Un objetivo de MariaDB con todo informado, y el alcance que diga `db_name`.
    fn objetivo_mariadb(db_name: Option<&str>) -> Objetivo {
        Objetivo {
            tipo: TipoDeTarget::Mariadb,
            container_name: Some("contenedor-de-la-base".to_owned()),
            db_user: Some("operador".to_owned()),
            db_password: Some(secreto(CONTRASENA)),
            db_name: db_name.map(ToOwned::to_owned),
            host_path: None,
            db_path: None,
        }
    }

    /// Un objetivo de PostgreSQL con todo informado, y el alcance que diga `db_name`.
    fn objetivo_postgresql(db_name: Option<&str>) -> Objetivo {
        Objetivo {
            tipo: TipoDeTarget::Postgresql,
            container_name: Some("contenedor-de-la-base".to_owned()),
            db_user: Some("operador".to_owned()),
            db_password: Some(secreto(CONTRASENA)),
            db_name: db_name.map(ToOwned::to_owned),
            host_path: None,
            db_path: None,
        }
    }

    /// Un objetivo de directorio: sin contenedor, sin credenciales y con su ruta.
    fn objetivo_directorio(host_path: Option<&str>) -> Objetivo {
        Objetivo {
            tipo: TipoDeTarget::Directory,
            container_name: None,
            db_user: None,
            db_password: None,
            db_name: None,
            host_path: host_path.map(ToOwned::to_owned),
            db_path: None,
        }
    }

    /// Un objetivo `sqlite`: contenedor, ruta del `.db` dentro de él y **nada** más.
    ///
    /// Sin usuario, sin credencial y sin nombre de base: un fichero SQLite no tiene ninguno de
    /// los tres, y ponerlos aquí —aunque `ruta` no los mirara— dejaría la prueba afirmando un
    /// comando que saliera bien con una fila que la API rechaza.
    fn objetivo_sqlite(db_path: Option<&str>) -> Objetivo {
        Objetivo {
            tipo: TipoDeTarget::Sqlite,
            container_name: Some("contenedor-de-la-base".to_owned()),
            db_user: None,
            db_password: None,
            db_name: None,
            host_path: None,
            db_path: db_path.map(ToOwned::to_owned),
        }
    }

    /// La ruta de un objetivo, exigiendo que sea **por contenedor**.
    ///
    /// El `panic` del otro desenlace es la mitad de la prueba en todos los casos de base: un
    /// objetivo de base que saliera por el sistema de ficheros no tendría comando con el que
    /// medir nada, y el fallo tiene que decir eso y no «no hay comando».
    fn por_contenedor(objetivo: &Objetivo) -> (String, Orden) {
        match ruta(raiz(), objetivo).expect("esta ruta tiene que construirse") {
            Ruta::PorContenedor {
                contenedor, orden, ..
            } => (contenedor, orden),
            Ruta::PorFichero { ruta } => panic!(
                "un objetivo de tipo `{:?}` no puede salir por el sistema de ficheros: {ruta:?}",
                objetivo.tipo
            ),
        }
    }

    // ── Sin motor de contenedores: esto corre en el CI ───────────────────────

    /// MariaDB sin `db_name` vuelca **todo el servidor**.
    ///
    /// Cubre el primer escenario del requisito del comando: lleva `--all-databases` y **no**
    /// nombra ninguna base —el comando entero está fijado, así que no hay ningún argumento
    /// suelto que pueda ser un nombre de base—.
    #[test]
    fn el_comando_de_mariadb_sin_base_nombra_todo_el_servidor() {
        let (contenedor, orden) = por_contenedor(&objetivo_mariadb(None));

        assert_eq!(contenedor, "contenedor-de-la-base");
        assert_eq!(
            orden.cmd,
            argv(&[
                "mariadb-dump",
                "--single-transaction",
                "--quick",
                "--lock-tables=false",
                "-uoperador",
                "--all-databases",
            ]),
            "el comando de un volcado global no es el del §4.A: {:?}",
            orden.cmd
        );
    }

    /// MariaDB con `db_name` vuelca **esa** base y no el servidor entero.
    ///
    /// Es la mitad que cierra el cabo suelto 3: con `--all-databases` la columna `db_name`
    /// del §3 era decorativa.
    #[test]
    fn el_comando_de_mariadb_con_base_nombra_esa_base_y_solo_esa() {
        let (_contenedor, orden) = por_contenedor(&objetivo_mariadb(Some("tienda")));

        assert_eq!(
            orden.cmd,
            argv(&[
                "mariadb-dump",
                "--single-transaction",
                "--quick",
                "--lock-tables=false",
                "-uoperador",
                "tienda",
            ]),
            "el comando no nombra la base pedida: {:?}",
            orden.cmd
        );
        assert!(
            !orden
                .cmd
                .iter()
                .any(|argumento| argumento == "--all-databases"),
            "un volcado de una sola base no puede llevarse el servidor entero: {:?}",
            orden.cmd
        );
    }

    /// PostgreSQL sin `db_name` usa `pg_dumpall`.
    #[test]
    fn el_comando_de_postgresql_sin_base_usa_pg_dumpall() {
        let (_contenedor, orden) = por_contenedor(&objetivo_postgresql(None));

        assert_eq!(
            orden.cmd,
            argv(&["pg_dumpall", "-U", "operador"]),
            "el comando de un volcado global no es `pg_dumpall`: {:?}",
            orden.cmd
        );
    }

    /// PostgreSQL con `db_name` usa `pg_dump -d` y **no** `pg_dumpall`.
    ///
    /// `pg_dumpall` no puede volcar una sola base: para el caso concreto hace falta otro
    /// binario, y es lo que fija esta prueba.
    #[test]
    fn el_comando_de_postgresql_con_base_usa_pg_dump() {
        let (_contenedor, orden) = por_contenedor(&objetivo_postgresql(Some("almacen")));

        assert_eq!(
            orden.cmd,
            argv(&["pg_dump", "-U", "operador", "-d", "almacen"]),
            "el comando no volca la base pedida: {:?}",
            orden.cmd
        );
        assert!(
            !orden.cmd.iter().any(|argumento| argumento == "pg_dumpall"),
            "un volcado de una sola base no puede llevarse el servidor entero: {:?}",
            orden.cmd
        );
    }

    /// El comando de un `sqlite` es `sqlite3 -readonly <db_path> .dump`, y **no** un `cp`.
    ///
    /// Es el escenario «la copia no es un `cp` del fichero». El `.dump` es la API de copia de
    /// SQLite: produce sentencias SQL, es consistente con la base abierta y con WAL activo, y
    /// su `stdout` es lo que viaja al repositorio. Un `cp` del `.db` —o de su `-wal`— sería una
    /// copia de bytes en un instante sin garantía, y el `.backup` escribiría un fichero en vez
    /// de hablar por la salida.
    ///
    /// El `-readonly` es obligatorio y por eso se afirma aquí: sin él `sqlite3` **crea** el
    /// fichero si la ruta no existe y `.dump` sobre una base vacía no emite nada y sale con
    /// código 0, así que una ruta mal tecleada daría una ejecución en `success` con un volcado
    /// vacío. Con `-readonly`, una ruta que no existe falla y el código de salida deja de
    /// mentir. Se afirma además el **orden** de los argumentos —la bandera primero, la ruta
    /// posicional después y el `.dump` al final—: la guarda contra banderas de más abajo solo
    /// tiene sentido si la ruta acaba ahí.
    #[test]
    fn el_comando_de_un_sqlite_es_el_dump_de_su_fichero_y_no_un_cp() {
        let (contenedor, orden) = por_contenedor(&objetivo_sqlite(Some("/var/lib/kesto/kesto.db")));

        assert_eq!(contenedor, "contenedor-de-la-base");
        assert_eq!(
            orden.cmd,
            argv(&["sqlite3", "-readonly", "/var/lib/kesto/kesto.db", ".dump"]),
            "el comando de un sqlite no es `sqlite3 -readonly <db_path> .dump`: {:?}",
            orden.cmd
        );

        assert!(
            orden.cmd.iter().any(|argumento| argumento == "-readonly"),
            "sin `-readonly` una ruta inexistente crea el fichero y el exit code miente: {:?}",
            orden.cmd
        );

        for prohibido in ["cp", "cat", "tar", ".backup"] {
            assert!(
                !orden.cmd.iter().any(|argumento| argumento == prohibido),
                "la copia de un sqlite no puede ser `{prohibido}`: el §4 pide el `.dump` por \
                 `stdout`, y {:?} no lo es",
                orden.cmd
            );
        }
    }

    /// Un `sqlite` no tiene credenciales: su entorno va **vacío**.
    ///
    /// Si el tipo arrastrara una variable de entorno, el valor viajaría al `exec` sin que nadie
    /// lo leyera —y sin que nada protegiera un secreto que el tipo no tiene—. La prueba fija
    /// que no hay ninguna.
    #[test]
    fn un_sqlite_no_lleva_entorno() {
        let (_contenedor, orden) =
            por_contenedor(&objetivo_sqlite(Some("/var/lib/kesto/kesto.db")));

        assert!(
            orden.env.is_empty(),
            "un sqlite no tiene credencial de base, así que no puede llevar entorno: {:?}",
            orden.env
        );
    }

    /// Un `sqlite` sin `db_path` —o con el campo en blanco— se rechaza nombrando el campo.
    ///
    /// Es el escenario «el `db_path` falta o está en blanco». El ausente y el que solo tiene
    /// espacios se distinguen a propósito —`CampoQueFalta` frente a `CampoEnBlanco`—, porque el
    /// motivo manda al operador a un sitio distinto en cada caso: a rellenar el formulario o a
    /// mirar una fila que dice tener una ruta que no nombra nada.
    #[test]
    fn un_sqlite_sin_db_path_utilizable_se_rechaza_nombrando_el_campo() {
        for (db_path, esperado) in [(None, None), (Some("   "), Some("en blanco"))] {
            let error = ruta(raiz(), &objetivo_sqlite(db_path))
                .expect_err("un sqlite sin una ruta utilizable no tiene comando");

            match (error, esperado) {
                (ErrorDeExtraccion::CampoQueFalta { tipo, campo }, None) => {
                    assert_eq!(
                        tipo, "sqlite",
                        "el motivo tiene que nombrar el tipo `sqlite`"
                    );
                    assert_eq!(
                        campo, "db_path",
                        "el motivo tiene que nombrar el campo `db_path`"
                    );
                }
                (ErrorDeExtraccion::CampoEnBlanco { tipo, campo }, Some(_)) => {
                    assert_eq!(tipo, "sqlite");
                    assert_eq!(campo, "db_path");
                }
                (otro, _) => panic!(
                    "el rechazo de un `db_path` que no sirve tiene que ser del campo: {otro:?}"
                ),
            }
        }
    }

    /// Un `db_path` que parece una bandera se rechaza: `sqlite3` lo leería como una opción.
    ///
    /// La ruta llega a la línea de comandos como argumento posicional **antes** del `.dump`, y
    /// `sqlite3` interpreta un argumento que empieza por `-` como una opción —`-version` no abre
    /// ningún fichero—. La guarda no recorta ni cita el valor: lo rechaza, porque una corrección
    /// silenciosa convertiría una fila mal escrita en otro comando.
    #[test]
    fn un_db_path_que_parece_bandera_se_rechaza() {
        let error = ruta(raiz(), &objetivo_sqlite(Some("--version")))
            .expect_err("un `db_path` que parece bandera no puede llegar al `exec`");

        match error {
            ErrorDeExtraccion::ValorQuePareceBandera { tipo, campo } => {
                assert_eq!(tipo, "sqlite");
                assert_eq!(campo, "db_path");
            }
            otro => panic!("el rechazo tiene que ser el de una bandera: {otro:?}"),
        }
    }

    /// Un `sqlite` sin `container_name` también se rechaza: sin contenedor no hay dónde ejecutar.
    ///
    /// La fuente vive **dentro** de un contenedor, así que el contenedor es la otra pieza que no
    /// puede faltar. Se comprueba junto al `db_path` para fijar que las dos son obligatorias y
    /// que el motivo nombra la que falta.
    #[test]
    fn un_sqlite_sin_container_name_se_rechaza_nombrando_el_campo() {
        let mut objetivo = objetivo_sqlite(Some("/var/lib/kesto/kesto.db"));
        objetivo.container_name = None;

        let error =
            ruta(raiz(), &objetivo).expect_err("un sqlite sin contenedor no tiene dónde ejecutar");

        match error {
            ErrorDeExtraccion::CampoQueFalta { tipo, campo } => {
                assert_eq!(tipo, "sqlite");
                assert_eq!(campo, "container_name");
            }
            otro => panic!("el rechazo tiene que ser el de un campo que falta: {otro:?}"),
        }
    }

    /// **La contraseña no está en el `cmd` y sí en la variable de entorno de su tipo.**
    ///
    /// Es la prueba que cierra el cabo suelto 4 del SRS: en un contenedor, la línea de
    /// comandos es pública para cualquiera que mire el listado de procesos, y el
    /// `-p<contraseña>` del §4.A dejaba la credencial justo ahí.
    #[test]
    fn la_contrasena_viaja_en_el_entorno_y_nunca_en_la_linea_de_comandos() {
        for (objetivo, variable, usuario_en_el_cmd) in [
            // El usuario se escribe como lo escribe cada cliente: pegado a la bandera en
            // MariaDB y como argumento suelto en PostgreSQL.
            (objetivo_mariadb(None), "MYSQL_PWD", "-uoperador"),
            (objetivo_postgresql(None), "PGPASSWORD", "operador"),
        ] {
            let (_contenedor, orden) = por_contenedor(&objetivo);

            assert!(
                !orden
                    .cmd
                    .iter()
                    .any(|argumento| argumento.contains(CONTRASENA)),
                "la contraseña está en la línea de comandos: {:?}",
                orden.cmd
            );
            assert!(
                orden
                    .cmd
                    .iter()
                    .any(|argumento| argumento == usuario_en_el_cmd),
                "el comando tiene que llevar el usuario: {:?}",
                orden.cmd
            );
            assert_eq!(
                orden.env,
                vec![format!("{variable}={CONTRASENA}")],
                "la contraseña no viaja en `{variable}`: {:?}",
                orden.env
            );

            // Y el `Debug` de la orden —y el de la ruta que la lleva dentro— tampoco la
            // publica: es lo que hace que un registro de depuración no sea una filtración.
            let ruta = ruta(raiz(), &objetivo).expect("la ruta ya se construyó una vez");
            assert!(
                !format!("{ruta:?}").contains(CONTRASENA),
                "el Debug de la ruta publica la contraseña: {ruta:?}"
            );
        }
    }

    /// Un target **sin** contraseña no inventa una variable de entorno.
    ///
    /// Cubre las dos formas de «sin contraseña»: la columna `NULL` —que es el `None`— y el
    /// secreto vacío, que no es lo mismo que `NULL` pero que tampoco puede convertirse en
    /// `MYSQL_PWD=` —eso sería «contraseña vacía», y el cliente fallaría por un camino que no
    /// dice nada de esto—.
    #[test]
    fn un_target_sin_contrasena_no_inventa_la_variable() {
        for contrasena in [None, Some(secreto(""))] {
            let objetivo = Objetivo {
                db_password: contrasena,
                ..objetivo_mariadb(None)
            };

            let (_contenedor, orden) = por_contenedor(&objetivo);

            assert!(
                orden.env.is_empty(),
                "un target sin contraseña no puede llevar entorno: {:?}",
                orden.env
            );
            assert_eq!(
                orden.cmd,
                argv(&[
                    "mariadb-dump",
                    "--single-transaction",
                    "--quick",
                    "--lock-tables=false",
                    "-uoperador",
                    "--all-databases",
                ]),
                "sin contraseña el comando tiene que ser el mismo: {:?}",
                orden.cmd
            );
        }
    }

    /// Un target de base **sin usuario** no se puede extraer, y el motivo nombra el campo.
    ///
    /// Un `db_user` ausente no es una configuración floja: es un comando que no se puede
    /// construir —el cliente de volcado no sabría con quién conectar— y devolver una orden a
    /// medias daría un fallo del contenedor que no diría nada de la fila del §3.
    #[test]
    fn un_target_de_base_sin_usuario_no_se_puede_extraer() {
        for tipo in [TipoDeTarget::Mariadb, TipoDeTarget::Postgresql] {
            let objetivo = Objetivo {
                db_user: None,
                ..objetivo_mariadb(None)
            };
            let objetivo = Objetivo { tipo, ..objetivo };

            let error =
                ruta(raiz(), &objetivo).expect_err("sin usuario no hay comando que construir");

            assert!(
                matches!(
                    &error,
                    ErrorDeExtraccion::CampoQueFalta {
                        campo: "db_user",
                        tipo: cual,
                    } if *cual == nombre_del_tipo(tipo)
                ),
                "el fallo no nombra el campo que falta: {error:?}"
            );
            assert!(
                error.to_string().contains("db_user"),
                "el motivo no nombra el campo: {error}"
            );
        }
    }

    /// Un target de base **sin contenedor** no se puede extraer, y el motivo lo dice.
    #[test]
    fn un_target_de_base_sin_contenedor_no_se_puede_extraer() {
        let objetivo = Objetivo {
            container_name: None,
            ..objetivo_mariadb(None)
        };

        let error =
            ruta(raiz(), &objetivo).expect_err("sin contenedor no hay dónde ejecutar la orden");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::CampoQueFalta {
                    campo: "container_name",
                    ..
                }
            ),
            "el fallo no nombra el contenedor que falta: {error:?}"
        );
        assert!(
            error.to_string().contains("container_name"),
            "el motivo no nombra el campo: {error}"
        );
    }

    /// Un campo informado **en blanco** no sirve, y el motivo lo distingue de «falta».
    ///
    /// No es lo mismo `NULL` que `' '`: el primero no está y el segundo llegaría al motor
    /// —o al sistema de ficheros— como un nombre que no nombra nada, y el fallo aparecería
    /// lejos de la fila que se editó mal.
    #[test]
    fn un_campo_informado_pero_en_blanco_no_sirve() {
        let caso = |objetivo: Objetivo, campo: &'static str| {
            let error =
                ruta(raiz(), &objetivo).expect_err("un campo en blanco no puede dar una ruta");

            assert!(
                matches!(
                    &error,
                    ErrorDeExtraccion::CampoEnBlanco { campo: cual, .. } if *cual == campo
                ),
                "un campo en blanco tiene que rechazarse nombrando el campo `{campo}`: {error:?}"
            );
        };

        caso(
            Objetivo {
                container_name: Some("   ".to_owned()),
                ..objetivo_mariadb(None)
            },
            "container_name",
        );
        caso(
            Objetivo {
                db_user: Some(String::new()),
                ..objetivo_postgresql(None)
            },
            "db_user",
        );
        caso(
            Objetivo {
                db_name: Some("  ".to_owned()),
                ..objetivo_mariadb(None)
            },
            "db_name",
        );
        caso(objetivo_directorio(Some("")), "host_path");
    }

    /// Un `db_name` **nulo** es legítimo y significa volcado global: no es un campo que falte.
    ///
    /// Es la mitad simétrica de la prueba de arriba, y la que impide «arreglar» los comandos
    /// exigiendo siempre una base: el §3 dice que `NULL` significa el servidor entero.
    #[test]
    fn un_db_name_nulo_no_es_un_campo_que_falte() {
        por_contenedor(&objetivo_mariadb(None));
        por_contenedor(&objetivo_postgresql(None));
    }

    /// Un valor que **parece una bandera** se rechaza, y el motivo nombra el campo.
    ///
    /// Es la corrección de la auditoría: no hay intérprete de por medio, así que un `db_name`
    /// como `--all-databases` se pega como argumento suelto y el cliente lo lee como una
    /// opción —el alcance que `db_name` venía a decidir se salta sin que nada lo note—. Se
    /// rechaza con un error propio, y no se cita ni se escapa: una corrección silenciosa
    /// convertiría un error de la fila en un comando distinto al que el operador cree pedir.
    #[test]
    fn un_valor_que_parece_bandera_se_rechaza() {
        let caso = |objetivo: Objetivo, campo: &'static str, valor: &str| {
            let error = ruta(raiz(), &objetivo)
                .expect_err("un valor que parece una bandera no da un comando");
            let mensaje = error.to_string();

            assert!(
                matches!(
                    &error,
                    ErrorDeExtraccion::ValorQuePareceBandera { campo: cual, .. } if *cual == campo
                ),
                "el fallo tiene que nombrar el campo `{campo}`: {error:?}"
            );
            assert!(
                mensaje.contains(campo),
                "el motivo no nombra el campo `{campo}`: {mensaje}"
            );
            // Y no publica el valor: lo que hace falta para encontrar la fila mal editada es el
            // campo, no un trozo de línea de comandos en el registro y en la base.
            assert!(
                !mensaje.contains(valor),
                "el motivo publica el valor que se rechazó: {mensaje}"
            );
        };

        caso(
            Objetivo {
                db_name: Some("--all-databases".to_owned()),
                ..objetivo_mariadb(None)
            },
            "db_name",
            "--all-databases",
        );
        caso(
            Objetivo {
                db_name: Some("-d".to_owned()),
                ..objetivo_postgresql(None)
            },
            "db_name",
            "-d",
        );
        caso(
            Objetivo {
                db_user: Some("--user".to_owned()),
                ..objetivo_mariadb(None)
            },
            "db_user",
            "--user",
        );
        caso(
            Objetivo {
                db_user: Some("-uperador".to_owned()),
                ..objetivo_postgresql(None)
            },
            "db_user",
            "-uperador",
        );
    }

    /// El `container_name` **no** pasa por la guarda de las banderas: no es un argumento.
    ///
    /// La guarda es de los campos que acaban en la línea de comandos, y el contenedor no acaba
    /// ahí: es un parámetro de la API de Docker. Rechazarlo sería inventar una restricción que
    /// el motor no tiene, y el diagnóstico de un contenedor mal escrito ya está en el motor.
    #[test]
    fn el_nombre_del_contenedor_no_pasa_por_la_guarda_de_las_banderas() {
        let objetivo = Objetivo {
            container_name: Some("-contenedor".to_owned()),
            ..objetivo_mariadb(None)
        };

        let (contenedor, _) = por_contenedor(&objetivo);

        assert_eq!(contenedor, "-contenedor");
    }

    /// Un target de `directory` sale por el sistema de ficheros y **nunca** por un contenedor.
    ///
    /// La ruta es la de `host_path`, que es la que el proceso ve —el `compose` del §8 es
    /// quien monta el directorio del host—, y no hay ningún `exec` en el camino. Cubre el
    /// requisito «un target de directorio no pasa por Docker».
    #[test]
    fn un_target_de_directorio_se_lee_del_sistema_de_ficheros() {
        let ruta_esperada = PathBuf::from("/backup_sources/var_www");

        match ruta(
            raiz(),
            &objetivo_directorio(Some("/backup_sources/var_www")),
        )
        .expect("un directorio con su ruta da una ruta")
        {
            Ruta::PorFichero { ruta } => assert_eq!(ruta, ruta_esperada),
            Ruta::PorContenedor {
                contenedor, orden, ..
            } => panic!(
                "un directorio no pasa por Docker, y salió por el contenedor `{contenedor}` con \
                 la orden {orden:?}"
            ),
        }
    }

    /// Un directorio **sin** ruta no se puede copiar, y el motivo nombra el campo.
    #[test]
    fn un_target_de_directorio_sin_ruta_no_se_puede_copiar() {
        let error = ruta(raiz(), &objetivo_directorio(None))
            .expect_err("sin ruta no hay directorio que copiar");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::CampoQueFalta {
                    campo: "host_path",
                    ..
                }
            ),
            "el fallo no nombra la ruta que falta: {error:?}"
        );
    }

    // ── El confinamiento del `host_path` (SEC-04) ────────────────────────────
    //
    // La regla entera vive en [`crate::engine::frontera`] y se prueba allí sin motor; lo que estas
    // pruebas fijan es que [`ruta`] la **aplica** en la rama de directorio, que es el único punto
    // del camino de la copia por el que se decide qué directorio se lee. «Sin leer un byte» se
    // mide aquí como que no se construye la ruta de lectura: `Ruta::PorFichero` es lo único que la
    // extracción usaría para leer, y un rechazo no lo devuelve.

    /// **Un `host_path` fuera de la raíz no da ruta de lectura**, y el motivo nombra el campo.
    ///
    /// Es el escenario «un host_path fuera de la raíz no se lee»: el motor canonicaliza la ruta y
    /// la compara contra la raíz de copias por componentes, y al no quedar bajo ella no construye
    /// la ruta por la que leería el directorio.
    #[test]
    fn un_host_path_fuera_de_la_raiz_no_da_ruta_de_lectura() {
        let raiz_de_copias = directorio_de_prueba();
        let fuera = directorio_de_prueba();

        let error = ruta(
            raiz_de_copias.ruta(),
            &objetivo_directorio(Some(texto(fuera.ruta()))),
        )
        .expect_err("un `host_path` fuera de la raíz no puede dar una ruta de lectura");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::FueraDeLaFrontera {
                    causa: FronteraError::FueraDeLaRaiz {
                        campo: Campo::HostPath
                    }
                }
            ),
            "el fallo no es el de la frontera: {error:?}"
        );
        assert!(
            error.to_string().contains("host_path"),
            "el motivo no nombra el campo: {error}"
        );
    }

    /// **Un enlace intermedio que escapa se rechaza**, aunque el texto empiece por la raíz.
    ///
    /// Es el escenario «un enlace que escapa de la raíz se rechaza»: la ruta declarada es
    /// textualmente correcta —el borde HTTP la deja pasar, porque su comprobación es de forma— y
    /// el motor la canonicaliza, ve que el enlace la lleva fuera de la raíz y no construye la ruta
    /// de lectura. Es la mitad que solo el motor puede cerrar.
    #[test]
    fn un_enlace_intermedio_que_escapa_de_la_raiz_no_da_ruta_de_lectura() {
        let raiz_de_copias = directorio_de_prueba();
        let fuera = directorio_de_prueba();
        symlink(fuera.ruta(), raiz_de_copias.ruta().join("enlace"))
            .expect("el enlace de la prueba se crea");

        let declarado = raiz_de_copias.ruta().join("enlace/fichero");

        let error = ruta(
            raiz_de_copias.ruta(),
            &objetivo_directorio(Some(texto(&declarado))),
        )
        .expect_err("un enlace que escapa de la raíz no puede dar una ruta de lectura");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::FueraDeLaFrontera {
                    causa: FronteraError::FueraDeLaRaiz {
                        campo: Campo::HostPath
                    }
                }
            ),
            "el fallo no es el de la frontera: {error:?}"
        );
    }

    /// **Un `host_path` bajo la raíz y existente se lee**, y con la ruta **declarada**.
    ///
    /// Es el contrapeso del confinamiento, y fija la invariante «comprobar con la canónica, operar
    /// con la declarada»: la comprobación resuelve los enlaces simbólicos, pero la ruta que sale
    /// para leer es la que escribió el operador —la que el `compose` del §8 monta—, no la resuelta.
    #[test]
    fn un_host_path_bajo_la_raiz_y_existente_se_lee() {
        let raiz_de_copias = directorio_de_prueba();
        let dentro = raiz_de_copias.ruta().join("var_www");
        std::fs::create_dir(&dentro).expect("el directorio de la prueba se crea");

        let leida = match ruta(
            raiz_de_copias.ruta(),
            &objetivo_directorio(Some(texto(&dentro))),
        )
        .expect("un `host_path` bajo la raíz y existente da una ruta")
        {
            Ruta::PorFichero { ruta } => ruta,
            Ruta::PorContenedor { contenedor, .. } => {
                panic!("un directorio no pasa por Docker, y salió por el contenedor `{contenedor}`")
            }
        };

        assert_eq!(
            leida, dentro,
            "el motor comprueba con la forma canónica y opera con la ruta declarada"
        );
    }

    /// **Una ruta que no existe bajo la raíz se acepta**: el directorio puede no estar montado aún.
    ///
    /// Es el escenario «composición canónica de una ruta que no existe»: la canonicalización
    /// resuelve el anteproyecto existente más profundo —la raíz— y recompone el resto tal cual, y
    /// el resultado queda bajo la raíz, así que la ruta se acepta.
    #[test]
    fn un_host_path_bajo_la_raiz_que_no_existe_se_acepta() {
        let raiz_de_copias = directorio_de_prueba();
        let declarado = raiz_de_copias.ruta().join("todavia/sin/montar");

        let leida = match ruta(
            raiz_de_copias.ruta(),
            &objetivo_directorio(Some(texto(&declarado))),
        )
        .expect("una ruta bajo la raíz que todavía no existe es admisible")
        {
            Ruta::PorFichero { ruta } => ruta,
            Ruta::PorContenedor { contenedor, .. } => {
                panic!("un directorio no pasa por Docker, y salió por el contenedor `{contenedor}`")
            }
        };

        assert_eq!(
            leida, declarado,
            "la ruta que sale para leer es la declarada, no la canónica"
        );
    }

    /// **El motivo del contenedor va en el error**, y el `404` que llega con motivo no se lee
    /// como «el contenedor no está».
    ///
    /// Es la decisión de la corrección, fijada sin motor: un fallo del transporte con algo
    /// escrito por el canal de error lleva ese algo —depurado, que es lo que entra aquí—, y un
    /// `404` **sin** nada escrito sigue siendo el contenedor ausente del `create_exec`, que es
    /// el único camino en el que el búfer puede estar vacío por construcción.
    #[test]
    fn el_motivo_del_contenedor_viaja_en_el_error_del_transporte() {
        let no_esta = || crate::docker::Error::MotorContesta {
            contenedor: "contenedor-de-la-base".to_owned(),
            status_code: 404,
            message: "no such container".to_owned(),
        };

        // Sin nada que el contenedor haya dicho: el desenlace de siempre.
        assert!(
            matches!(
                ErrorDeExtraccion::del_transporte(
                    "contenedor-de-la-base",
                    no_esta(),
                    String::new()
                ),
                ErrorDeExtraccion::ContenedorQueNoEsta { .. }
            ),
            "un 404 sin nada escrito sigue siendo el contenedor ausente"
        );

        // Con algo dicho: el motivo no se tira, y el 404 sigue dicho dentro de la causa.
        let error = ErrorDeExtraccion::del_transporte(
            "contenedor-de-la-base",
            no_esta(),
            format!("; el contenedor dijo: no puedo con {REDACTED}"),
        );
        let mensaje = error.to_string();

        assert!(
            matches!(&error, ErrorDeExtraccion::Transporte { motivo, .. } if motivo.contains(REDACTED)),
            "el motivo del contenedor se tiró por el camino: {error:?}"
        );
        assert!(
            mensaje.contains("el contenedor dijo"),
            "el motivo no llega al mensaje, que es lo que se guarda: {mensaje}"
        );
        assert!(
            mensaje.contains("404"),
            "el 404 se perdió al no reconocerse como contenedor ausente: {mensaje}"
        );
    }

    /// Un motivo **vacío** no deja un «el contenedor dijo:» colgado en el mensaje.
    ///
    /// Un motivo que no existe se leería como que el contenedor sí dijo algo, y mandaría a
    /// buscar una frase que no está en ninguna parte.
    #[test]
    fn un_motivo_vacio_no_deja_la_frase_del_contenedor_colgando() {
        let causa = crate::docker::Error::ExtraccionEstancada {
            contenedor: "contenedor-de-la-base".to_owned(),
            inactividad: INACTIVIDAD_MAXIMA,
        };

        let error =
            ErrorDeExtraccion::del_transporte("contenedor-de-la-base", causa, String::new());
        let mensaje = error.to_string();

        assert!(
            !mensaje.contains("el contenedor dijo"),
            "el mensaje dice que el contenedor habló sin que lo hiciera: {mensaje}"
        );
        assert!(
            !mensaje.ends_with(' '),
            "el mensaje deja un hueco donde iría el motivo: {mensaje:?}"
        );
    }

    /// El pegamento con la fila del §3 copia **cada campo en su sitio**.
    ///
    /// Se comprueba campo a campo y no con una igualdad de la estructura entera porque lo que
    /// hay que cazar es el cruce: `db_user` y `db_password` son los dos de tipo parecido, y
    /// una copia con los campos intercambiados daría una extracción sin credencial con un
    /// síntoma que no diría nada de aquí.
    #[test]
    fn el_objetivo_sale_de_la_fila_del_s3() {
        let fila = Target {
            id: uuid::Uuid::new_v4(),
            name: "target-de-prueba".to_owned(),
            target_type: TipoDeTarget::Postgresql,
            container_name: Some("contenedor-de-la-base".to_owned()),
            db_user: Some("operador".to_owned()),
            db_password: Some(secreto(CONTRASENA)),
            db_name: Some("almacen".to_owned()),
            host_path: Some("/backup_sources/almacen".to_owned()),
            db_path: Some("/var/lib/kesto/kesto.db".to_owned()),
            created_at: time::OffsetDateTime::now_utc(),
        };

        let objetivo = Objetivo::from(&fila);

        assert_eq!(objetivo.tipo, TipoDeTarget::Postgresql);
        assert_eq!(
            objetivo.container_name.as_deref(),
            Some("contenedor-de-la-base")
        );
        assert_eq!(objetivo.db_user.as_deref(), Some("operador"));
        assert_eq!(
            objetivo.db_password.as_ref().map(SecretString::expose),
            Some(CONTRASENA)
        );
        assert_eq!(objetivo.db_name.as_deref(), Some("almacen"));
        assert_eq!(
            objetivo.host_path.as_deref(),
            Some("/backup_sources/almacen")
        );
        assert_eq!(objetivo.db_path.as_deref(), Some("/var/lib/kesto/kesto.db"));
    }

    /// El motivo se recorta **por carácter**, y lo dice.
    ///
    /// El motivo lleva caracteres de más de un byte —los acentos de un mensaje de cliente de
    /// base— justo en el borde del límite: un corte por byte partiría el carácter y lo que
    /// quedaría no sería un texto más corto sino un texto roto. El `…` final es lo que impide
    /// que un motivo cortado se lea como el motivo entero.
    #[test]
    fn el_motivo_se_recorta_por_caracter_y_lo_dice() {
        // De dos bytes (`á`), de tres (`€`) y de cuatro (`🦀`): el borde del límite tiene que
        // caer dentro de uno de ellos para que un corte por byte se note.
        let mut motivo = "á".repeat(LIMITE_DEL_MOTIVO - 1);
        motivo.push('€');
        motivo.push_str(&"🦀".repeat(50));
        motivo.push_str(&"á".repeat(LIMITE_DEL_MOTIVO));

        let recortado = recortar(&motivo);

        assert_eq!(
            recortado.chars().count(),
            LIMITE_DEL_MOTIVO,
            "el motivo recortado no mide el límite: {} caracteres",
            recortado.chars().count()
        );
        assert!(
            recortado.ends_with('…'),
            "un motivo cortado tiene que decirlo: …{}",
            &recortado[recortado.len().saturating_sub(20)..]
        );
        assert!(
            recortado
                .chars()
                .all(|caracter| caracter != char::REPLACEMENT_CHARACTER),
            "el recorte partió un carácter por la mitad"
        );
    }

    /// Un motivo que cabe **no se toca**: ni se recorta ni se le añade nada.
    #[test]
    fn un_motivo_corto_no_se_toca() {
        let motivo = "mariadb-dump: Got error: 1045: Access denied for user 'operador'";

        assert_eq!(recortar(motivo), motivo);
    }

    /// **El límite del motivo no tiene un `off-by-one`**: el que lo mide entero cabe, y el que
    /// mide uno más se corta.
    ///
    /// Es la frontera exacta, y por eso se fijan los dos lados: el `…` se lleva un carácter del
    /// límite, así que el corte conserva `LIMITE_DEL_MOTIVO - 1` y el resultado mide el límite
    /// —ni uno más, que no cabría en el campo, ni uno menos, que tiraría texto que cabe—. Sin
    /// las dos aserciones, un `take` de más o de menos no se notaría: la prueba del borde no es
    /// la del recorte.
    #[test]
    fn el_limite_del_motivo_no_tiene_un_off_by_one() {
        let justo = "a".repeat(LIMITE_DEL_MOTIVO);

        assert_eq!(
            recortar(&justo),
            justo,
            "un motivo que mide exactamente el límite cabe entero: no se recorta ni se le añade \
             nada"
        );

        let recortado = recortar(&"a".repeat(LIMITE_DEL_MOTIVO + 1));

        assert_eq!(
            recortado,
            format!("{}…", "a".repeat(LIMITE_DEL_MOTIVO - 1)),
            "el motivo que mide uno más no se corta donde debe: conserva el límite menos el \
             sitio del `…`"
        );
        assert_eq!(
            recortado.chars().count(),
            LIMITE_DEL_MOTIVO,
            "el motivo recortado tiene que medir exactamente el límite"
        );
    }

    /// **La punta del valor más largo no sobrevive** cuando dos valores del entorno se solapan.
    ///
    /// Es la corrección de la auditoría, y el fallo era de orden: sustituyendo en el orden del
    /// entorno, `Zq7-clave` parte `Zq7-clave-de-base` y su cola queda en el motivo
    /// —`<redactado>-de-base`—, que es publicar la mitad larga de una credencial creyendo
    /// haberla quitado. Del más largo al más corto, el largo se va entero.
    #[test]
    fn dos_valores_solapados_no_dejan_la_punta_del_mas_largo() {
        let orden = Orden {
            cmd: argv(&["mariadb-dump"]),
            // El corto va **primero**, que es el orden del entorno que destapaba el fallo.
            env: argv(&["OTRA=Zq7-clave", "MYSQL_PWD=Zq7-clave-de-base"]),
        };

        let motivo =
            motivo_para_guardar("no puedo con Zq7-clave-de-base".as_bytes().to_vec(), &orden);

        assert_eq!(
            motivo,
            format!("no puedo con {REDACTED}"),
            "el motivo no quedó redactado entero: {motivo}"
        );
        assert!(
            !motivo.contains("de-base"),
            "el motivo guarda la cola del valor más largo: {motivo}"
        );
    }

    /// El motivo se acumula **acotado**, y el tope no parte nada que el recorte conserve.
    ///
    /// Sin tope, un contenedor que escriba sin parar por su canal de error deja a este vector
    /// creciendo en el proceso del motor hasta que el proceso acabe: el resto del diseño está
    /// acotado —el canal son [`CAPACIDAD_DEL_CANAL`] trozos de 8 KiB— y esto no lo estaba. Lo
    /// que se tira en el tope es lo que no cabría en el motivo, y el margen cubre el caso en
    /// que el corte caiga **en mitad** de un carácter, que es lo que la última aserción fija.
    #[test]
    fn el_motivo_se_acumula_acotado() {
        let trozo: Vec<u8> = "x".repeat(1024).into_bytes();
        let mut crudo = Vec::new();

        for _ in 0..64 {
            acumular_el_motivo(&mut crudo, &trozo);
        }

        assert!(
            crudo.len() <= TOPE_DEL_CRUDO,
            "el búfer del motivo pasó del tope: {} bytes",
            crudo.len()
        );
        assert_eq!(
            crudo.len(),
            TOPE_DEL_CRUDO,
            "el búfer no llegó al tope, así que 64 trozos de 1 KiB no bastan para llenarlo"
        );
        assert!(
            crudo.iter().all(|byte| *byte == b'x'),
            "el búfer no guarda el principio de lo que escribió el contenedor"
        );

        // Y una vez lleno no vuelve a crecer: lo que se tira es lo que no cabría en el motivo.
        acumular_el_motivo(&mut crudo, b"cola que no cabe en el motivo");
        assert_eq!(
            crudo.len(),
            TOPE_DEL_CRUDO,
            "el búfer creció después de llenarse"
        );

        // El caso del carácter partido, que es el que justifica el margen: con un carácter de
        // tres bytes, el corte del tope cae **dentro** de uno. El búfer lo lleva —son bytes—,
        // pero el recorte, que va por carácter, no llega a verlo: lo que se conserva son mil
        // caracteres buenos.
        let mut crudo = Vec::new();
        acumular_el_motivo(&mut crudo, &"€".repeat(TOPE_DEL_CRUDO).into_bytes());

        let texto = String::from_utf8_lossy(&crudo);
        assert!(
            texto.contains(char::REPLACEMENT_CHARACTER),
            "el corte del tope no partió ningún carácter, así que esta prueba no está midiendo \
             lo que dice"
        );

        let motivo = recortar(&texto);
        assert_eq!(
            motivo.chars().count(),
            LIMITE_DEL_MOTIVO,
            "el motivo recortado no mide el límite"
        );
        assert!(
            !motivo.contains(char::REPLACEMENT_CHARACTER),
            "el tope partió un carácter dentro de los que el recorte conserva: el margen de \
             `TOPE_DEL_CRUDO` no está haciendo su trabajo"
        );
    }

    /// El motivo **no** lleva la credencial: la marca sustituye a todas sus apariciones.
    ///
    /// Es el caso que el contrato exige cubrir —el contenedor que repite la contraseña en su
    /// mensaje de error—, y el campo donde acabaría se muestra en el panel y se guarda en la
    /// base: las dos son formas de publicar un secreto.
    #[test]
    fn el_motivo_no_lleva_la_credencial() {
        let orden = Orden {
            cmd: argv(&["mariadb-dump", "-uoperador", "--all-databases"]),
            env: vec![format!("MYSQL_PWD={CONTRASENA}")],
        };
        let crudo = format!(
            "mariadb-dump: Got error: 1045: Access denied for user 'operador'@'localhost' \
             (using password: YES) con la clave {CONTRASENA}, y otra vez {CONTRASENA}"
        );

        let motivo = motivo_para_guardar(crudo.into_bytes(), &orden);

        assert!(
            !motivo.contains(CONTRASENA),
            "el motivo publica la contraseña: {motivo}"
        );
        assert!(
            motivo.contains(REDACTED),
            "el motivo no dice que haya algo redactado: {motivo}"
        );
        assert_eq!(
            motivo.matches(REDACTED).count(),
            2,
            "no se sustituyeron todas las apariciones: {motivo}"
        );
    }

    /// **El recorte no deja los primeros caracteres de la credencial.**
    ///
    /// Es la prueba del **orden** de las dos operaciones, y por eso la contraseña está justo
    /// en el borde del límite: recortar antes de quitar el valor cortaría la credencial por
    /// dentro, la cadena buscada ya no aparecería entera y se guardarían sus primeros
    /// caracteres —publicar media credencial creyendo haberla quitado—. Con el orden bueno,
    /// lo único que puede quedar a medias es la marca que la sustituye.
    #[test]
    fn el_recorte_no_deja_los_primeros_caracteres_de_la_credencial() {
        let orden = Orden {
            cmd: argv(&["mariadb-dump"]),
            env: vec![format!("MYSQL_PWD={CONTRASENA}")],
        };

        // El relleno lleva la contraseña a caballo del límite: sus primeros caracteres caen
        // dentro y el resto fuera.
        let relleno = "x".repeat(LIMITE_DEL_MOTIVO - CONTRASENA.len() / 2);
        let crudo = format!("{relleno}{CONTRASENA}{}", "y".repeat(100));

        let motivo = motivo_para_guardar(crudo.into_bytes(), &orden);

        for longitud in 1..=CONTRASENA.len() {
            let prefijo = &CONTRASENA[..longitud];
            assert!(
                !motivo.contains(prefijo),
                "el motivo guarda los primeros {longitud} caracteres de la contraseña: {motivo}"
            );
        }
    }

    /// Un valor de entorno **vacío** no se convierte en una máscara ilegible.
    ///
    /// Sustituir la cadena vacía insertaría la marca entre todos los caracteres del motivo, y
    /// el operador se encontraría un error que no se puede leer. Como una contraseña vacía
    /// tampoco llega al entorno, la guarda va con la otra mitad.
    #[test]
    fn un_valor_de_entorno_vacio_no_destruye_el_motivo() {
        let orden = Orden {
            cmd: argv(&["mariadb-dump"]),
            env: argv(&["MYSQL_PWD=", "SIN_IGUAL"]),
        };

        let motivo = motivo_para_guardar(b"el motivo de siempre".to_vec(), &orden);

        assert_eq!(
            motivo, "el motivo de siempre",
            "un valor vacío —o una variable sin valor— destrozó el motivo"
        );
    }

    /// El motivo de un `stderr` que no es UTF-8 se conserva como texto **válido**.
    ///
    /// El `stderr` de un contenedor no tiene por qué ser UTF-8 —una base puede escribirlo en
    /// la codificación de su idioma—, y perder el motivo entero por un byte raro dejaría al
    /// operador sin el único texto que dice qué pasó.
    #[test]
    fn un_motivo_que_no_es_utf8_llega_igual_como_texto() {
        let orden = Orden {
            cmd: argv(&["mariadb-dump"]),
            env: Vec::new(),
        };

        let motivo = motivo_para_guardar(b"fallo: \xF1and\xFA".to_vec(), &orden);

        assert!(
            motivo.starts_with("fallo:"),
            "el motivo se perdió por un byte que no era UTF-8: {motivo}"
        );
    }

    // ── Con motor de contenedores: `cargo test -- --ignored` ─────────────────

    /// Una orden de shell: el contenedor de prueba trae `sh` de busybox.
    fn orden_de_shell(guion: &str) -> Orden {
        Orden {
            cmd: argv(&["sh", "-c", guion]),
            env: Vec::new(),
        }
    }

    /// Un túnel de prueba, con la capacidad y el plazo **de producción**.
    ///
    /// Los dos números son los que se despliegan, no unos de prueba: lo que estas pruebas
    /// fijan es que la acotación no estorba a una extracción que avanza, y para eso el valor
    /// que interesa es el de verdad.
    fn tunel_de_prueba(nombre: &str) -> TunelDelVolcado {
        tunel_del_volcado(nombre, CAPACIDAD_DEL_CANAL, INACTIVIDAD_MAXIMA)
            .expect("el nombre del volcado de prueba es válido")
    }

    /// Conduce una extracción **como lo hace el motor**: en un hilo propio con su runtime.
    ///
    /// No es una comodidad, es la forma medida del transporte: el `exec` y su drenaje tienen
    /// que compartir el runtime del hilo que los lanza, porque si ese runtime muere mientras
    /// el otro hilo drena, el drenaje falla con «A Tokio 1.x context was found, but it is
    /// being shutdown». Por eso la prueba **no** usa el runtime de `#[tokio::test]` para
    /// conducir el `exec`: usa el mismo camino que usará el motor.
    fn volcar_en_su_hilo(
        contenedor: &str,
        orden: Orden,
        productor: ProductorDelVolcado,
    ) -> std::thread::JoinHandle<Result<Resultado, ErrorDeExtraccion>> {
        volcar_en_su_hilo_con_plazo(contenedor, orden, productor, INACTIVIDAD_MAXIMA)
    }

    /// La misma conducción, con el plazo que se le pida.
    ///
    /// Existe por la prueba del estancamiento, que es la única que necesita un plazo **corto**:
    /// todas las demás fijan que el plazo de producción no estorba a una extracción que avanza,
    /// y ahí el número que interesa es el de verdad. El ayudante es el mismo y el camino es el
    /// mismo: lo único que cambia es el número.
    fn volcar_en_su_hilo_con_plazo(
        contenedor: &str,
        orden: Orden,
        productor: ProductorDelVolcado,
        inactividad_maxima: Duration,
    ) -> std::thread::JoinHandle<Result<Resultado, ErrorDeExtraccion>> {
        let socket = socket_del_motor().expect("las pruebas del motor necesitan un socket");
        let contenedor = contenedor.to_owned();

        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("el runtime del hilo debe poder construirse");

            runtime.block_on(async move {
                let cliente =
                    Cliente::conectar(&socket, TIMEOUT_DEL_MOTOR).expect("el socket existe");

                volcar(
                    &cliente,
                    &contenedor,
                    &orden,
                    None,
                    productor,
                    inactividad_maxima,
                )
                .await
            })
        })
    }

    /// La misma conducción, con un `db_path` declarado para la comprobación de forma canónica.
    ///
    /// Existe por las pruebas del `db_path` de un `sqlite`: el resto de extracciones no llevan
    /// ruta de fichero —una base de servidor no la tiene—, así que el `None` de
    /// [`volcar_en_su_hilo`] no vale aquí y el camino tiene que ser el mismo con el campo
    /// informado.
    fn volcar_en_su_hilo_con_db_path(
        contenedor: &str,
        orden: Orden,
        db_path: &str,
        productor: ProductorDelVolcado,
    ) -> std::thread::JoinHandle<Result<Resultado, ErrorDeExtraccion>> {
        let socket = socket_del_motor().expect("las pruebas del motor necesitan un socket");
        let contenedor = contenedor.to_owned();
        let db_path = db_path.to_owned();

        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("el runtime del hilo debe poder construirse");

            runtime.block_on(async move {
                let cliente =
                    Cliente::conectar(&socket, TIMEOUT_DEL_MOTOR).expect("el socket existe");

                volcar(
                    &cliente,
                    &contenedor,
                    &orden,
                    Some(&db_path),
                    productor,
                    INACTIVIDAD_MAXIMA,
                )
                .await
            })
        })
    }

    /// **La ruta entera de punta a punta**: el `exec`, sus bytes, su motivo y su señal.
    ///
    /// Un contenedor de verdad escribe el volcado por `stdout` y un motivo por `stderr` y sale
    /// con cero: lo que llega al lector tiene que ser **exactamente** el volcado —ni el motivo
    /// ni un byte de más—, la cuenta de bytes tiene que cuadrar con lo escrito, el motivo
    /// tiene que ser el que escribió el contenedor, y la entrega tiene que quedar completa.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn la_extraccion_entrega_el_volcado_entero_y_su_motivo() {
        const VOLCADO: &[u8] = b"volcado";
        const MOTIVO: &str = "motivo";

        let contenedor =
            ContenedorDePrueba::nuevo("la_extraccion_entrega_el_volcado_entero_y_su_motivo").await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-de-tienda.sql");

        let orden = orden_de_shell("printf volcado; printf motivo >&2; exit 0");
        let hilo = volcar_en_su_hilo(contenedor.nombre(), orden, productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        lector
            .read_to_end(&mut leido)
            .expect("el volcado se declaró terminado, así que la lectura no puede fallar");

        let resultado = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect("una extracción que sale con cero no es un fallo de la extracción");

        assert_eq!(resultado.codigo, 0, "el guion sale con cero");
        assert_eq!(
            leido,
            VOLCADO,
            "al lector no le llegó exactamente el volcado, sino {:?}",
            String::from_utf8_lossy(&leido)
        );
        assert_eq!(
            resultado.bytes_leidos,
            VOLCADO.len() as u64,
            "la cuenta de bytes no cuadra con lo que el comando escribió"
        );
        assert_eq!(
            resultado.motivo_del_contenedor, MOTIVO,
            "el motivo del contenedor no se recogió tal cual"
        );
        assert!(
            entrega.completa(),
            "el volcado se entregó entero y el proceso salió con cero, y la señal sigue en \
             falso: el motor daría por fallida una copia buena"
        );

        contenedor.retirar().await;
    }

    /// **Un proceso que sale con código distinto de cero no declara el final.**
    ///
    /// Es la prueba que ata la condición de éxito al éxito del proceso, y la que sostiene todo
    /// el diseño: el `Ok` del archivado no dice nada del volcado, así que la señal tiene que
    /// significar las dos cosas a la vez. Aquí el proceso sale con `3` y escribe un motivo: el
    /// resultado los trae, y la entrega queda **en falso** aunque los bytes hayan llegado al
    /// canal —el lector, que es quien marca la señal, se encuentra el cierre sin el final
    /// declarado y devuelve un error en vez de un fin de fichero—.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_proceso_que_falla_no_declara_el_final() {
        let contenedor =
            ContenedorDePrueba::nuevo("un_proceso_que_falla_no_declara_el_final").await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-que-falla.sql");

        let orden = orden_de_shell("printf algo; printf fallo-del-volcado >&2; exit 3");
        let hilo = volcar_en_su_hilo(contenedor.nombre(), orden, productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        let lectura = lector.read_to_end(&mut leido);

        let resultado = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect("un proceso que sale con 3 llegó a su término: hay hechos que contar");

        assert_eq!(
            resultado.codigo, 3,
            "el código de salida no es el del proceso"
        );
        assert_eq!(
            resultado.motivo_del_contenedor, "fallo-del-volcado",
            "el motivo que escribió el contenedor se perdió"
        );
        assert_eq!(
            leido, b"algo",
            "los bytes que el proceso escribió antes de fallar no llegaron"
        );
        assert!(
            lectura.is_err(),
            "el lector devolvió un fin de fichero limpio sobre un volcado truncado: la \
             biblioteca lo leería como «el volcado se acabó» y daría la copia por buena"
        );
        assert!(
            !entrega.completa(),
            "el proceso falló y la señal dice que el volcado se entregó entero"
        );

        contenedor.retirar().await;
    }

    /// Un volcado grande llega **entero** y la cuenta de bytes cuadra con lo escrito.
    ///
    /// Es la prueba que cubre el caso del §4.A —un volcado de verdad no es pequeño— sin
    /// necesitar una base: cuatro mebibytes que el lector tiene que recibir byte a byte,
    /// mientras la cuenta crece en el otro extremo. Un contador que sumara los bytes que no
    /// salieron, o que se perdiera trozos, no daría este número.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_volcado_grande_llega_entero_y_contado() {
        /// Bytes que escribe el comando: cuatro mebibytes.
        const BYTES_ESCRITOS: usize = 4 * 1024 * 1024;

        let contenedor =
            ContenedorDePrueba::nuevo("un_volcado_grande_llega_entero_y_contado").await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-grande.sql");

        let orden = orden_de_shell(&format!("yes a | head -c {BYTES_ESCRITOS}"));
        let hilo = volcar_en_su_hilo(contenedor.nombre(), orden, productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        lector
            .read_to_end(&mut leido)
            .expect("el volcado se declaró terminado, así que la lectura no puede fallar");

        let resultado = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect("un `stdout` grande no es un fallo de la extracción");

        assert_eq!(resultado.codigo, 0, "el comando sale con cero");
        assert_eq!(
            resultado.bytes_leidos, BYTES_ESCRITOS as u64,
            "la cuenta de bytes leídos no cuadra con lo que el comando escribió"
        );
        assert_eq!(
            leido.len(),
            BYTES_ESCRITOS,
            "los bytes que llegaron al lector no son los que se escribieron"
        );
        assert!(
            entrega.completa(),
            "el volcado llegó entero y la señal de la entrega sigue en falso"
        );

        contenedor.retirar().await;
    }

    /// Un contenedor que **repite la contraseña** al fallar no la publica en el motivo.
    ///
    /// Es el caso que el contrato exige cubrir, extremo a extremo y con un contenedor de
    /// verdad: la credencial viaja por el entorno del `exec` y el proceso la escribe en su
    /// canal de error, que es el campo que se guarda en la base y se muestra en el panel.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn el_motivo_de_un_contenedor_que_repite_la_contrasena_no_la_publica() {
        let contenedor = ContenedorDePrueba::nuevo(
            "el_motivo_de_un_contenedor_que_repite_la_contrasena_no_la_publica",
        )
        .await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega: _,
            avance: _,
        } = tunel_de_prueba("volcado-sin-credencial.sql");

        let orden = Orden {
            env: vec![format!("MYSQL_PWD={CONTRASENA}")],
            ..orden_de_shell("printf 'no puedo con %s' \"$MYSQL_PWD\" >&2; exit 1")
        };
        let hilo = volcar_en_su_hilo(contenedor.nombre(), orden, productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        let _ = lector.read_to_end(&mut leido);

        let resultado = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect("el proceso llegó a su término: hay hechos que contar");

        assert_eq!(resultado.codigo, 1, "el guion sale con uno");
        assert!(
            !resultado.motivo_del_contenedor.contains(CONTRASENA),
            "el motivo que se guardaría publica la contraseña de la base: {}",
            resultado.motivo_del_contenedor
        );
        assert!(
            resultado.motivo_del_contenedor.contains(REDACTED),
            "el motivo no dice que haya algo redactado: {}",
            resultado.motivo_del_contenedor
        );

        contenedor.retirar().await;
    }

    /// Un contenedor que no existe se reconoce **por su nombre**, no como un fallo de volcado.
    ///
    /// Cubre el escenario del contrato: el operador tiene que poder distinguir «la fila del §3
    /// nombra un contenedor que no está» de «la base rechazó las credenciales», porque los dos
    /// fallos se arreglan en sitios distintos.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_contenedor_que_no_esta_no_se_confunde_con_un_fallo_de_volcado() {
        const AUSENTE: &str = "kesto-prueba-contenedor-que-no-existe-extraccion";

        let TunelDelVolcado {
            origen: _origen,
            productor,
            entrega: _,
            avance: _,
        } = tunel_de_prueba("volcado-sin-contenedor.sql");

        let error = volcar_en_su_hilo(AUSENTE, orden_de_shell("echo nunca-llega"), productor)
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect_err("un contenedor que no existe no puede ejecutar nada");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::ContenedorQueNoEsta { contenedor, .. } if contenedor == AUSENTE
            ),
            "el contenedor ausente no se reconoció como tal: {error:?}"
        );
        assert!(
            error.to_string().contains(AUSENTE),
            "el motivo no nombra el contenedor: {error}"
        );
    }

    /// **Un fallo sin una gota de volcado no es una base vacía.**
    ///
    /// Es el caso «no hay cliente de volcado en la imagen», que es justo el que hay que
    /// distinguir de una base sin datos. Los dos dejan el volcado en cero bytes, así que la
    /// salida **no** los separa: lo que los separa es el desenlace del proceso —una base vacía
    /// sale con `0` y declara el final de su volcado; este fallo sale con un código distinto de
    /// cero y **no** lo declara—. El contenedor de prueba es un `alpine`, que no trae
    /// `mariadb-dump`, así que el comando de verdad de un volcado global no llega ni a arrancar:
    /// el proceso no escribe un volcado, el motor dice por qué, y la señal de la entrega tiene
    /// que quedarse **en falso**. Darla por buena sería dar por buena una copia vacía, que
    /// existe, ocupa sitio y no se puede restaurar.
    ///
    /// La prueba que ya había escribe bytes antes de fallar; ésta no escribe ninguno, que es la
    /// forma en que un fallo de extracción se parece a una base vacía y la razón de que el
    /// código de salida y el cierre sin final sean lo único que los distingue.
    ///
    /// # Ni la cuenta de bytes ni el canal son contrato de este módulo: son del motor
    ///
    /// Y hay dos medidos. Con **Podman** el `exec` no arranca, la salida queda **vacía**
    /// (`bytes_leidos` en cero) y el motivo —que nombra el binario— llega por el canal de
    /// **error**. Con **Docker** —el motor del job `e2e` del CI, que es el mismo que el de
    /// producción— el error del runtime OCI (`OCI runtime exec failed: … exec: "mariadb-dump":
    /// executable file not found in $PATH`, **131 bytes** contados en el runner) viaja por el
    /// canal de **salida**: suma en `bytes_leidos` y el motivo del contenedor se queda vacío.
    /// Afirmar cualquiera de las dos cosas sería afirmar el troceado del motor, así que esta
    /// prueba no las afirma; lo que afirma es lo que sí es de este módulo: que el aviso del
    /// motor está —en el motivo o en los bytes que llegaron, que es donde cada motor lo pone— y
    /// que **nombra el binario ausente**, que el lector **falla** en vez de devolver un fin de
    /// fichero limpio, y que la entrega no se declara. Un código distinto de cero ya impide que
    /// nada de lo que llegue por la salida se archive como una copia buena; lo que el motor
    /// escriba ahí no puede convertirse en un volcado entregado.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_proceso_que_falla_sin_volcado_no_es_una_base_vacia() {
        /// El binario que el `alpine` de prueba no trae, y que el aviso tiene que nombrar.
        const AUSENTE: &str = "mariadb-dump";

        let contenedor =
            ContenedorDePrueba::nuevo("un_proceso_que_falla_sin_volcado_no_es_una_base_vacia")
                .await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-sin-cliente.sql");

        // El comando de un volcado global de MariaDB, con la forma que le da `ruta`: en `alpine`
        // ese binario no está, que es exactamente lo que pasa cuando la imagen de la base no
        // trae el cliente de volcado.
        let orden = Orden {
            cmd: argv(&[AUSENTE, "--single-transaction", "--all-databases"]),
            env: Vec::new(),
        };
        let hilo = volcar_en_su_hilo(contenedor.nombre(), orden, productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        let lectura = lector.read_to_end(&mut leido);

        let resultado = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect("el proceso llegó a su término: hay hechos que contar");

        assert_ne!(
            resultado.codigo, 0,
            "el binario no está en la imagen, así que el proceso no puede salir con cero"
        );

        // El aviso del motor, donde cada motor lo ponga: el motivo del contenedor (Podman) o
        // los bytes que llegaron al lector (Docker). En los dos casos tiene que nombrar el
        // binario que falta: es la mitad que distingue este fallo de una base vacía.
        let aviso_del_motor = format!(
            "{}{}",
            resultado.motivo_del_contenedor,
            String::from_utf8_lossy(&leido)
        );
        assert!(
            aviso_del_motor.contains(AUSENTE),
            "el aviso del motor no nombra el binario ausente ({AUSENTE}): el motivo es {:?} y al \
             lector le llegaron {} bytes",
            resultado.motivo_del_contenedor,
            leido.len()
        );
        assert!(
            lectura.is_err(),
            "el lector devolvió un fin de fichero limpio sobre un volcado que nunca se escribió: \
             la biblioteca lo leería como «el volcado se acabó» y daría la copia por buena"
        );
        assert!(
            !entrega.completa(),
            "una extracción que falló sin escribir un volcado no puede darse por entregada"
        );

        contenedor.retirar().await;
    }

    /// **Una orden que se calla acaba en estancamiento, y la entrega queda en falso.**
    ///
    /// Es el otro camino que el contrato exige distinguir de una extracción que terminó sin
    /// escribir nada: la orden deja de producir salida durante más que el plazo, `volcar` lo
    /// propaga con el plazo que se le dio, y el lector del puente se encuentra el cierre
    /// **sin** la señal del final, así que el volcado no queda entregado. Sin acotar la
    /// inactividad, esto no sería un fallo con nombre: sería una ejecución en `running` para
    /// siempre, con el worker de su repositorio ocupado y todo su trabajo posterior haciendo
    /// cola detrás.
    ///
    /// Y es además la prueba, extremo a extremo, de lo que el error **lleva**: el guion escribe
    /// la credencial por su canal de error antes de callarse, así que el motivo del contenedor
    /// viaja en el error —la mitad que cerró la auditoría, porque antes se tiraba con el
    /// `return`— y viaja **sin la credencial**, que es la mitad que no se puede romper.
    #[tokio::test]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn una_orden_que_se_calla_acaba_en_estancamiento_y_sin_entrega() {
        let contenedor = ContenedorDePrueba::nuevo(
            "una_orden_que_se_calla_acaba_en_estancamiento_y_sin_entrega",
        )
        .await;
        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-estancado.sql");

        let orden = Orden {
            env: vec![format!("MYSQL_PWD={CONTRASENA}")],
            ..orden_de_shell("printf 'no puedo con %s' \"$MYSQL_PWD\" >&2; sleep 600")
        };
        let hilo =
            volcar_en_su_hilo_con_plazo(contenedor.nombre(), orden, productor, PLAZO_ESTANCADO);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        let lectura = lector.read_to_end(&mut leido);

        let error = hilo
            .join()
            .expect("el hilo que conduce el `exec` no puede entrar en pánico")
            .expect_err("una orden que se calla más que el plazo no puede darse por buena");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::Transporte {
                    causa: crate::docker::Error::ExtraccionEstancada {
                        contenedor: cual,
                        inactividad,
                    },
                    ..
                } if cual == contenedor.nombre() && *inactividad == PLAZO_ESTANCADO
            ),
            "el vencimiento no llegó como estancamiento con el plazo que se le dio: {error:?}"
        );

        // Lo que el contenedor dijo antes de callarse viaja en el error, y sin la credencial.
        let mensaje = error.to_string();
        assert!(
            mensaje.contains("no puedo con"),
            "el error se dejó lo que el contenedor alcanzó a decir por su canal de error: \
             {mensaje}"
        );
        assert!(
            !mensaje.contains(CONTRASENA),
            "el error publica la credencial de la base: {mensaje}"
        );

        assert!(
            leido.is_empty(),
            "el guion no escribe nada por su salida: {} bytes",
            leido.len()
        );
        assert!(
            lectura.is_err(),
            "el lector devolvió un fin de fichero limpio sobre un volcado que no se declaró \
             terminado"
        );
        assert!(
            !entrega.completa(),
            "el volcado no se declaró terminado y la señal dice que se entregó entero"
        );

        contenedor.retirar().await;
    }
    // ── La credencial en el registro (el requisito 7, tarea 1.37) ────────────

    /// El puente `log` → `tracing`, **el que instala el arranque y el que el arnés NO instala**.
    ///
    /// Hace falta montarlo a mano por lo que dice la nota de `src/test_support.rs`: el arnés
    /// instala su suscriptor con `set_global_default`, y el puente lo montan `init` / `try_init` de
    /// `tracing-subscriber`, que es lo que usa `src/main.rs`. Sin puente, los registros de la
    /// biblioteca del motor —los que hacen el daño: a `DEBUG`, el cuerpo serializado de la petición
    /// con el `env` del `exec` dentro— no llegan a `tracing` y una prueba que los busque **pasa sin
    /// medir nada**.
    ///
    /// Tiene dos diferencias con el puente de producción, y las dos son para medir sin tocar a
    /// nadie: solo reemite los registros del **objetivo del motor** —lo demás no lo toca, así que
    /// ninguna otra prueba del binario recibe registros que no son suyos—, y los reemite con **el
    /// objetivo que traían**, que es lo que el filtro mira para aplicar la directiva del proyecto.
    struct PuenteDelMotor;

    impl log::Log for PuenteDelMotor {
        fn enabled(&self, metadatos: &log::Metadata<'_>) -> bool {
            metadatos.target().starts_with(crate::OBJETIVO_DEL_MOTOR)
        }

        fn log(&self, registro: &log::Record<'_>) {
            if !self.enabled(registro.metadata()) {
                return;
            }

            // El registro se reemite con el objetivo **tal y como lo nombra el proyecto**, que es
            // el que la directiva del arranque silencia, y con su nivel. `tracing::event!` construye
            // un `Callsite` **estático**, así que su objetivo y su nivel tienen que ser constantes
            // y no se pueden tomar del registro: lo que el puente comprueba antes de reemitir es
            // que el registro venga del objetivo del motor, así que el nombre no se inventa. Y el
            // nivel va en un `match` por lo mismo: cada nivel es su propio `Callsite`, y de ahí
            // sale que el filtro decida al registrar el `Callsite` —donde la directiva del
            // proyecto enmudece el de `DEBUG`— y no después de construir el evento.
            match registro.level() {
                log::Level::Error => tracing::event!(
                    target: crate::OBJETIVO_DEL_MOTOR,
                    tracing::Level::ERROR,
                    "{}",
                    registro.args()
                ),
                log::Level::Warn => tracing::event!(
                    target: crate::OBJETIVO_DEL_MOTOR,
                    tracing::Level::WARN,
                    "{}",
                    registro.args()
                ),
                log::Level::Info => tracing::event!(
                    target: crate::OBJETIVO_DEL_MOTOR,
                    tracing::Level::INFO,
                    "{}",
                    registro.args()
                ),
                log::Level::Debug => tracing::event!(
                    target: crate::OBJETIVO_DEL_MOTOR,
                    tracing::Level::DEBUG,
                    "{}",
                    registro.args()
                ),
                log::Level::Trace => tracing::event!(
                    target: crate::OBJETIVO_DEL_MOTOR,
                    tracing::Level::TRACE,
                    "{}",
                    registro.args()
                ),
            }
        }

        fn flush(&self) {}
    }

    /// Lo instala **una sola vez por proceso**: `log` tiene un registrador global y admite uno.
    fn instalar_el_puente_del_motor() {
        static PUENTE: PuenteDelMotor = PuenteDelMotor;
        static INSTALADO: std::sync::OnceLock<()> = std::sync::OnceLock::new();

        INSTALADO.get_or_init(|| {
            // Si otro sitio del binario hubiera puesto un registrador de `log`, esto fallaría y el
            // puente no llevaría nada: el **control** de la prueba de abajo lo delata.
            let _ = log::set_logger(&PUENTE);
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    /// **1.37 — la credencial de la base no sale en el registro, ni al nivel más hablador.**
    ///
    /// Es el requisito «la credencial no aparece en el registro del proceso» y su escenario: el
    /// proceso con el registro a `debug`, una extracción con contraseña, y el valor **sin** aparecer
    /// en el registro. La exposición es concreta y está medida en la biblioteca: el motor de
    /// contenedores registra a `DEBUG` el cuerpo serializado de cada petición y ese cuerpo lleva el
    /// `env` del `exec` —con `MYSQL_PWD` dentro—. El valor no pasa por ningún tipo de este crate, así
    /// que no hay `Debug` propio que lo tape: lo único que corta la exposición es la **directiva de
    /// filtro** que el arranque compone, y eso es lo que se mide aquí.
    ///
    /// # Cómo se mide, y por qué no vale la versión ingenua
    ///
    /// Se montan las tres piezas y ninguna es decorativa: el puente `log` → `tracing` (que el arnés
    /// no instala), el filtro que el proceso aplica **de verdad** —el de
    /// [`crate::componer_el_filtro`], no un filtro escrito aquí— y un buffer propio, porque el
    /// suscriptor del arnés es global y `set_global_default` solo se puede usar una vez.
    ///
    /// El registro se emite con el **objetivo del motor**, que es el que la directiva del proyecto
    /// nombra, y el `env` no se escribe a mano: sale de [`entorno_del_exec`], que es quien lo
    /// construye en producción. Debajo va un **control** —el mismo texto a `warn`, un nivel que la
    /// directiva sí deja pasar—: sin él, la aserción de ausencia pasaría también si el puente no
    /// llevara nada a ninguna parte, que es justo la trampa que esta prueba existe para no cometer.
    ///
    /// # La mutación que la hace valer
    ///
    /// Quitando la directiva del motor de [`crate::componer_el_filtro`] —o subiendo el nivel de este
    /// filtro— la prueba **cae**: el registro de `DEBUG` con el `env` llega al buffer. Medido.
    #[test]
    fn la_credencial_de_la_base_no_sale_en_el_registro_ni_al_nivel_mas_hablador() {
        instalar_el_puente_del_motor();

        // El suscriptor global del arnés se instala igualmente —dejarlo sin instalar es lo que
        // envenena el interés de un callsite, ver `src/test_support.rs`—, pero el buffer que se
        // mira es el de los suscriptores scoped de abajo.
        let (_del_arnes, guardia) = capturar_log();

        // El `env` del `exec` de verdad, que es donde viaja la credencial.
        let env = entorno_del_exec(TipoDeTarget::Mariadb, Some(&secreto(CONTRASENA)));
        assert!(
            env.iter().any(|variable| variable.contains(CONTRASENA)),
            "el entorno del `exec` no lleva la contraseña, así que esta prueba no mediría nada: \
             {env:?}"
        );

        // ── 1. Con el filtro que el proceso aplica ───────────────────────────────
        let (compuesto, _aviso) = crate::componer_el_filtro("debug");
        let del_proceso = BufferDeLog::default();
        let con_la_directiva = tracing_subscriber::fmt()
            .with_env_filter(
                EnvFilter::try_new(&compuesto).expect("el filtro del proceso es válido"),
            )
            .with_ansi(false)
            .without_time()
            .with_writer(del_proceso.clone())
            .finish();

        tracing::subscriber::with_default(con_la_directiva, || {
            // Lo que la biblioteca registra a `DEBUG`: el cuerpo serializado de la petición, con
            // el `env` del `exec` dentro.
            log::debug!(
                target: crate::OBJETIVO_DEL_MOTOR,
                "serialize_payload: {{\"env\": {env:?}}}"
            );
        });

        let registro_del_proceso = del_proceso.texto();

        assert!(
            !registro_del_proceso.contains(CONTRASENA),
            "el registro del proceso publica la contraseña de la base con el nivel más hablador: \
             {registro_del_proceso}"
        );

        // ── 2. El mismo registro, con un filtro al que le falta la directiva ─────
        //
        // Es el **control positivo**, y sin él la aserción de arriba no mediría nada: si el puente
        // no llevara el registro a ninguna parte —o el buffer no lo recogiera—, la ausencia de la
        // contraseña se cumpliría igual y la prueba pasaría por vacío, que es justo la trampa que
        // esta prueba existe para no cometer. Con el filtro desnudo el mismo texto **tiene** que
        // llegar, y llega: lo único que lo paraba era la directiva. Y es, además, la mutación que
        // se hizo a mano sobre `componer_el_filtro`, aquí dentro y siempre: quitando la directiva
        // del proceso, la fase 1 cae.
        let desnudo = BufferDeLog::default();
        let sin_la_directiva = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::new("debug"))
            .with_ansi(false)
            .without_time()
            .with_writer(desnudo.clone())
            .finish();

        tracing::subscriber::with_default(sin_la_directiva, || {
            log::debug!(
                target: crate::OBJETIVO_DEL_MOTOR,
                "serialize_payload: {{\"env\": {env:?}}}"
            );
        });

        let registro_desnudo = desnudo.texto();

        drop(guardia);

        assert!(
            registro_desnudo.contains(CONTRASENA),
            "el mismo registro no llega ni con un filtro sin la directiva, así que el puente o el \
             buffer no están midiendo nada y la ausencia de arriba no significa nada: \
             {registro_desnudo}"
        );
    }

    // ── El `db_path` canónico dentro del contenedor (SEC-05) ─────────────────
    //
    // La comprobación es un `readlink -f` dentro del contenedor: lo que estas pruebas fijan es que
    // se hace **antes** de la orden del volcado y que su desenlace —coincida, difiera o no se pueda
    // comprobar— se traduce al de la extracción sin silenciarse. El instrumento es el contenedor de
    // prueba del arnés y un **testigo**: un fichero que el comando habría escrito si hubiera
    // corrido, y cuya ausencia es la prueba de que no corrió.

    /// Un guion que deja un testigo y, si corre, imprime un volcado.
    ///
    /// El testigo es lo que mide «el volcado no se ejecutó»: la orden del `sqlite3` de verdad no
    /// escribe en el sistema de ficheros del contenedor, así que la prueba le da un efecto
    /// observable que sí lo sea.
    fn orden_con_testigo(testigo: &str) -> Orden {
        orden_de_shell(&format!("touch {testigo}; printf volcado"))
    }

    /// ¿Escribió el comando su testigo? Es la sonda de «el volcado corrió o no».
    async fn corrio_el_volcado(cliente: &Cliente, contenedor: &str, testigo: &str) -> bool {
        let codigo = cliente
            .ejecutar(
                contenedor,
                &orden_de_shell(&format!("test -e {testigo}")),
                INACTIVIDAD_MAXIMA,
                |_| {},
            )
            .await
            .expect("la sonda del testigo no puede fallar por el transporte");

        codigo == 0
    }

    /// **Un `db_path` que es un enlace no se vuelca**: su forma canónica difiere de la declarada.
    ///
    /// Es el escenario «un db_path que es un enlace simbólico se rechaza»: `readlink -f` resuelve
    /// el enlace a otro fichero, la forma canónica no coincide con el declarado y el comando del
    /// volcado **no llega a ejecutarse** —lo delata el testigo, que el comando habría escrito—.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_db_path_que_no_es_su_forma_canonica_no_llega_a_volcar() {
        let cliente = cliente_del_motor().expect("hace falta un socket de Docker o Podman");
        let contenedor =
            ContenedorDePrueba::nuevo("un_db_path_que_no_es_su_forma_canonica_no_llega_a_volcar")
                .await;

        // Un `.db` real y un enlace que apunta a él: `readlink -f` del enlace da el real, que no
        // es el declarado.
        cliente
            .ejecutar(
                contenedor.nombre(),
                &orden_de_shell(
                    "mkdir -p /datos && : > /datos/base.db && ln -sf /datos/base.db /datos/enlace.db",
                ),
                INACTIVIDAD_MAXIMA,
                |_| {},
            )
            .await
            .expect("la preparación del contenedor no puede fallar por el transporte");

        /// El testigo que el comando del volcado escribiría si llegara a correr.
        const TESTIGO: &str = "/tmp/el-volcado-corrio";

        let TunelDelVolcado { productor, .. } = tunel_de_prueba("volcado-enlace.sql");

        let error = volcar_en_su_hilo_con_db_path(
            contenedor.nombre(),
            orden_con_testigo(TESTIGO),
            "/datos/enlace.db",
            productor,
        )
        .join()
        .expect("el hilo del `exec` no puede entrar en pánico")
        .expect_err("un `db_path` que no es su forma canónica no puede volcarse");

        assert!(
            matches!(
                &error,
                ErrorDeExtraccion::FueraDeLaFrontera {
                    causa: FronteraError::NoCoincideConSuFormaCanonica {
                        campo: Campo::DbPath
                    }
                }
            ),
            "el fallo no es el de la forma canónica: {error:?}"
        );
        assert!(
            error.to_string().contains("db_path"),
            "el motivo no nombra el campo: {error}"
        );
        assert!(
            !corrio_el_volcado(&cliente, contenedor.nombre(), TESTIGO).await,
            "el comando del volcado corrió pese a que el `db_path` no es su forma canónica"
        );

        contenedor.retirar().await;
    }

    /// **Un `db_path` canónico sí se vuelca**: la comprobación no estorba a una copia buena.
    ///
    /// Es el contrapeso: `readlink -f` devuelve exactamente el declarado, así que la extracción
    /// sigue su camino y el volcado llega entero.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_db_path_canonico_se_vuelca() {
        let cliente = cliente_del_motor().expect("hace falta un socket de Docker o Podman");
        let contenedor = ContenedorDePrueba::nuevo("un_db_path_canonico_se_vuelca").await;

        cliente
            .ejecutar(
                contenedor.nombre(),
                &orden_de_shell("mkdir -p /datos && : > /datos/base.db"),
                INACTIVIDAD_MAXIMA,
                |_| {},
            )
            .await
            .expect("la preparación del contenedor no puede fallar por el transporte");

        let TunelDelVolcado {
            origen,
            productor,
            entrega,
            avance: _,
        } = tunel_de_prueba("volcado-canonico.sql");

        let orden = orden_de_shell("printf volcado");
        let hilo =
            volcar_en_su_hilo_con_db_path(contenedor.nombre(), orden, "/datos/base.db", productor);

        let mut lector = lector_del_volcado(&origen);
        let mut leido = Vec::new();
        lector
            .read_to_end(&mut leido)
            .expect("el volcado se declaró terminado, así que la lectura no puede fallar");

        let resultado = hilo
            .join()
            .expect("el hilo del `exec` no puede entrar en pánico")
            .expect("un `db_path` canónico no es un fallo de la extracción");

        assert_eq!(resultado.codigo, 0, "el guion sale con cero");
        assert_eq!(leido, b"volcado", "el volcado canónico no llegó entero");
        assert!(
            entrega.completa(),
            "el volcado se entregó entero y la señal de la entrega sigue en falso"
        );

        contenedor.retirar().await;
    }

    /// (issue #284) Un contenedor destino sin `readlink` **no** debe bloquear un
    /// volcado `sqlite`: la comprobación canónica y el `.dump` corren en el auxiliar
    /// efímero (que trae `readlink` y `sqlite3`), no en el destino. El destino solo
    /// aporta el montaje implicado.
    ///
    /// Con el contrato nuevo, el motor resuelve la imagen desde
    /// `KESTO_SQLITE_IMAGE` y el montaje implicado desde los montajes del destino.
    /// Este contenedor de prueba no expone un bind mount que contenga
    /// `/datos/base.db`, así que el fallo esperado es "montaje implicado no
    /// encontrado" (camino auxiliar), nunca un `readlink` ejecutado en el destino.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requiere un motor de contenedores, y el CI no levanta ninguno: se ejecuta con cargo test -- --ignored"]
    async fn un_contenedor_destino_sin_readlink_no_bloquea_el_volcado_sqlite() {
        let cliente = cliente_del_motor().expect("hace falta un socket de Docker o Podman");
        let contenedor = ContenedorDePrueba::nuevo(
            "un_contenedor_destino_sin_readlink_no_bloquea_el_volcado_sqlite",
        )
        .await;

        // El destino pierde `readlink`: antes del #284 esto hacía fallar el volcado.
        cliente
            .ejecutar(
                contenedor.nombre(),
                &orden_de_shell(
                    "mkdir -p /datos && : > /datos/base.db && rm -f /usr/bin/readlink /bin/readlink",
                ),
                INACTIVIDAD_MAXIMA,
                |_| {},
            )
            .await
            .expect("la preparación del contenedor no puede fallar por el transporte");

        /// El testigo que el comando del volcado escribiría si llegara a correr en el destino.
        const TESTIGO: &str = "/tmp/el-volcado-corrio-sin-readlink";

        let TunelDelVolcado { productor, .. } = tunel_de_prueba("volcado-sin-readlink.sql");

        // Imagen controlada: el fallo no debe ser "imagen no configurada", sino
        // del camino auxiliar (sin montaje implicado en este contenedor de prueba).
        // SAFETY: test ignore ejecutado de forma controlada; no hay patrón de lock
        // de env en el repo.
        unsafe {
            std::env::set_var("KESTO_SQLITE_IMAGE", "docker.io/library/alpine:3.23");
        }

        let error = volcar_en_su_hilo_con_db_path(
            contenedor.nombre(),
            orden_con_testigo(TESTIGO),
            "/datos/base.db",
            productor,
        )
        .join()
        .expect("el hilo del `exec` no puede entrar en pánico")
        .expect_err(
            "sin bind mount implicado, el camino auxiliar debe fallar antes de ejecutar el volcado",
        );

        unsafe {
            std::env::remove_var("KESTO_SQLITE_IMAGE");
        }

        // El fallo ya NO puede ser "readlink ausente en el destino" (el viejo contrato).
        let mensaje = error.to_string();
        assert!(
            !matches!(
                &error,
                ErrorDeExtraccion::FormaCanonicaNoSePudoComprobar { .. }
            ),
            "el volcado sqlite no debe ejecutar readlink en el destino (debe usar auxiliar): {error:?}"
        );
        assert!(
            mensaje.contains("montaje") || mensaje.contains("auxiliar"),
            "el fallo debe venir del camino auxiliar (montaje/auxiliar), no del destino: {mensaje}"
        );
        assert!(
            !corrio_el_volcado(&cliente, contenedor.nombre(), TESTIGO).await,
            "el comando del volcado no debe correr en el contenedor destino"
        );

        contenedor.retirar().await;
    }

    // ── T-1.6: detector PostgreSQL, sin PostgreSQL y sin ficheros temporales ────

    /// Un ejecutor determinista: devuelve el esquema, la lista de tablas y los checksums
    /// dados, y opcionalmente finge que un binario no se puede arrancar.
    fn ejecutor_falso<'a>(
        esquema: &'a str,
        tablas: &'a str,
        checksums: &'a [(&'a str, &'a str)],
        falla: Option<&'a str>,
    ) -> impl Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a
    {
        move |programa, argumentos, _entorno| {
            if falla == Some(programa) {
                return Err(std::io::Error::other("binario de prueba que no arranca"));
            }
            let comando = argumentos
                .iter()
                .position(|argumento| argumento == "--command")
                .and_then(|indice| argumentos.get(indice + 1))
                .map(String::as_str);
            let stdout = if programa == "pg_dump" {
                esquema.as_bytes().to_vec()
            } else if comando == Some(CONSULTA_DE_TABLAS) {
                tablas.as_bytes().to_vec()
            } else {
                checksums
                    .iter()
                    .find(|(consulta, _)| Some(*consulta) == comando)
                    .map_or_else(Vec::new, |(_, valor)| valor.as_bytes().to_vec())
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    /// Los argumentos de conexión que se le pasan tanto a `pg_dump` como a `psql`.
    fn argumentos_del_detector() -> Vec<String> {
        ["-U", "usuario", "-d", "base"]
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect()
    }

    #[test]
    fn el_mismo_esquema_y_los_mismos_datos_dan_el_mismo_manifiesto() {
        let consulta = consulta_de_checksum("public", "t");
        let checksums = [(consulta.as_str(), "abc123")];
        let ejecutar = ejecutor_falso("CREATE TABLE t (id int);", "public|t\n", &checksums, None);
        let argumentos = argumentos_del_detector();

        let primero = calcular_manifest_con(&ejecutar, &argumentos, &[])
            .expect("el esquema y los checksums se pueden leer");
        let segundo = calcular_manifest_con(&ejecutar, &argumentos, &[])
            .expect("la segunda lectura da el mismo resultado");

        assert_eq!(
            primero.len(),
            64,
            "el manifest es un SHA-256 en hexadecimal"
        );
        assert_eq!(
            primero, segundo,
            "dos lecturas del mismo contenido tienen que dar el mismo manifest"
        );
    }

    #[test]
    fn datos_distintos_dan_un_manifiesto_distinto() {
        let consulta = consulta_de_checksum("public", "t");
        let argumentos = argumentos_del_detector();
        let primero = {
            let checksums = [(consulta.as_str(), "abc123")];
            let ejecutar =
                ejecutor_falso("CREATE TABLE t (id int);", "public|t\n", &checksums, None);
            calcular_manifest_con(&ejecutar, &argumentos, &[]).expect("primera lectura")
        };
        let segundo = {
            let checksums = [(consulta.as_str(), "def456")];
            let ejecutar =
                ejecutor_falso("CREATE TABLE t (id int);", "public|t\n", &checksums, None);
            calcular_manifest_con(&ejecutar, &argumentos, &[]).expect("segunda lectura")
        };

        assert_ne!(
            primero, segundo,
            "un cambio en los datos tiene que cambiar el manifest"
        );
    }

    #[test]
    fn un_comando_que_no_arranca_devuelve_error() {
        let consulta = consulta_de_checksum("public", "t");
        let checksums = [(consulta.as_str(), "abc123")];
        let ejecutar = ejecutor_falso(
            "CREATE TABLE t (id int);",
            "public|t\n",
            &checksums,
            Some("pg_dump"),
        );

        let error = calcular_manifest_con(&ejecutar, &argumentos_del_detector(), &[])
            .expect_err("sin esquema no hay manifest");
        assert!(
            matches!(error, ErrorDeDeteccion::Ejecucion { .. }),
            "el fallo del comando se distingue del contenido inválido: {error:?}"
        );
    }

    #[test]
    fn un_comando_que_termina_con_error_devuelve_error() {
        let ejecutar = |_programa: &str,
                        _argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            Ok(SalidaDeDeteccion {
                exito: false,
                stdout: Vec::new(),
                stderr: b"permiso denegado".to_vec(),
            })
        };

        let error = calcular_manifest_con(&ejecutar, &argumentos_del_detector(), &[])
            .expect_err("un código de salida distinto de cero no da manifest");
        assert!(
            matches!(error, ErrorDeDeteccion::Fallo { .. }),
            "el motivo del proceso se distingue de un fallo al arrancar: {error:?}"
        );
    }

    /// El detector heredá el host y el puerto del proceso y la contraseña del `exec`.
    ///
    /// Sin `PGHOST`/`PGPORT` los clientes hablarían con el PostgreSQL local y degradarían
    /// siempre: la base está en la red del contenedor, no en el host del motor.
    #[test]
    fn el_detector_toma_host_puerto_y_contrasena_de_sus_fuentes() {
        let orden = Orden {
            cmd: ["pg_dump", "-U", "usuario", "-d", "base"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: vec![format!("PGPASSWORD={CONTRASENA}")],
        };
        let conexion = [
            ("PGHOST".to_owned(), "base.red".to_owned()),
            ("PGPORT".to_owned(), "5432".to_owned()),
        ];

        let detector = PostgresChangeDetector::desde_la_orden(&orden, &conexion)
            .expect("una orden `pg_dump` con base simple da detector");
        let PostgresChangeDetector {
            argumentos,
            entorno,
        } = detector;
        assert_eq!(argumentos, ["-U", "usuario", "-d", "base"]);
        assert!(entorno.contains(&("PGHOST".to_owned(), "base.red".to_owned())));
        assert!(entorno.contains(&("PGPORT".to_owned(), "5432".to_owned())));
        assert!(entorno.contains(&("PGPASSWORD".to_owned(), CONTRASENA.to_owned())));
    }

    /// Un `-d` con forma de *conninfo* no da detector: `psql -d` desviaría la conexión
    /// con la credencial del entorno, igual que el `\connect` del volcado.
    #[test]
    fn un_nombre_de_base_con_forma_de_conninfo_no_tiene_detector() {
        for base in ["host=otro dbname=x", "postgresql://otro/x"] {
            let orden = Orden {
                cmd: vec!["pg_dump".to_owned(), "-d".to_owned(), base.to_owned()],
                env: vec![format!("PGPASSWORD={CONTRASENA}")],
            };
            assert!(
                PostgresChangeDetector::desde_la_orden(&orden, &[]).is_none(),
                "un `-d` con forma de conninfo tiene que degradar, no desviar la conexión: {base}"
            );
        }
    }

    /// El hash se calcula sobre `stdout` aunque `stderr` cierre antes.
    ///
    /// Un proceso real escribe el aviso primero y el esquema después: los dos hilos lectores
    /// llegan por el mismo canal, y distinguirlos por el orden de llegada daría por esquema
    /// un aviso de `psql`. La procedencia viaja con los bytes, y aquí se comprueba tanto la
    /// separación de flujos como el hash final.
    #[test]
    fn el_hash_viene_del_stdout_aunque_el_stderr_llegue_primero() {
        const ESQUEMA: &str = "CREATE TABLE t (id int);\n";
        const AVISO: &str = "aviso de psql\n";
        let salida = ejecutar_en_el_sistema(
            "/bin/sh",
            &[
                "-c".to_owned(),
                format!("printf '{AVISO}' >&2; printf '{ESQUEMA}'"),
            ],
            &[],
        )
        .expect("el proceso de prueba arranca y termina");
        assert_eq!(String::from_utf8_lossy(&salida.stdout), ESQUEMA);
        assert_eq!(String::from_utf8_lossy(&salida.stderr), AVISO);

        let consulta = consulta_de_checksum("public", "t");
        let checksums = [(consulta.as_str(), "abc123")];
        let argumentos = argumentos_del_detector();
        let esperado = {
            let ejecutar = ejecutor_falso(ESQUEMA, "public|t\n", &checksums, None);
            calcular_manifest_con(&ejecutar, &argumentos, &[]).expect("manifest de referencia")
        };
        let obtenido = {
            let esquema = salida.stdout.clone();
            let aviso = salida.stderr;
            let ejecutar = |programa: &str,
                            argumentos: &[String],
                            entorno: &[(String, String)]|
             -> std::io::Result<SalidaDeDeteccion> {
                if programa == "pg_dump" {
                    return Ok(SalidaDeDeteccion {
                        exito: true,
                        stdout: esquema.clone(),
                        stderr: aviso.clone(),
                    });
                }
                ejecutor_falso("", "public|t\n", &checksums, None)(programa, argumentos, entorno)
            };
            calcular_manifest_con(&ejecutar, &argumentos, &[]).expect("manifest leído")
        };
        assert_eq!(
            obtenido, esperado,
            "el manifest tiene que venir del esquema, no del aviso que llegó primero"
        );
    }

    // ── P-055.1 / T-2.1: detector MySQL/MariaDB (fase ROJA) ─────────────────

    /// Tope de `stdout` del detector MySQL que fija el contrato del plan (8 MiB).
    const TOPE_DE_SALIDA_MYSQL: usize = 8 * 1024 * 1024;

    /// Un ejecutor MySQL determinista, sin MySQL ni binarios falsos en disco.
    ///
    /// El volcado de estructura se reconoce por el nombre del cliente (`mysqldump` o
    /// `mariadb-dump`); el listado y los checksums llegan en la consulta que el detector pase al
    /// cliente (listado de tablas base / `CHECKSUM TABLE ... EXTENDED`).
    fn ejecutor_mysql_falso<'a>(
        esquema: &'a str,
        tablas: &'a [&'a str],
        checksums: &'a [(&'a str, &'a str)],
        falla: Option<&'a str>,
    ) -> impl Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a
    {
        move |programa, argumentos, _entorno| {
            if falla == Some(programa) {
                return Err(std::io::Error::other("binario de prueba que no arranca"));
            }
            let es_dump = programa.contains("dump");
            let es_listado = argumentos.iter().any(|argumento| {
                let mayusculas = argumento.to_uppercase();
                mayusculas.contains("INFORMATION_SCHEMA")
                    || (mayusculas.contains("SHOW") && mayusculas.contains("TABLES"))
            });
            let consulta_de_checksum = argumentos
                .iter()
                .find(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
                .map(String::as_str);
            let stdout = if es_dump {
                esquema.as_bytes().to_vec()
            } else if es_listado {
                tablas
                    .iter()
                    .map(|tabla| format!("base\t{tabla}\n"))
                    .collect::<String>()
                    .into_bytes()
            } else {
                consulta_de_checksum.map_or_else(Vec::new, |consulta| {
                    checksums
                        .iter()
                        .find(|(tabla, _)| consulta.contains(*tabla))
                        .map_or_else(Vec::new, |(_, valor)| valor.as_bytes().to_vec())
                })
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    /// Los argumentos de conexión que se pasan a los clientes MySQL.
    fn argumentos_del_detector_mysql() -> Vec<String> {
        ["-h", "127.0.0.1", "-u", "usuario", "base"]
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect()
    }

    /// Un detector derivado de una orden real, pero con el ejecutor inyectado: permite medir
    /// el `argv` que recibe cada binario sin necesidad de un servidor MySQL.
    fn detector_desde_la_orden_con_ejecutor<'a, F>(
        orden: &Orden,
        ejecutar: &'a F,
    ) -> MysqlChangeDetector<'a>
    where
        F: Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a,
    {
        let de_produccion = MysqlChangeDetector::desde_la_orden(orden, &[])
            .expect("una orden de una sola base tiene detector");
        MysqlChangeDetector {
            argumentos: de_produccion.argumentos,
            entorno: de_produccion.entorno,
            ejecutar: Box::new(ejecutar),
            programa_del_volcado: de_produccion.programa_del_volcado,
            programa_del_cliente: de_produccion.programa_del_cliente,
            banderas_del_volcado: de_produccion.banderas_del_volcado,
        }
    }

    /// El detector MySQL real, con el ejecutor inyectado por cada prueba.
    fn detector_mysql_de_prueba<'a, F>(
        ejecutar: &'a F,
        argumentos: &[String],
        entorno: &[(String, String)],
    ) -> Box<dyn ChangeDetector + 'a>
    where
        F: Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a,
    {
        Box::new(MysqlChangeDetector::con_ejecutor(
            ejecutar, argumentos, entorno,
        ))
    }

    /// La degradación del detector: sin manifest y con aviso, nunca un error de la copia.
    fn comprueba_la_degradacion(buffer: &BufferDeLog, manifiesto: Option<String>) {
        assert!(
            manifiesto.is_none(),
            "si el detector falla no puede haber manifest"
        );
        let registro = buffer.texto();
        assert!(
            registro.contains("WARN"),
            "el fallo del detector tiene que dejar un aviso: {registro}"
        );
        assert!(
            registro.contains("manifest"),
            "el aviso tiene que nombrar el manifest que no se ha podido calcular: {registro}"
        );
    }

    #[test]
    fn mysql_el_mismo_esquema_y_los_mismos_datos_dan_el_mismo_manifiesto() {
        let esquema = "CREATE TABLE `t` (`id` int);\n";
        let tablas = ["t"];
        let checksums = [("t", "base\tt\t111")];
        let ejecutar = ejecutor_mysql_falso(esquema, &tablas, &checksums, None);
        let argumentos = argumentos_del_detector_mysql();

        let primero = detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
            .change_manifest()
            .expect("con esquema y checksums hay manifest");
        let segundo = detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
            .change_manifest()
            .expect("la segunda lectura da el mismo manifest");

        assert_eq!(
            primero.len(),
            64,
            "el manifest es un SHA-256 en hexadecimal"
        );
        assert_eq!(
            primero, segundo,
            "dos lecturas del mismo contenido tienen que dar el mismo manifest"
        );
    }

    #[test]
    fn mysql_datos_distintos_dan_un_manifiesto_distinto() {
        let tablas = ["t"];
        let argumentos = argumentos_del_detector_mysql();
        let primero = {
            let checksums = [("`t`", "base\tt\t111")];
            let ejecutar =
                ejecutor_mysql_falso("CREATE TABLE `t` (`id` int);\n", &tablas, &checksums, None);
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("primera lectura")
        };
        let segundo = {
            let checksums = [("`t`", "base\tt\t222")];
            let ejecutar =
                ejecutor_mysql_falso("CREATE TABLE `t` (`id` int);\n", &tablas, &checksums, None);
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("segunda lectura")
        };

        assert_ne!(
            primero, segundo,
            "un cambio en los datos tiene que cambiar el manifest"
        );
    }

    #[test]
    fn mysql_esquema_distinto_da_un_manifiesto_distinto() {
        let tablas = ["t"];
        let checksums = [("t", "base\tt\t111")];
        let argumentos = argumentos_del_detector_mysql();
        let primero = {
            let ejecutar =
                ejecutor_mysql_falso("CREATE TABLE `t` (`id` int);\n", &tablas, &checksums, None);
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("primera lectura")
        };
        let segundo = {
            let ejecutar = ejecutor_mysql_falso(
                "CREATE TABLE `t` (`id` bigint);\n",
                &tablas,
                &checksums,
                None,
            );
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("segunda lectura")
        };

        assert_ne!(
            primero, segundo,
            "un cambio en la estructura tiene que cambiar el manifest aunque los datos no cambien"
        );
    }

    #[test]
    fn mysql_un_comando_que_no_arranca_devuelve_none_y_aviso() {
        let (buffer, _guardia) = capturar_log();
        let esquema = "CREATE TABLE `t` (`id` int);\n";
        let tablas = ["t"];
        let checksums = [("t", "base\tt\t111")];
        let ejecutar = ejecutor_mysql_falso(esquema, &tablas, &checksums, Some("mysqldump"));

        let manifiesto = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[])
            .change_manifest();

        comprueba_la_degradacion(&buffer, manifiesto);
    }

    #[test]
    fn mysql_un_comando_que_termina_con_error_devuelve_none_y_aviso() {
        let (buffer, _guardia) = capturar_log();
        let ejecutar = |_programa: &str,
                        _argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            Ok(SalidaDeDeteccion {
                exito: false,
                stdout: Vec::new(),
                stderr: b"permiso denegado".to_vec(),
            })
        };

        let manifiesto = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[])
            .change_manifest();

        comprueba_la_degradacion(&buffer, manifiesto);
    }

    #[test]
    fn mysql_una_salida_que_excede_el_tope_devuelve_none_y_aviso() {
        let (buffer, _guardia) = capturar_log();
        let esquema = "CREATE TABLE `t` (`id` int);\n";
        let tablas = ["t"];
        let checksums = [("t", "base\tt\t111")];
        let ejecutar_base = ejecutor_mysql_falso(esquema, &tablas, &checksums, None);
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            let salida = ejecutar_base(programa, argumentos, entorno)?;
            if programa.contains("dump") {
                return Ok(SalidaDeDeteccion {
                    stdout: vec![b'x'; TOPE_DE_SALIDA_MYSQL + 1],
                    ..salida
                });
            }
            Ok(salida)
        };

        let manifiesto = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[])
            .change_manifest();

        comprueba_la_degradacion(&buffer, manifiesto);
    }

    #[test]
    fn mysql_los_argumentos_piden_checksum_extended_y_nunca_quick() {
        let llamadas = RefCell::new(Vec::new());
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            llamadas
                .borrow_mut()
                .push((programa.to_owned(), argumentos.to_vec()));
            let stdout = if programa.contains("dump") {
                b"CREATE TABLE `t` (`id` int);\n".to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                b"base\tt\t111".to_vec()
            } else {
                b"base\tt\n".to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        };

        let argumentos = argumentos_del_detector_mysql();
        let detector = detector_mysql_de_prueba(&ejecutar, &argumentos, &[]);
        assert!(
            detector.change_manifest().is_some(),
            "con esquema y checksums el detector tiene que dar manifest"
        );
        drop(detector);

        let llamadas = llamadas.borrow();
        assert!(
            llamadas
                .iter()
                .any(|(_, args)| args.iter().any(|argumento| argumento == "--no-data")),
            "la estructura se pide con `--no-data`: {llamadas:?}"
        );
        assert!(
            llamadas
                .iter()
                .any(|(_, args)| args.iter().any(|argumento| {
                    let mayusculas = argumento.to_uppercase();
                    mayusculas.contains("CHECKSUM TABLE") && mayusculas.contains("EXTENDED")
                })),
            "los datos se checksuman con `CHECKSUM TABLE ... EXTENDED`: {llamadas:?}"
        );
        assert!(
            !llamadas.iter().any(|(_, args)| args
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("QUICK"))),
            "`QUICK` no produce un checksum estable: {llamadas:?}"
        );
    }

    /// El `stderr` de un cliente MySQL suele llegar antes que el esquema: los dos flujos se leen
    /// en hilos distintos y solo `stdout` puede entrar en el hash.
    #[test]
    fn mysql_el_hash_viene_del_stdout_aunque_el_stderr_llegue_primero() {
        const ESQUEMA: &str = "CREATE TABLE `t` (`id` int);\n";
        const AVISO: &str = "aviso de mariadb\n";
        let salida = SalidaDeDeteccion {
            exito: true,
            stdout: ESQUEMA.as_bytes().to_vec(),
            stderr: AVISO.as_bytes().to_vec(),
        };

        let tablas = ["t"];
        let checksums = [("t", "base\tt\t111")];
        let argumentos = argumentos_del_detector_mysql();
        let esperado = {
            let ejecutar = ejecutor_mysql_falso(ESQUEMA, &tablas, &checksums, None);
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("manifest de referencia")
        };
        let obtenido = {
            let esquema = salida.stdout.clone();
            let aviso = salida.stderr;
            let ejecutar_base = ejecutor_mysql_falso("", &tablas, &checksums, None);
            let ejecutar = |programa: &str,
                            argumentos: &[String],
                            entorno: &[(String, String)]|
             -> std::io::Result<SalidaDeDeteccion> {
                if programa.contains("dump") {
                    return Ok(SalidaDeDeteccion {
                        exito: true,
                        stdout: esquema.clone(),
                        stderr: aviso.clone(),
                    });
                }
                ejecutar_base(programa, argumentos, entorno)
            };
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("manifest leído")
        };

        assert_eq!(
            obtenido, esperado,
            "el manifest tiene que venir del esquema, no del aviso que llegó primero"
        );
    }

    // ── P-055 post-auditoría: contratos que faltaban ──────────────────────────

    /// Una orden MariaDB de una sola base, con la credencial solo en el entorno.
    fn orden_mysql_de_prueba() -> Orden {
        Orden {
            cmd: [
                "mariadb-dump",
                "--single-transaction",
                "--quick",
                "--lock-tables=false",
                "-uoperador",
                "tienda",
            ]
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect(),
            env: vec![format!("MYSQL_PWD={CONTRASENA}")],
        }
    }

    /// Un ejecutor que registra cada llamada y contesta con un esquema, un listado y un checksum.
    fn ejecutor_que_registra<'a>(
        llamadas: &'a RefCell<Vec<(String, Vec<String>)>>,
        esquema: &'a str,
        tablas: &'a str,
        checksum: &'a str,
    ) -> impl Fn(&str, &[String], &[(String, String)]) -> std::io::Result<SalidaDeDeteccion> + 'a
    {
        move |programa, argumentos, _entorno| {
            llamadas
                .borrow_mut()
                .push((programa.to_owned(), argumentos.to_vec()));
            let stdout = if programa.contains("dump") {
                esquema.as_bytes().to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                checksum.as_bytes().to_vec()
            } else {
                tablas.as_bytes().to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        }
    }

    #[test]
    fn mysql_el_esquema_pide_skip_dump_date() {
        const ESQUEMA: &str = "CREATE TABLE `t` (`id` int);\n";
        let llamadas = RefCell::new(Vec::new());
        let ejecutar = ejecutor_que_registra(&llamadas, ESQUEMA, "base\tt\n", "111");

        let detector = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[]);
        assert!(
            detector.change_manifest().is_some(),
            "un esquema y un checksum correctos tienen que dar manifest"
        );
        drop(detector);

        let llamadas = llamadas.borrow();
        assert!(
            llamadas.iter().any(|(programa, argumentos)| {
                programa.contains("dump")
                    && argumentos.iter().any(|argumento| argumento == "--no-data")
                    && argumentos
                        .iter()
                        .any(|argumento| argumento == "--skip-dump-date")
            }),
            "el volcado del esquema lleva --no-data y --skip-dump-date: {llamadas:?}"
        );
    }

    #[test]
    fn mysql_desde_la_orden_toma_host_y_puerto_y_no_mete_la_clave_en_argv() {
        let orden = orden_mysql_de_prueba();
        let conexion = [
            ("MYSQL_HOST".to_owned(), "maria-de-prueba".to_owned()),
            ("MYSQL_PORT".to_owned(), "3307".to_owned()),
        ];

        let detector = MysqlChangeDetector::desde_la_orden(&orden, &conexion)
            .expect("una orden de una sola base tiene detector");

        assert!(
            detector
                .argumentos
                .windows(2)
                .any(|par| par[0] == "-h" && par[1] == "maria-de-prueba"),
            "MYSQL_HOST llega como -h: {:?}",
            detector.argumentos
        );
        assert!(
            detector
                .argumentos
                .windows(2)
                .any(|par| par[0] == "-P" && par[1] == "3307"),
            "MYSQL_PORT llega como -P: {:?}",
            detector.argumentos
        );
        assert!(
            detector
                .argumentos
                .iter()
                .all(|argumento| !argumento.contains(CONTRASENA)),
            "la credencial nunca va en argv: {:?}",
            detector.argumentos
        );
        assert_eq!(
            detector.entorno,
            vec![("MYSQL_PWD".to_owned(), CONTRASENA.to_owned())],
            "la credencial va solo en el entorno de los hijos"
        );
        assert!(
            detector
                .banderas_del_volcado
                .iter()
                .any(|argumento| argumento == "--single-transaction"),
            "el detector no puede bloquear la base, pero la bandera va aparte: {:?}",
            detector.banderas_del_volcado
        );
        assert!(
            detector
                .banderas_del_volcado
                .iter()
                .any(|argumento| argumento == "--lock-tables=false"),
            "--lock-tables=false va solo con el volcado: {:?}",
            detector.banderas_del_volcado
        );
        assert!(
            detector.argumentos.iter().all(|argumento| {
                argumento != "--single-transaction" && argumento != "--lock-tables=false"
            }),
            "el argv común no puede llevar banderas que el cliente rechaza: {:?}",
            detector.argumentos
        );
        assert!(
            detector
                .argumentos
                .iter()
                .any(|argumento| argumento == "tienda"),
            "la base sigue siendo el último argumento: {:?}",
            detector.argumentos
        );
    }

    /// Las banderas anti-bloqueo son del `mariadb-dump`: el cliente `mariadb` las rechaza, así
    /// que si se filtran al listado o al checksum la dedup nunca se activa.
    #[test]
    fn mysql_las_banderas_del_volcado_solo_van_en_el_dump() {
        let llamadas = RefCell::new(Vec::new());
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            llamadas
                .borrow_mut()
                .push((programa.to_owned(), argumentos.to_vec()));
            let stdout = if programa.contains("dump") {
                b"CREATE TABLE `t` (id int);\n".to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                b"111".to_vec()
            } else {
                b"base\tt\n".to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        };

        let detector = detector_desde_la_orden_con_ejecutor(&orden_mysql_de_prueba(), &ejecutar);
        assert!(
            detector.change_manifest().is_some(),
            "el listing y el checksum tienen que funcionar con el argv del cliente"
        );
        drop(detector);

        let llamadas = llamadas.borrow();
        let volcado = llamadas
            .iter()
            .find(|(programa, _)| programa.contains("dump"))
            .expect("se invoca al volcado de estructura");
        for bandera in ["--single-transaction", "--lock-tables=false"] {
            assert!(
                volcado.1.iter().any(|argumento| argumento == bandera),
                "{bandera} va en el volcado de estructura: {:?}",
                volcado.1
            );
        }
        let clientes: Vec<_> = llamadas
            .iter()
            .filter(|(programa, _)| !programa.contains("dump"))
            .collect();
        assert_eq!(
            clientes.len(),
            2,
            "el listado y los checksums usan el cliente"
        );
        assert!(
            clientes.iter().all(|(_, argumentos)| {
                argumentos.iter().all(|argumento| {
                    argumento != "--single-transaction" && argumento != "--lock-tables=false"
                })
            }),
            "el cliente `mariadb` rechaza esas banderas: {clientes:?}"
        );
    }

    #[test]
    fn mysql_desde_la_orden_no_tiene_detector_para_un_volcado_global_ni_sin_base() {
        let global = Orden {
            cmd: ["mariadb-dump", "--all-databases"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: Vec::new(),
        };
        assert!(
            MysqlChangeDetector::desde_la_orden(&global, &[]).is_none(),
            "un volcado global no tiene una sola base que checksumar"
        );

        let sin_base = Orden {
            cmd: [
                "mariadb-dump",
                "--single-transaction",
                "--quick",
                "-uoperador",
            ]
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect(),
            env: Vec::new(),
        };
        assert!(
            MysqlChangeDetector::desde_la_orden(&sin_base, &[]).is_none(),
            "sin base no se inventa el nombre del binario como base"
        );
    }

    #[test]
    fn mysql_el_listado_exige_tablas_base_y_orden_por_nombre() {
        let llamadas = RefCell::new(Vec::new());
        let ejecutar = ejecutor_que_registra(
            &llamadas,
            "CREATE TABLE `t` (id int);\n",
            "base\tt\n",
            "111",
        );

        let detector = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[]);
        assert!(
            detector.change_manifest().is_some(),
            "el listado y el checksum son correctos"
        );
        drop(detector);

        let llamadas = llamadas.borrow();
        let consulta = llamadas
            .iter()
            .flat_map(|(_, argumentos)| argumentos)
            .find(|argumento| argumento.to_uppercase().contains("INFORMATION_SCHEMA"))
            .expect("el listado pregunta por information_schema");
        let mayusculas = consulta.to_uppercase();
        assert!(
            mayusculas.contains("INFORMATION_SCHEMA.TABLES"),
            "la consulta usa information_schema.tables: {consulta}"
        );
        assert!(
            mayusculas.contains("TABLE_TYPE = 'BASE TABLE'"),
            "una vista no puede entrar en el manifest: {consulta}"
        );
        assert!(
            mayusculas.contains("ORDER BY TABLE_NAME"),
            "el orden del listado lo fija la consulta: {consulta}"
        );
    }

    #[test]
    fn mysql_un_nombre_de_tabla_con_tabulador_degrada_antes_de_separar_campos() {
        let (buffer, _guardia) = capturar_log();
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            let stdout = if programa.contains("dump") {
                b"CREATE TABLE `t` (id int);\n".to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                b"111".to_vec()
            } else {
                b"base\tna\tme\n".to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        };

        let manifiesto = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[])
            .change_manifest();

        comprueba_la_degradacion(&buffer, manifiesto);
    }

    #[test]
    fn mysql_una_tabla_sin_checksum_degrada_a_subida_completa() {
        let (buffer, _guardia) = capturar_log();
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            let stdout = if programa.contains("dump") {
                b"CREATE TABLE `fantasma` (id int);\n".to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                Vec::new()
            } else {
                b"base\tfantasma\n".to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        };

        let manifiesto = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[])
            .change_manifest();

        comprueba_la_degradacion(&buffer, manifiesto);
    }

    #[test]
    fn mysql_el_checksum_duplica_las_comillas_invertidas_del_nombre() {
        let llamadas = RefCell::new(Vec::new());
        let ejecutar = |programa: &str,
                        argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            llamadas
                .borrow_mut()
                .push((programa.to_owned(), argumentos.to_vec()));
            let stdout = if programa.contains("dump") {
                b"CREATE TABLE `we``ird` (id int);\n".to_vec()
            } else if argumentos
                .iter()
                .any(|argumento| argumento.to_uppercase().contains("CHECKSUM TABLE"))
            {
                b"222".to_vec()
            } else {
                b"base\twe`ird\n".to_vec()
            };
            Ok(SalidaDeDeteccion {
                exito: true,
                stdout,
                stderr: Vec::new(),
            })
        };

        let detector = detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &[]);
        assert!(
            detector.change_manifest().is_some(),
            "un nombre con comillas invertidas es representable y tiene manifest"
        );
        drop(detector);

        let llamadas = llamadas.borrow();
        assert!(
            llamadas.iter().any(|(_, argumentos)| {
                argumentos
                    .iter()
                    .any(|argumento| argumento == "CHECKSUM TABLE `base`.`we``ird` EXTENDED;")
            }),
            "la comilla invertida del nombre se duplica en el identificador: {llamadas:?}"
        );
    }

    #[test]
    fn mysql_el_orden_en_que_llegan_las_tablas_no_cambia_el_manifiesto() {
        let argumentos = argumentos_del_detector_mysql();
        let checksums = [("a", "111"), ("z", "222")];
        let primero = {
            let ejecutar = ejecutor_mysql_falso(
                "CREATE TABLE `a` (id int);\n",
                &["a", "z"],
                &checksums,
                None,
            );
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("primera lectura")
        };
        let segundo = {
            let ejecutar = ejecutor_mysql_falso(
                "CREATE TABLE `a` (id int);\n",
                &["z", "a"],
                &checksums,
                None,
            );
            detector_mysql_de_prueba(&ejecutar, &argumentos, &[])
                .change_manifest()
                .expect("segunda lectura")
        };

        assert_eq!(
            primero, segundo,
            "Aunque el listado de tablas base cambie de orden, el manifest se calcula sobre tablas ordenadas"
        );
    }

    #[test]
    fn mysql_la_credencial_del_stderr_no_llega_al_registro() {
        let (buffer, _guardia) = capturar_log();
        let mensaje = format!("acceso denegado para MYSQL_PWD={CONTRASENA}");
        let ejecutar = |_programa: &str,
                        _argumentos: &[String],
                        _entorno: &[(String, String)]|
         -> std::io::Result<SalidaDeDeteccion> {
            Ok(SalidaDeDeteccion {
                exito: false,
                stdout: Vec::new(),
                stderr: mensaje.as_bytes().to_vec(),
            })
        };
        let entorno = [("MYSQL_PWD".to_owned(), CONTRASENA.to_owned())];

        let manifiesto =
            detector_mysql_de_prueba(&ejecutar, &argumentos_del_detector_mysql(), &entorno)
                .change_manifest();

        assert!(manifiesto.is_none(), "el fallo degrada sin abortar");
        let registro = buffer.texto();
        assert!(
            !registro.contains(CONTRASENA),
            "la credencial del stderr no puede llegar al registro: {registro}"
        );
        assert!(
            registro.contains("acceso denegado"),
            "el motivo legible se conserva: {registro}"
        );
        assert!(
            registro.contains(REDACTED),
            "el secreto se sustituye por la marca: {registro}"
        );
    }
}
