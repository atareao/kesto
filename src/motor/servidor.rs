//! Servidor IPC del proceso privilegiado.
//!
//! Solo este módulo abre el socket del daemon de contenedores. La API entrega
//! órdenes por el canal tipado y nunca ve un cliente HTTP ni una credencial.

use std::collections::HashMap;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use bollard::container::LogOutput;
use bollard::container::{
    Config as ContainerConfig, CreateContainerOptions, InspectContainerOptions,
    ListContainersOptions, RemoveContainerOptions, StartContainerOptions,
};
use bollard::exec::{CreateExecOptions, StartExecOptions, StartExecResults};
use bollard::models::HostConfig;
use futures_util::StreamExt;
use thiserror::Error;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::Instant;
use tracing::error as tracing_error;

use crate::ipc::{
    CanalIpc, ClaseFallo, ContenedorIpc, Error as ErrorIpc, RespuestaMotor, SolicitudMotor,
    escribir, recibir_solicitud,
};
use crate::motor::config::AjustesMotor;

/// Plazo de conexión con el daemon, en segundos.
const SEGUNDOS_DE_CONEXION: u64 = 30;
/// Plazo para recibir el mensaje siguiente de un par IPC.
const TIEMPO_DE_LECTURA: Duration = Duration::from_secs(30);
/// Tope de conexiones IPC atendidas a la vez.
const MAX_CONEXIONES: usize = 32;

/// Fallos del servidor IPC.
#[derive(Debug, Error)]
pub enum Error {
    /// Fallo del canal IPC.
    #[error(transparent)]
    Ipc(#[from] ErrorIpc),
    /// Fallo de entrada/salida del socket IPC.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// Fallo traducido del transporte de Kesto.
    #[error(transparent)]
    Docker(#[from] crate::docker::Error),
    /// El par IPC tardó demasiado en enviar una solicitud.
    #[error("tiempo de lectura IPC agotado")]
    TiempoDeLectura,
    /// El canal de solicitudes se cerró antes de terminar.
    #[error("el canal IPC se cerró antes de terminar")]
    CanalCerrado,
}

/// Aborta al lector y al vigilante cuando la conexión termina, también por `?`.
struct AbortarTareas(tokio::task::JoinHandle<()>, tokio::task::JoinHandle<()>);

impl Drop for AbortarTareas {
    fn drop(&mut self) {
        self.0.abort();
        self.1.abort();
    }
}

/// Estado del `exec` que se está conductiendo en una conexión.
struct ExecEnCurso {
    /// Identificador dado por el daemon.
    id: String,
    /// Contenedor en el que se ejecuta.
    contenedor: String,
    /// Si la orden recibe el volcado por `stdin`.
    con_entrada: bool,
    /// Entrada abierta del `exec`, hasta que llegue el fin del volcado.
    entrada: Option<Pin<Box<dyn AsyncWrite + Send + Unpin>>>,
}

/// Escucha en el socket IPC y atiende a un par por conexión.
///
/// # Errors
///
/// Falla si no se puede crear el socket o aceptar una conexión; un cliente
/// individual que falle se descarta sin tumbar el servidor.
pub async fn servir(ajustes: AjustesMotor) -> Result<(), Error> {
    let ruta = ajustes.socket_ipc.clone();
    preparar_ruta(&ruta)?;

    // Enlazar antes de hablar con el daemon deja el socket observable desde el
    // primer instante: un arranque que falla al conectar no deja al cliente
    // esperando sobre un fichero que nunca se creó. Si la conexión falla, se
    // retira el enlace para no dejar un socket colgante.
    let listener = UnixListener::bind(&ruta)?;
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o660))?;

    let cliente = crate::docker::Cliente::conectar(
        &ajustes.docker_host,
        std::time::Duration::from_secs(SEGUNDOS_DE_CONEXION),
    );
    let cliente = match cliente {
        Ok(cliente) => cliente,
        Err(error) => {
            drop(listener);
            let _ = std::fs::remove_file(&ruta);
            return Err(Error::Docker(error));
        }
    };
    let docker = Arc::new(cliente.docker().clone());

    let conexiones = Arc::new(Semaphore::new(MAX_CONEXIONES));
    let raiz = Arc::new(ajustes.raiz_de_copias.clone());
    let stop_permitidos = ajustes.stop_containers.clone();

    loop {
        let (stream, _) = listener.accept().await?;
        // El socket solo lo puede abrir el UID de la API; una credencial que
        // no se puede leer no se admite, igual que un UID distinto.
        let admitido = stream
            .peer_cred()
            .map(|credenciales| credenciales.uid() == ajustes.uid_api)
            .unwrap_or(false);
        if !admitido {
            tracing::warn!("conexión IPC rechazada: el par no es el UID de la API");
            drop(stream);
            continue;
        }

        // El cupo se toma **después** de identificar al par: un extraño no
        // puede agotar las plazas de los clientes legítimos.
        let Ok(permit) = Arc::clone(&conexiones).try_acquire_owned() else {
            tracing::warn!("conexión IPC rechazada: demasiadas conexiones");
            drop(stream);
            continue;
        };

        let docker = Arc::clone(&docker);
        let raiz = Arc::clone(&raiz);
        let permitidas = stop_permitidos.clone();
        tokio::spawn(async move {
            let _permit: OwnedSemaphorePermit = permit;
            if let Err(error) = atender(stream, docker, &raiz, &permitidas).await {
                tracing::warn!(%error, "conexión IPC cerrada con error");
            }
        });
    }
}

/// Deja el directorio listo y retira un socket colgante de otra ejecución.
fn preparar_ruta(ruta: &Path) -> Result<(), Error> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    if ruta.exists() {
        std::fs::remove_file(ruta)?;
    }
    Ok(())
}

/// Vigila la conexión sin cancelar la lectura: `en_curso` y el contador de solicitudes
/// se reinician con cada mensaje completo, y el plazo corre solo en huecos verdaderos.
/// `en_curso` también permanece activo mientras un `exec` produce trozos, aunque la
/// salida calle: un `exec` silencioso no es inactividad del par IPC.
async fn vigilar_inactividad(
    en_curso: Arc<AtomicBool>,
    recibidas: Arc<AtomicU64>,
    emisor: mpsc::Sender<Result<SolicitudMotor, Error>>,
    inactividad: Duration,
) {
    let paso = inactividad
        .min(Duration::from_millis(100))
        .max(Duration::from_millis(1));
    let mut vistas = recibidas.load(Ordering::Acquire);
    let mut ultimo_avance = Instant::now();
    loop {
        tokio::time::sleep(paso).await;
        let actuales = recibidas.load(Ordering::Acquire);
        if actuales != vistas || en_curso.load(Ordering::Acquire) {
            vistas = actuales;
            ultimo_avance = Instant::now();
            continue;
        }
        if ultimo_avance.elapsed() < inactividad {
            continue;
        }
        // El lector marca `en_curso` con `Release` antes de incrementar `recibidas` y
        // antes de encolar. Releer ambos justo antes de enviar evita declarar inactiva
        // una conexión que acaba de encolar una solicitud mientras decidíamos el plazo.
        let actuales = recibidas.load(Ordering::Acquire);
        if actuales != vistas || en_curso.load(Ordering::Acquire) {
            vistas = actuales;
            ultimo_avance = Instant::now();
            continue;
        }
        // El error entra en el mismo canal que las solicitudes: el bucle principal
        // sale por `??` y el guard aborta al lector, sin cancelar un `read_exact`.
        let _ = emisor.send(Err(Error::TiempoDeLectura)).await;
        return;
    }
}

/// Atiende una conexión completa con el plazo de inactividad del contrato.
async fn atender(
    stream: UnixStream,
    docker: Arc<bollard::Docker>,
    raiz: &Path,
    stop_permitidos: &[String],
) -> Result<(), Error> {
    atender_con_plazo(stream, docker, raiz, stop_permitidos, TIEMPO_DE_LECTURA).await
}

/// Atiende una conexión completa, cerrándola solo tras `inactividad` sin tráfico.
///
/// La lectura corre en una tarea propia y nunca se cancela por un `timeout`: `read_exact` no es
/// cancel-safe y un mensaje a medias desincronizaría el canal. El vigilante comprueba periódicamente
/// si hay una solicitud o un `exec` en curso y cuántas se han recibido; solo cuando no hay operación
/// pendiente y no llega nada nuevo entrega `TiempoDeLectura` por el canal de solicitudes. El bucle
/// principal sale por `??` y el guard aborta al lector: no hace falta señal, porque abortar una
/// conexión que ya se cierra no desincroniza nada. Lo que se selecciona en el bucle principal son
/// dos *receptores* —solicitudes ya completas y eventos del `exec`—, no lecturas.
async fn atender_con_plazo(
    stream: UnixStream,
    docker: Arc<bollard::Docker>,
    raiz: &Path,
    stop_permitidos: &[String],
    inactividad: Duration,
) -> Result<(), Error> {
    let (lectura, mut escritura) = tokio::io::split(stream);
    let (emisor_solicitudes, mut solicitudes) = mpsc::channel::<Result<SolicitudMotor, Error>>(16);
    let en_curso = Arc::new(AtomicBool::new(false));
    let recibidas = Arc::new(AtomicU64::new(0));

    let emisor_del_lector = emisor_solicitudes.clone();
    let lector = tokio::spawn({
        let en_curso = Arc::clone(&en_curso);
        let recibidas = Arc::clone(&recibidas);
        async move {
            let mut lectura = lectura;
            loop {
                let solicitud = match recibir_solicitud(&mut lectura).await {
                    Ok(solicitud) => Ok(solicitud),
                    Err(error) => Err(Error::Ipc(error)),
                };
                if solicitud.is_ok() {
                    // Se marca aquí, antes de encolar, para que el vigilante no vea un hueco
                    // entre la lectura completa y el inicio del manejo de la solicitud. El
                    // orden importa: `Release` en `en_curso` precede al contador y al `send`.
                    en_curso.store(true, Ordering::Release);
                    recibidas.fetch_add(1, Ordering::AcqRel);
                }
                let termino = solicitud.is_err();
                if emisor_del_lector.send(solicitud).await.is_err() || termino {
                    break;
                }
            }
        }
    });

    let vigilante = tokio::spawn(vigilar_inactividad(
        Arc::clone(&en_curso),
        Arc::clone(&recibidas),
        emisor_solicitudes.clone(),
        inactividad,
    ));
    let _tareas = AbortarTareas(lector, vigilante);

    let (emisor, mut eventos) = mpsc::channel::<RespuestaMotor>(64);
    let mut actual: Option<ExecEnCurso> = None;
    loop {
        tokio::select! {
            solicitud = solicitudes.recv() => {
                let solicitud = solicitud.ok_or(Error::CanalCerrado)??;
                let (resultado, termino) = match solicitud {
                    SolicitudMotor::Comprobar => {
                        (responder(&mut escritura, &RespuestaMotor::Aceptado).await, true)
                    }
                    SolicitudMotor::CrearContenedor { nombre, imagen, etiquetas } => {
                        let resultado = crear_contenedor(&docker, &nombre, &imagen, &etiquetas).await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::IniciarContenedor { nombre } => {
                        let resultado = iniciar_contenedor(&docker, &nombre).await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::DetenerContenedor {
                        nombre,
                        target,
                        por_tarea,
                    } => {
                        let excluido = crate::ipc::INFRAESTRUCTURA
                            .iter()
                            .any(|infra| *infra == nombre)
                            || target.as_deref() == Some(nombre.as_str());
                        let resultado = if excluido {
                            fallo(
                                ClaseFallo::Protocolo,
                                "el contenedor no se puede detener: es el target o la infraestructura",
                                None,
                            )
                        } else if por_tarea
                            || stop_permitidos.iter().any(|permitido| permitido == &nombre)
                            || target.is_some()
                        {
                            detener_contenedor(&docker, &nombre).await
                        } else {
                            fallo(
                                ClaseFallo::Protocolo,
                                "el contenedor no está en la lista autorizada para detener",
                                None,
                            )
                        };
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::ListarContenedores => {
                        let resultado = listar_contenedores(&docker).await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::CrearAuxiliarSqlite {
                        contenedor_destino,
                        db_path,
                        solo_lectura,
                    } => {
                        let resultado = crear_auxiliar_sqlite(
                            &docker,
                            &contenedor_destino,
                            &db_path,
                            solo_lectura,
                        )
                        .await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::BorrarAuxiliar { nombre } => {
                        let resultado = borrar_auxiliar(&docker, &nombre).await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::CrearExec { contenedor, orden, con_entrada } => {
                        let resultado = crear_exec(&docker, &contenedor, &orden, con_entrada, raiz).await;
                        if let RespuestaMotor::ExecCreado { ref id } = resultado {
                            actual = Some(ExecEnCurso {
                                id: id.clone(),
                                contenedor: contenedor.clone(),
                                con_entrada,
                                entrada: None,
                            });
                        }
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::InspeccionarExec { id } => {
                        let resultado = inspeccionar_exec(&docker, &id).await;
                        (responder(&mut escritura, &resultado).await, true)
                    }
                    SolicitudMotor::IniciarExec { id: _, entrada } => {
                        let respuesta = match actual.as_mut() {
                            Some(estado) => iniciar_exec(
                                &docker, estado, &emisor, entrada,
                            ).await,
                            None => Some(fallo(
                                ClaseFallo::Protocolo,
                                "no hay ningún exec creado",
                                None,
                            )),
                        };
                        match respuesta {
                            Some(respuesta) => {
                                (responder(&mut escritura, &respuesta).await, true)
                            }
                            // El `exec` sigue vivo y `drenar` emitirá trozos después:
                            // este hueco no es inactividad aunque no haya salida.
                            None => (Ok(()), false),
                        }
                    }
                };
                if termino {
                    en_curso.store(false, Ordering::Release);
                }
                resultado?;
            }
            evento = eventos.recv() => {
                match evento {
                    Some(respuesta) => {
                        let finalizo = matches!(
                            respuesta,
                            RespuestaMotor::Terminado { .. } | RespuestaMotor::Fallo { .. }
                        );
                        if finalizo {
                            en_curso.store(false, Ordering::Release);
                        }
                        responder(&mut escritura, &respuesta).await?;
                        if finalizo {
                            break Ok(());
                        }
                    }
                    None => {
                        en_curso.store(false, Ordering::Release);
                        break Ok(());
                    }
                }
            }
        }
    }
}

/// Escribe una respuesta con el framing del contrato.
async fn responder<W>(escritura: &mut W, respuesta: &RespuestaMotor) -> Result<(), Error>
where
    W: AsyncWrite + Unpin,
{
    let cuerpo =
        serde_json::to_vec(respuesta).map_err(|causa| ErrorIpc::MensajeInvalido { causa })?;
    escribir(escritura, &cuerpo).await?;
    Ok(())
}

/// Crea un contenedor. No es una operación que la API use hoy, pero forma
/// parte de la lista blanca del canal.
async fn crear_contenedor(
    docker: &bollard::Docker,
    nombre: &str,
    imagen: &str,
    etiquetas: &[(String, String)],
) -> RespuestaMotor {
    let configuracion = ContainerConfig {
        image: Some(imagen.to_owned()),
        labels: Some(
            etiquetas
                .iter()
                .map(|(clave, valor)| (clave.clone(), valor.clone()))
                .collect::<HashMap<_, _>>(),
        ),
        ..Default::default()
    };
    match docker
        .create_container(
            Some(CreateContainerOptions {
                name: nombre.to_owned(),
                platform: None,
            }),
            configuracion,
        )
        .await
    {
        Ok(_) => RespuestaMotor::Aceptado,
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(nombre, causa)),
    }
}

async fn iniciar_contenedor(docker: &bollard::Docker, nombre: &str) -> RespuestaMotor {
    match docker
        .start_container(nombre, None::<StartContainerOptions<String>>)
        .await
    {
        Ok(()) => RespuestaMotor::Aceptado,
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(nombre, causa)),
    }
}

/// Devuelve el catálogo completo del daemon —también los detenidos— al proceso de la API.
async fn listar_contenedores(docker: &bollard::Docker) -> RespuestaMotor {
    let opciones = ListContainersOptions::<String> {
        all: true,
        ..Default::default()
    };
    match docker.list_containers(Some(opciones)).await {
        Ok(resumenes) => {
            let contenedores = resumenes
                .into_iter()
                .map(|resumen| ContenedorIpc {
                    nombre: resumen
                        .names
                        .and_then(|nombres| nombres.into_iter().next())
                        .unwrap_or_default()
                        .trim_start_matches('/')
                        .to_owned(),
                    estado: resumen.state.unwrap_or_default().to_lowercase(),
                    etiquetas: resumen
                        .labels
                        .unwrap_or_default()
                        .into_iter()
                        .collect::<Vec<_>>(),
                })
                .collect();
            RespuestaMotor::Catalogo { contenedores }
        }
        Err(causa) => fallo_de_docker(crate::docker::Error::del_socket("daemon", causa)),
    }
}

async fn detener_contenedor(docker: &bollard::Docker, nombre: &str) -> RespuestaMotor {
    match docker.stop_container(nombre, None).await {
        Ok(()) => RespuestaMotor::Aceptado,
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(nombre, causa)),
    }
}

async fn crear_auxiliar_sqlite(
    docker: &bollard::Docker,
    contenedor_destino: &str,
    db_path: &str,
    solo_lectura: bool,
) -> RespuestaMotor {
    // La imagen se valida aquí, en el proceso privilegiado: la API no la controla.
    let imagen = match crate::docker::imagen_sqlite_validada(
        std::env::var(crate::docker::ENV_KESTO_SQLITE_IMAGE)
            .ok()
            .as_deref(),
    ) {
        Ok(imagen) => imagen,
        Err(error) => return fallo_de_docker(error),
    };

    let inspeccion = match docker
        .inspect_container(contenedor_destino, None::<InspectContainerOptions>)
        .await
    {
        Ok(inspeccion) => inspeccion,
        Err(causa) => {
            return fallo_de_docker(crate::docker::Error::del_contenedor(
                contenedor_destino,
                causa,
            ));
        }
    };

    let montajes: Vec<crate::docker::MontajeAuxiliar> = inspeccion
        .mounts
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| {
            let origen = m.source?;
            let destino = m.destination?;
            Some(crate::docker::MontajeAuxiliar { origen, destino })
        })
        .collect();

    let montaje = match crate::docker::seleccionar_montaje_implicado(&montajes, db_path) {
        Some(montaje) => montaje.clone(),
        None => {
            return fallo_de_docker(crate::docker::Error::MontajeImplicadoNoEncontrado {
                contenedor: contenedor_destino.to_owned(),
            });
        }
    };

    let nombre = format!("kesto-aux-sqlite-{}", uuid::Uuid::new_v4());
    let config = match crate::docker::construir_config_auxiliar_sqlite(
        &nombre,
        &imagen,
        montaje,
        solo_lectura,
        contenedor_destino,
    ) {
        Ok(config) => config,
        Err(error) => return fallo_de_docker(error),
    };

    let modo = if config.solo_lectura { "ro" } else { "rw" };
    let bind = format!(
        "{}:{}:{}",
        config.montaje.origen, config.montaje.destino, modo
    );
    let configuracion = ContainerConfig {
        image: Some(config.imagen.clone()),
        cmd: Some(config.cmd.clone()),
        env: Some(Vec::new()),
        labels: Some(config.etiquetas.iter().cloned().collect()),
        host_config: Some(HostConfig {
            binds: Some(vec![bind]),
            // Red deshabilitada siempre: el auxiliar no habla con nadie.
            network_mode: Some("none".to_owned()),
            auto_remove: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };
    if let Err(causa) = docker
        .create_container(
            Some(CreateContainerOptions {
                name: config.nombre.clone(),
                platform: None,
            }),
            configuracion,
        )
        .await
    {
        return fallo_de_docker(crate::docker::Error::del_contenedor(&config.nombre, causa));
    }
    if let Err(causa) = docker
        .start_container(&config.nombre, None::<StartContainerOptions<String>>)
        .await
    {
        // Best-effort: no dejar un auxiliar creado pero sin arrancar.
        let opciones = RemoveContainerOptions {
            force: true,
            ..Default::default()
        };
        let _ = docker
            .remove_container(&config.nombre, Some(opciones))
            .await;
        return fallo_de_docker(crate::docker::Error::del_contenedor(&config.nombre, causa));
    }

    RespuestaMotor::AuxiliarCreado {
        nombre: config.nombre,
    }
}

async fn borrar_auxiliar(docker: &bollard::Docker, nombre: &str) -> RespuestaMotor {
    // Solo se borran auxiliares legítimos de Kesto (etiqueta kesto.auxiliar=sqlite).
    let inspeccion = match docker
        .inspect_container(nombre, None::<InspectContainerOptions>)
        .await
    {
        Ok(inspeccion) => inspeccion,
        Err(bollard::errors::Error::DockerResponseServerError {
            status_code: 404, ..
        }) => return RespuestaMotor::Aceptado,
        Err(causa) => {
            return fallo_de_docker(crate::docker::Error::del_contenedor(nombre, causa));
        }
    };

    let es_auxiliar_sqlite = inspeccion
        .config
        .as_ref()
        .and_then(|config| config.labels.as_ref())
        .and_then(|etiquetas| etiquetas.get(crate::docker::ETIQUETA_AUXILIAR))
        .is_some_and(|valor| valor == crate::docker::VALOR_AUXILIAR_SQLITE);
    if !es_auxiliar_sqlite {
        return fallo(
            ClaseFallo::Protocolo,
            "el contenedor no es un auxiliar sqlite de kesto",
            None,
        );
    }

    let opciones = RemoveContainerOptions {
        force: true,
        ..Default::default()
    };
    match docker.remove_container(nombre, Some(opciones)).await {
        Ok(()) => RespuestaMotor::Aceptado,
        Err(bollard::errors::Error::DockerResponseServerError {
            status_code: 404, ..
        }) => RespuestaMotor::Aceptado,
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(nombre, causa)),
    }
}

/// Comprueba la etiqueta de fuente y crea el `exec` en el daemon.
async fn crear_exec(
    docker: &bollard::Docker,
    contenedor: &str,
    orden: &crate::ipc::OrdenIpc,
    con_entrada: bool,
    raiz: &Path,
) -> RespuestaMotor {
    // La comprobación de la etiqueta es fail-closed y vive en el transporte,
    // antes de crear cualquier `exec`.
    let inspeccion = match docker
        .inspect_container(
            contenedor,
            None::<bollard::container::InspectContainerOptions>,
        )
        .await
    {
        Ok(inspeccion) => inspeccion,
        Err(causa) => {
            return fallo_de_docker(crate::docker::Error::del_contenedor(contenedor, causa));
        }
    };
    if let Err(error) = crate::docker::exigir_la_etiqueta_de_fuente(contenedor, &inspeccion) {
        return fallo_de_docker(error);
    }

    // La API no es de confiar: ella ya comprobó la forma de la ruta, pero aquí
    // se vuelve a confinar contra la raíz del propio motor, resolviendo enlaces.
    if !confinamiento_valido(raiz, &orden.cmd) {
        return fallo(
            ClaseFallo::Protocolo,
            "la orden contiene una ruta fuera de la raíz de copias",
            None,
        );
    }

    let opciones = CreateExecOptions {
        attach_stdin: Some(con_entrada),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        tty: Some(false),
        env: Some(orden.env.iter().map(String::as_str).collect()),
        cmd: Some(orden.cmd.iter().map(String::as_str).collect()),
        ..Default::default()
    };

    match docker.create_exec(contenedor, opciones).await {
        Ok(creado) => RespuestaMotor::ExecCreado { id: creado.id },
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(contenedor, causa)),
    }
}

/// Revalida el confinamiento de las rutas bajo la raíz que viajan en la orden.
///
/// La comprobación textual del borde HTTP no basta: el motor es el único que
/// puede resolver enlaces y `..` en el sistema de ficheros que realmente se
/// archiva. Solo se confinan los trozos que declaran una ruta bajo la raíz de
/// copias; las rutas internas del contenedor (`/var/lib/…`, `db_path`) no son
/// rutas del host y no pueden resolverse aquí.
fn confinamiento_valido(raiz: &Path, cmd: &[String]) -> bool {
    cmd.iter()
        .flat_map(|argumento| {
            argumento.split(|caracter: char| {
                caracter.is_whitespace()
                    || matches!(
                        caracter,
                        ';' | '|' | '&' | '"' | '\'' | '=' | '(' | ')' | ',' | ':'
                    )
            })
        })
        .filter(|trozo| trozo.starts_with('/'))
        .all(|declarado| {
            if !Path::new(declarado).starts_with(raiz) {
                return true;
            }
            crate::frontera::confinar_host_path(raiz, declarado).is_ok()
        })
}

/// Arranca el `exec`, entrega un trozo de `stdin` (si lo hay) y lanza el drenaje.
async fn iniciar_exec(
    docker: &bollard::Docker,
    estado: &mut ExecEnCurso,
    emisor: &mpsc::Sender<RespuestaMotor>,
    entrada: Option<Vec<u8>>,
) -> Option<RespuestaMotor> {
    if estado.entrada.is_none() {
        let iniciado = match docker
            .start_exec(
                &estado.id,
                Some(StartExecOptions {
                    detach: false,
                    tty: false,
                    output_capacity: None,
                }),
            )
            .await
        {
            Ok(iniciado) => iniciado,
            Err(causa) => {
                return Some(fallo_de_docker(crate::docker::Error::del_contenedor(
                    &estado.contenedor,
                    causa,
                )));
            }
        };

        let StartExecResults::Attached { input, output } = iniciado else {
            return Some(fallo(ClaseFallo::Motor, "el exec no dejó salida", None));
        };
        estado.entrada = Some(Box::pin(input));
        drenar(docker.clone(), estado.id.clone(), output, emisor.clone());
    }

    if estado.con_entrada {
        match (estado.entrada.as_mut(), entrada) {
            (Some(canal), Some(trozo)) => {
                if let Err(causa) = canal.write_all(&trozo).await {
                    tracing::warn!(%causa, "fallo al escribir en el stdin del exec");
                    return Some(fallo(
                        ClaseFallo::Entrada,
                        "no se pudo escribir el volcado en la entrada del exec",
                        None,
                    ));
                }
            }
            (Some(canal), None) => {
                let _ = canal.shutdown().await;
                estado.entrada = None;
            }
            (None, Some(_)) => {
                return Some(fallo(
                    ClaseFallo::Protocolo,
                    "la entrada del exec ya estaba cerrada",
                    None,
                ));
            }
            (None, None) => {}
        }
    }
    None
}

/// Drena la salida del `exec` en segundo plano y avisa cuando termina.
fn drenar(
    docker: bollard::Docker,
    id: String,
    output: impl futures_util::Stream<Item = Result<LogOutput, bollard::errors::Error>>
    + Send
    + Unpin
    + 'static,
    emisor: mpsc::Sender<RespuestaMotor>,
) {
    tokio::spawn(async move {
        let mut output = Box::pin(output);
        loop {
            match output.next().await {
                Some(Ok(LogOutput::StdOut { message })) => {
                    let _ = emisor
                        .send(RespuestaMotor::Trozo {
                            canal: CanalIpc::Salida,
                            bytes: message.to_vec(),
                        })
                        .await;
                }
                Some(Ok(LogOutput::StdErr { message })) => {
                    let _ = emisor
                        .send(RespuestaMotor::Trozo {
                            canal: CanalIpc::Error,
                            bytes: message.to_vec(),
                        })
                        .await;
                }
                Some(Ok(_)) => {}
                Some(Err(causa)) => {
                    let _ = emisor
                        .send(fallo_de_docker(crate::docker::Error::del_contenedor(
                            &id, causa,
                        )))
                        .await;
                    return;
                }
                None => break,
            }
        }

        let respuesta = match docker.inspect_exec(&id).await {
            Ok(estado) => match crate::docker::codigo_de_salida(&estado) {
                Some(codigo) => RespuestaMotor::Terminado { codigo },
                None => fallo(ClaseFallo::Codigo, "sin código de salida", None),
            },
            Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(&id, causa)),
        };
        let _ = emisor.send(respuesta).await;
    });
}

/// Código de salida de un `exec` ya terminado, para la operación explícita.
async fn inspeccionar_exec(docker: &bollard::Docker, id: &str) -> RespuestaMotor {
    match docker.inspect_exec(id).await {
        Ok(estado) => match crate::docker::codigo_de_salida(&estado) {
            Some(codigo) => RespuestaMotor::Terminado { codigo },
            None => fallo(ClaseFallo::Codigo, "sin código de salida", None),
        },
        Err(causa) => fallo_de_docker(crate::docker::Error::del_contenedor(id, causa)),
    }
}

/// Construye un fallo del contrato.
fn fallo(clase: ClaseFallo, mensaje: &str, status_code: Option<u16>) -> RespuestaMotor {
    RespuestaMotor::Fallo {
        clase,
        mensaje: mensaje.to_owned(),
        status_code,
    }
}

/// Traduce un error del transporte al contrato IPC **sin reenviar su texto**.
///
/// El `Display` de `crate::docker::Error` nombra la ruta del socket y puede
/// llevar fragmentos de una URL con credenciales. Nada de eso puede cruzar el
/// canal hacia la API: se envía la familia del fallo, el código HTTP cuando lo
/// hay y un mensaje fijo que no interpola la causa.
fn fallo_de_docker(error: crate::docker::Error) -> RespuestaMotor {
    match error {
        crate::docker::Error::MotorContesta { status_code, .. } => fallo(
            ClaseFallo::Contenedor,
            "el motor de contenedores rechazó la operación",
            Some(status_code),
        ),
        crate::docker::Error::ContenedorNoEsFuenteDeCopia { .. } => fallo(
            ClaseFallo::Etiqueta,
            "el contenedor no se declara fuente de copia",
            None,
        ),
        crate::docker::Error::EntradaNoEntregada { .. } => fallo(
            ClaseFallo::Entrada,
            "no se pudo entregar el volcado al exec",
            None,
        ),
        crate::docker::Error::ExtraccionEstancada { .. } => fallo(
            ClaseFallo::Inactividad,
            "la orden dejó de producir salida",
            None,
        ),
        crate::docker::Error::RestauracionEstancada { .. } => fallo(
            ClaseFallo::Inactividad,
            "la orden de restauración dejó de producir salida",
            None,
        ),
        crate::docker::Error::ImagenSqliteNoConfigurada => fallo(
            ClaseFallo::Motor,
            "la variable de entorno KESTO_SQLITE_IMAGE no está configurada",
            None,
        ),
        _ => {
            // No registrar socket ni URLs con credenciales en el registro.
            match &error {
                crate::docker::Error::MotorNoDisponible { .. } => {
                    eprintln!(
                        "kesto-motor: error del motor de contenedores: variante=MotorNoDisponible (socket redactado)"
                    );
                    tracing_error!(
                        "error del motor de contenedores: variante=MotorNoDisponible (socket redactado)"
                    );
                }
                crate::docker::Error::MotorNoContesta { .. } => {
                    tracing_error!(
                        "error del motor de contenedores: variante=MotorNoContesta (causa redactada)"
                    );
                }
                crate::docker::Error::SocketInexistente { .. } => {
                    tracing_error!(
                        "error del motor de contenedores: variante=SocketInexistente (socket redactado)"
                    );
                }
                otro => {
                    eprintln!(
                        "kesto-motor: error inesperado del motor de contenedores: variante={:?}",
                        otro
                    );
                    tracing_error!(
                        "error inesperado del motor de contenedores: variante={:?}",
                        otro
                    );
                }
            }
            fallo(
                ClaseFallo::Motor,
                "el motor de contenedores no está disponible",
                None,
            )
        }
    }
}

#[cfg(test)]
mod pruebas {
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    use crate::ipc::{conectar, escribir, recibir};

    use super::*;

    static CONTADOR: AtomicUsize = AtomicUsize::new(0);

    struct SocketDePrueba(PathBuf, PathBuf);

    impl SocketDePrueba {
        fn nuevo() -> Self {
            let prefijo = format!(
                "kesto-motor-{}-{}",
                std::process::id(),
                CONTADOR.fetch_add(1, Ordering::Relaxed)
            );
            let ruta = std::env::temp_dir().join(format!("{prefijo}.sock"));
            let docker = std::env::temp_dir().join(format!("{prefijo}-docker.sock"));
            let _ = std::fs::remove_file(&ruta);
            // `bollard` comprueba que la ruta existe al construir el cliente;
            // estas pruebas no hablan con el daemon, solo necesitan que el
            // servidor llegue a aceptar conexiones.
            std::fs::write(&docker, b"").expect("crea el socket de Docker de prueba");
            Self(ruta, docker)
        }
    }

    impl Drop for SocketDePrueba {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(&self.1);
        }
    }

    /// Daemon falso: acepta conexiones y nunca escribe respuesta, para que una
    /// operación contra él quede pendiente más tiempo que el plazo de inactividad.
    struct DockerFalso {
        ruta: PathBuf,
        aceptador: tokio::task::JoinHandle<()>,
    }

    impl DockerFalso {
        async fn nuevo() -> Self {
            let nombre = format!(
                "kesto-motor-falso-{}-{}",
                std::process::id(),
                CONTADOR.fetch_add(1, Ordering::Relaxed)
            );
            let ruta = std::env::temp_dir().join(format!("{nombre}.sock"));
            let _ = std::fs::remove_file(&ruta);
            let escucha = UnixListener::bind(&ruta).expect("enlaza el daemon falso");
            let aceptador = tokio::spawn(async move {
                let mut abiertas = Vec::new();
                while let Ok((stream, _)) = escucha.accept().await {
                    // Mantener la conexión abierta sin contestar: es exactamente
                    // el hueco silencioso que no debe cerrar el vigilante.
                    abiertas.push(stream);
                }
            });
            Self { ruta, aceptador }
        }

        fn cliente(&self) -> bollard::Docker {
            let socket = format!("unix://{}", self.ruta.display());
            bollard::Docker::connect_with_socket(&socket, 1, bollard::API_DEFAULT_VERSION)
                .expect("conecta con el daemon falso")
        }
    }

    impl Drop for DockerFalso {
        fn drop(&mut self) {
            self.aceptador.abort();
            let _ = std::fs::remove_file(&self.ruta);
        }
    }

    /// Espera acotada a que el servidor enlace el socket; no fija un plazo
    /// arbitrario de `sleep` y falla con mensaje si no llega a enlazarlo.
    async fn esperar_socket(ruta: &Path) {
        tokio::time::timeout(Duration::from_secs(2), async {
            let mut interval = tokio::time::interval(Duration::from_millis(5));
            loop {
                if ruta.exists() {
                    return;
                }
                interval.tick().await;
            }
        })
        .await
        .expect("el servidor enlazó el socket IPC dentro del plazo");
    }

    fn ajustes(ruta: &SocketDePrueba, uid_api: u32) -> AjustesMotor {
        AjustesMotor {
            docker_host: format!("unix://{}", ruta.1.display()),
            socket_ipc: ruta.0.clone(),
            uid_api,
            raiz_de_copias: std::env::temp_dir().join("kesto-raiz-de-prueba"),
            stop_containers: Vec::new(),
        }
    }

    #[tokio::test]
    async fn un_par_con_uid_distinto_es_desconectado_sin_procesar() {
        let ruta = SocketDePrueba::nuevo();
        let uid_actual = std::fs::metadata("/proc/self")
            .expect("/proc/self existe")
            .uid();
        let servidor = tokio::spawn(servir(ajustes(&ruta, uid_actual.wrapping_add(1))));
        esperar_socket(&ruta.0).await;

        let mut canal = conectar(&ruta.0.to_string_lossy())
            .await
            .expect("el socket del motor existe");
        let cuerpo = serde_json::to_vec(&SolicitudMotor::Comprobar).expect("serializa");
        escribir(&mut canal, &cuerpo)
            .await
            .expect("el par escribe antes de ser rechazado");
        let desenlace = tokio::time::timeout(Duration::from_millis(300), recibir(&mut canal)).await;
        assert!(
            desenlace.is_err()
                || matches!(
                    desenlace,
                    Ok(Err(ErrorIpc::CanalCerrado)) | Ok(Err(ErrorIpc::NoDisponible { .. }))
                ),
            "un UID ajeno recibió respuesta: el motor lo procesó"
        );
        servidor.abort();
    }

    #[tokio::test]
    async fn un_par_con_el_uid_correcto_recibe_latido_y_una_orden_fuera_de_la_lista_cierra() {
        let ruta = SocketDePrueba::nuevo();
        let uid_actual = std::fs::metadata("/proc/self")
            .expect("/proc/self existe")
            .uid();
        let servidor = tokio::spawn(servir(ajustes(&ruta, uid_actual)));
        esperar_socket(&ruta.0).await;

        let mut canal = conectar(&ruta.0.to_string_lossy())
            .await
            .expect("el socket del motor existe");
        let cuerpo = serde_json::to_vec(&SolicitudMotor::Comprobar).expect("serializa");
        escribir(&mut canal, &cuerpo)
            .await
            .expect("envía el latido");
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), recibir(&mut canal))
                .await
                .expect("el motor contesta"),
            Ok(RespuestaMotor::Aceptado)
        ));
        drop(canal);

        // Una variante que no está en la lista blanca no llega a ningún
        // manejador: el decoder la rechaza y la conexión se cierra.
        let mut canal = conectar(&ruta.0.to_string_lossy())
            .await
            .expect("el socket del motor existe");
        escribir(&mut canal, br#"{"BorrarContenedor":{}}"#)
            .await
            .expect("envía la operación hostil");
        let desenlace = tokio::time::timeout(Duration::from_millis(300), recibir(&mut canal)).await;
        assert!(
            desenlace.is_err() || matches!(desenlace, Ok(Err(_))),
            "una operación fuera de la lista blanca obtuvo una respuesta"
        );
        servidor.abort();
    }

    #[tokio::test]
    async fn un_contenedor_no_autorizado_recibe_fallo_de_protocolo_sin_hablar_con_el_daemon() {
        let ipc = SocketDePrueba::nuevo();
        let escucha = UnixListener::bind(&ipc.0).expect("enlaza el socket IPC de prueba");
        let permitidos = vec!["autorizado".to_owned()];
        let servidor = tokio::spawn({
            let docker = Arc::new(
                bollard::Docker::connect_with_socket(
                    &format!("unix://{}", ipc.1.display()),
                    1,
                    bollard::API_DEFAULT_VERSION,
                )
                .expect("conecta con el daemon de prueba"),
            );
            let raiz = PathBuf::from("/tmp/kesto-raiz-de-prueba");
            async move {
                let (stream, _) = escucha.accept().await.expect("acepta la conexión IPC");
                atender_con_plazo(
                    stream,
                    docker,
                    &raiz,
                    &permitidos,
                    Duration::from_millis(80),
                )
                .await
            }
        });

        let mut canal = conectar(&ipc.0.to_string_lossy())
            .await
            .expect("conecta al IPC del motor");
        let cuerpo = serde_json::to_vec(&SolicitudMotor::DetenerContenedor {
            nombre: "no-autorizado".to_owned(),
            target: None,
            por_tarea: false,
        })
        .expect("serializa la solicitud");
        escribir(&mut canal, &cuerpo)
            .await
            .expect("envía la orden no autorizada");

        let respuesta = tokio::time::timeout(Duration::from_secs(1), recibir(&mut canal))
            .await
            .expect("el motor contesta sin esperar al daemon")
            .expect("la respuesta llega entera");
        assert!(
            matches!(
                respuesta,
                RespuestaMotor::Fallo {
                    clase: ClaseFallo::Protocolo,
                    ref mensaje,
                    ..
                } if mensaje.contains("autorizada")
            ),
            "una orden no autorizada no recibió un fallo de protocolo: {respuesta:?}"
        );
        servidor.abort();
    }

    #[tokio::test]
    async fn una_operacion_larga_no_cierra_la_conexion_aunque_calle_mas_que_el_plazo() {
        let plazo = Duration::from_millis(80);
        let docker = DockerFalso::nuevo().await;
        let ipc = SocketDePrueba::nuevo();
        let escucha = UnixListener::bind(&ipc.0).expect("enlaza el socket IPC de prueba");
        let servidor = tokio::spawn({
            let docker = Arc::new(docker.cliente());
            let raiz = PathBuf::from("/tmp/kesto-raiz-de-prueba");
            async move {
                let (stream, _) = escucha.accept().await.expect("acepta la conexión IPC");
                atender_con_plazo(stream, docker, &raiz, &[], plazo).await
            }
        });

        let mut canal = conectar(&ipc.0.to_string_lossy())
            .await
            .expect("conecta al IPC del motor");
        let cuerpo = serde_json::to_vec(&SolicitudMotor::CrearContenedor {
            nombre: "lento".to_owned(),
            imagen: "imagen".to_owned(),
            etiquetas: Vec::new(),
        })
        .expect("serializa la solicitud");
        escribir(&mut canal, &cuerpo)
            .await
            .expect("envía la solicitud que deja al daemon callado");

        tokio::time::sleep(plazo * 3).await;
        assert!(
            !servidor.is_finished(),
            "el vigilante cerró la conexión con una operación en curso"
        );
        assert!(
            tokio::time::timeout(plazo, recibir(&mut canal))
                .await
                .is_err(),
            "llegó una respuesta mientras el daemon falso seguía sin contestar"
        );
        servidor.abort();
    }

    #[tokio::test]
    async fn una_conexion_realmente_inactiva_devuelve_tiempo_de_lectura() {
        let plazo = Duration::from_millis(80);
        let docker = DockerFalso::nuevo().await;
        let ipc = SocketDePrueba::nuevo();
        let escucha = UnixListener::bind(&ipc.0).expect("enlaza el socket IPC de prueba");
        let servidor = tokio::spawn({
            let docker = Arc::new(docker.cliente());
            let raiz = PathBuf::from("/tmp/kesto-raiz-de-prueba");
            async move {
                let (stream, _) = escucha.accept().await.expect("acepta la conexión IPC");
                atender_con_plazo(stream, docker, &raiz, &[], plazo).await
            }
        });

        let mut canal = conectar(&ipc.0.to_string_lossy())
            .await
            .expect("conecta al IPC del motor");
        let cuerpo = serde_json::to_vec(&SolicitudMotor::Comprobar).expect("serializa el latido");
        escribir(&mut canal, &cuerpo)
            .await
            .expect("envía el latido");
        assert!(matches!(
            tokio::time::timeout(plazo * 3, recibir(&mut canal))
                .await
                .expect("el motor contesta al latido"),
            Ok(RespuestaMotor::Aceptado)
        ));

        // Después del latido llega el silencio real: ya no hay solicitud ni exec en curso.
        let desenlace = tokio::time::timeout(plazo * 6, servidor)
            .await
            .expect("el vigilante debía declarar la inactividad");
        assert!(
            matches!(desenlace, Ok(Err(Error::TiempoDeLectura))),
            "la conexión inactiva no terminó con TiempoDeLectura: {desenlace:?}"
        );
        let desenlace = recibir(&mut canal).await;
        assert!(
            matches!(
                desenlace,
                Err(ErrorIpc::NoDisponible { .. }) | Err(ErrorIpc::CanalCerrado)
            ),
            "la conexión inactiva no se cerró para el cliente: {desenlace:?}"
        );
    }

    #[tokio::test]
    async fn una_solicitud_nueva_reinicia_el_plazo_de_inactividad() {
        let plazo = Duration::from_millis(80);
        let en_curso = Arc::new(AtomicBool::new(false));
        let recibidas = Arc::new(AtomicU64::new(0));
        let (emisor, mut solicitudes) = mpsc::channel::<Result<SolicitudMotor, Error>>(4);
        let vigilante = tokio::spawn(vigilar_inactividad(
            Arc::clone(&en_curso),
            Arc::clone(&recibidas),
            emisor,
            plazo,
        ));

        for numero in 1..=3u64 {
            tokio::time::sleep(plazo / 2).await;
            en_curso.store(true, Ordering::Release);
            recibidas.store(numero, Ordering::Release);
        }
        en_curso.store(false, Ordering::Release);
        assert!(
            solicitudes.try_recv().is_err(),
            "el vigilante cerró la conexión aunque seguían llegando solicitudes"
        );

        let desenlace = tokio::time::timeout(plazo * 6, solicitudes.recv())
            .await
            .expect("el vigilante debía declarar la inactividad al callar la API");
        assert!(
            matches!(desenlace, Some(Err(Error::TiempoDeLectura))),
            "la conexión inactiva no se cerró con TiempoDeLectura: {desenlace:?}"
        );
        vigilante.abort();
    }

    #[test]
    fn un_fallo_del_socket_no_publica_la_ruta_ni_la_credencial() {
        let respuesta = fallo_de_docker(crate::docker::Error::MotorNoDisponible {
            socket: String::from("unix:///run/secreto/docker.sock?token=CLAVE"),
            causa: crate::docker::CausaDelMotor::Biblioteca(
                bollard::errors::Error::RequestTimeoutError,
            ),
        });

        let RespuestaMotor::Fallo { mensaje, .. } = respuesta else {
            panic!("esperábamos un fallo del contrato");
        };
        assert!(
            !mensaje.contains("/run/secreto") && !mensaje.contains("CLAVE"),
            "la respuesta IPC publicó la ruta o la credencial: {mensaje}"
        );
    }

    #[test]
    fn fallo_de_docker_con_imagen_sqlite_no_configurada() {
        let respuesta = fallo_de_docker(crate::docker::Error::ImagenSqliteNoConfigurada);
        let RespuestaMotor::Fallo { mensaje, .. } = respuesta else {
            panic!("esperábamos un fallo del contrato");
        };
        assert!(
            mensaje.contains("KESTO_SQLITE_IMAGE"),
            "el mensaje debe nombrar la variable KESTO_SQLITE_IMAGE, got: {mensaje}"
        );
    }

    #[test]
    fn una_ruta_que_escapa_de_la_raiz_se_rechaza_antes_del_exec() {
        let raiz = std::env::temp_dir().join("kesto-raiz-de-prueba");
        let cmd = vec![
            String::from("sh"),
            String::from("-c"),
            format!("cat {}/../secreto", raiz.display()),
        ];
        assert!(!confinamiento_valido(&raiz, &cmd));
    }

    #[test]
    fn una_ruta_dentro_de_la_raiz_y_una_ruta_del_contenedor_se_aceptan() {
        let raiz = std::env::temp_dir().join("kesto-raiz-de-prueba");
        let cmd = vec![
            String::from("sqlite3"),
            format!("{}/base.db", raiz.display()),
            String::from("/var/lib/otra-base.db"),
        ];
        assert!(confinamiento_valido(&raiz, &cmd));
    }

    /// La orden nueva del catálogo pasa por la misma comprobación de UID.
    #[tokio::test]
    async fn listar_contenedores_con_uid_ajeno_no_obtiene_respuesta() {
        let ruta = SocketDePrueba::nuevo();
        let uid_actual = std::fs::metadata("/proc/self")
            .expect("/proc/self existe")
            .uid();
        let servidor = tokio::spawn(servir(ajustes(&ruta, uid_actual.wrapping_add(1))));
        esperar_socket(&ruta.0).await;

        let mut canal = conectar(&ruta.0.to_string_lossy())
            .await
            .expect("conecta al IPC del motor");
        escribir(&mut canal, br#""ListarContenedores""#)
            .await
            .expect("envía la orden");
        let desenlace = tokio::time::timeout(Duration::from_millis(300), recibir(&mut canal)).await;

        assert!(
            matches!(desenlace, Err(_) | Ok(Err(_))),
            "un UID ajeno recibió catálogo: {desenlace:?}"
        );
        servidor.abort();
    }

    /// Con el UID correcto, `ListarContenedores` llega al daemon: si el daemon
    /// no contesta, el fallo es del motor y no de protocolo.
    #[tokio::test]
    async fn listar_contenedores_con_el_uid_correcto_habla_con_el_daemon() {
        let ruta = SocketDePrueba::nuevo();
        let uid_actual = std::fs::metadata("/proc/self")
            .expect("/proc/self existe")
            .uid();
        let servidor = tokio::spawn(servir(ajustes(&ruta, uid_actual)));
        esperar_socket(&ruta.0).await;

        let mut canal = conectar(&ruta.0.to_string_lossy())
            .await
            .expect("conecta al IPC del motor");
        escribir(&mut canal, br#""ListarContenedores""#)
            .await
            .expect("envía la orden");
        let respuesta = tokio::time::timeout(Duration::from_secs(2), recibir(&mut canal))
            .await
            .expect("el motor contesta")
            .expect("la respuesta llega entera");

        assert!(
            matches!(
                &respuesta,
                RespuestaMotor::Fallo {
                    clase: ClaseFallo::Motor,
                    ..
                } | RespuestaMotor::Fallo {
                    clase: ClaseFallo::Socket,
                    ..
                }
            ),
            "la orden no llegó al daemon: {respuesta:?}"
        );
        servidor.abort();
    }
}
