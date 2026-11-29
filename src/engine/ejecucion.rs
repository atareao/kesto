//! El ciclo de vida de una ejecución: de `pending` a `success` o a `failed`, y **por qué la
//! condición de éxito no se hereda de nadie**.
//!
//! El motor es el **único** componente que escribe en `job_executions`, y lo hace aquí: este
//! módulo recorre una ejecución de principio a fin —leer la tarea, abrir el repositorio, copiar,
//! retener, escribir la fila— y decide si acabó bien.
//!
//! # La condición de éxito se compone aquí, y el `Ok` del archivado no forma parte de ella
//!
//! Es el hallazgo más grave del change y está medido: el archivado de la biblioteca
//! **silencia** el error del lector, sigue y devuelve un resultado correcto **guardando la
//! instantánea sin el volcado dentro**, y en el peor caso medido sin una sola línea de aviso.
//! Heredar el éxito de ese `Ok` es exactamente el fallo que este módulo existe para no cometer:
//! daría por buena una copia que existe, ocupa sitio y no se puede restaurar.
//!
//! Las tres comprobaciones las hace [`el_volcado_se_entrego`], y **ninguna es el `Ok` del
//! archivado**: el volcado se entregó entero
//! ([`crate::rustic::EntregaDelVolcado::completa`]), el proceso de extracción salió con cero, y la
//! instantánea tiene el volcado dentro (`ficheros >= 1`). La tercera es la que sirve de los dos
//! números que el archivado cuenta —`bytes` vale `0` tanto en una copia truncada como en una
//! legítimamente vacía, así que no distingue un fallo de un éxito, y `ficheros` sí, medido en las
//! dos direcciones—.
//!
//! # Y un directorio tiene un límite conocido, que va escrito en vez de fingido
//!
//! Para un target de tipo `directory` no hay puente ni señal de entrega: la copia es la del
//! origen local de la biblioteca, y la condición es que `archivar_directorio` devuelva `Ok`. Lo
//! que eso **no** cubre: el archivado silencia con un aviso el fallo de lectura de un fichero
//! concreto y sigue, así que una copia de directorio puede no llevar un fichero que se volvió
//! ilegible a mitad. Para un volcado eso lo caza la señal de la entrega y para un directorio no
//! hay señal equivalente: queda declarado aquí y en `docs/FEATURE-005-backup-engine.md`, en vez de
//! fingir una comprobación que no existe.
//!
//! # El pánico del runtime está medido, y no puede llevarse al trabajador
//!
//! Llamar a Rustic desde dentro de un runtime entra en **pánico** —«Cannot start a runtime from
//! within a runtime.»—, así que el repositorio se abre **fuera de todo `block_on`**: el hilo del
//! trabajador no tiene runtime propio, entra en el de la aplicación **solo** para la base
//! ([`Contexto::en_la_base`]) y llama a la biblioteca fuera de él. El candado de esa regla es una
//! prueba de este módulo; el cierre, por si alguien la rompe, está en el bucle del trabajador
//! (`super::cola`): un pánico que llegara a subir deja la ejecución en `failed` en vez de quedarse
//! en `running` para siempre.
//!
//! # El motivo que se guarda: recortado y sin credenciales
//!
//! `error_message` lo muestra el panel y se guarda en la base, así que es texto que viene de
//! fuera del proceso —el `stderr` de un `exec`, un error de la biblioteca— y pasa por la red que
//! ya existe en [`super::extraccion`]: la redacción de los valores del entorno y el recorte. No se
//! reimplementa aquí ninguna de las dos, porque dos redes para lo mismo es una que se queda atrás
//! el día que la otra se amplía.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use uuid::Uuid;

use super::extraccion::{
    CAPACIDAD_DEL_CANAL, ChangeDetector, ErrorDeExtraccion, INACTIVIDAD_MAXIMA,
    MysqlChangeDetector, Objetivo, PostgresChangeDetector, Resultado, Ruta, motivo_para_guardar,
    recortar, ruta, volcar,
};
use super::hub::{EventoDeEjecucion, Hub};
use super::{Ajustes, Contexto};
use crate::db::entities::{Ejecucion, Estado};
use crate::docker::{Cliente, Orden};
use crate::rustic::{
    Acceso, AvanceDelVolcado, AvisoDeProgreso, BarrasDelMotor, Copia, CopiaHecha,
    ProductorDelVolcado, PuestaEnMarcha, Repositorio, Retencion, TunelDelVolcado,
    tunel_del_volcado,
};

// ── Las acciones que el panel pinta ──────────────────────────────────────────
//
// Son texto de pantalla, así que van en español, y son **constantes de este módulo** para que no
// haya literales sueltos: el panel se escribe contra estas frases y una de ellas escrita a mano en
// otro sitio es una frase distinta que nadie ve hasta que está en producción. Ninguna lleva nada
// que venga del contenedor ni de una fila del §3.

/// Acción de una ejecución recién encolada.
pub(crate) const ACCION_ENCOLADA: &str = "encolada";
/// Acción de la ejecución que está buscando su tarea, su target y su repositorio.
const ACCION_LEYENDO_LA_FILA: &str = "leyendo la tarea, el target y el repositorio";
/// Acción de la ejecución que está abriendo el repositorio de copias.
const ACCION_ABRIENDO_EL_REPOSITORIO: &str = "abriendo el repositorio";
/// Acción de la ejecución que está sacando el volcado del contenedor.
const ACCION_EXTRAYENDO_EL_VOLCADO: &str = "extrayendo el volcado";
/// Acción de la ejecución que está archivando —un volcado o un directorio—.
const ACCION_ARCHIVANDO: &str = "archivando";
/// Acción de la ejecución que está aplicando la retención.
const ACCION_RETENIENDO: &str = "aplicando la retención";
/// Acción de la ejecución que está escribiendo su final.
pub(crate) const ACCION_TERMINANDO: &str = "terminando";

/// El nombre del equipo que la instantánea graba.
///
/// Es una constante y **no** el nombre de la máquina: la retención agrupa por host, etiqueta y
/// rutas, y el host que aquí se graba es el mismo corra donde corra el contenedor. Con el nombre
/// de la máquina, mover el contenedor de servidor partiría el historial en dos grupos de retención
/// y ninguna de las dos reglas vería las copias de la otra.
const HOST_DEL_MOTOR: &str = "kesto";

/// El nombre que se le da al volcado cuando el del target no deja nada utilizable.
///
/// Un nombre de volcado no puede quedar vacío —la biblioteca entra en **pánico** con un camino
/// vacío, no devuelve un error—, así que un target cuyo nombre no sobreviva al saneado se copia
/// igualmente, con este nombre.
const NOMBRE_DE_VOLCADO_POR_DEFECTO: &str = "volcado";

/// Bytes que tienen que pasar entre dos avisos de progreso, como mínimo, para publicar otro.
///
/// La unidad importa: un volcado de 20 MB llega en unos doce mil trozos, así que publicar uno por
/// trozo serían doce mil eventos para pintar una barra. Con un mebibyte, un volcado grande publica
/// unas decenas de avisos: suficiente para que la barra avance con suavidad y despreciable frente
/// al trabajo de copiar.
const UMBRAL_DE_AVISO: u64 = 1024 * 1024;

/// Tiempo máximo entre dos avisos, aunque el umbral de bytes no se haya alcanzado.
///
/// Es la mitad que impide un panel congelado: un volcado de poco caudal puede tardar minutos en
/// acumular un mebibyte, y sin esta segunda condición no publicaría nada en todo ese rato. Con
/// ella, lo que se publica es el avance real de cada segundo, que es lo que el operador necesita
/// para distinguir «va despacio» de «se ha colgado».
const INTERVALO_MINIMO_DE_AVISO: Duration = Duration::from_secs(1);

/// Ejecuta una ejecución **en el hilo del trabajador**, de principio a fin.
///
/// Es el único punto de entrada de este módulo, y **nunca deja la fila en `running`**: cada camino
/// de error escribe `failed` con su motivo y su `finished_at`.
///
/// # El precio de una fila que no arranca, y por qué el final se intenta igualmente
///
/// El único desenlace que se sale de esa regla es no poder hablar con la base: si ni siquiera se
/// puede pasar la fila a `running`, no hay nada que escribir en ninguna parte, y se registra y se
/// sigue. Pero lo que queda entonces **no** es un apunte inofensivo, y por eso antes de volver se
/// **intenta** escribir el final ([`fallar_si_no_termino`]): la guarda del `409` cuenta como «en
/// curso» toda ejecución en `pending` **o** `running`, así que una fila huérfana en `pending`
/// convierte el disparo de esa tarea en un `409` para siempre y el panel la pinta como «en cola»
/// indefinidamente, sin que nada lo delate.
///
/// Si el fallo de escritura es transitorio —lo normal—, ese intento recupera la fila y libera el
/// `409`. Si es tan persistente que tampoco se puede escribir el `failed`, al operador no le queda
/// otra salida que **borrar la fila a mano**: el remedio está escrito aquí porque un `pending` que
/// no se puede cerrar es un desenlace que hay que saber reconocer.
///
/// # El repositorio entra por parámetro y **no** se vuelve a resolver de la tarea
///
/// `repository_id` es el repositorio con el que se **encoló** esta ejecución —viaja con ella en el
/// mensaje del buzón—, no el que la tarea tenga ahora: entre el encolado y este instante cabe una
/// edición de la tarea (`PUT /api/v1/jobs/:id`) y con ella una ventana que puede durar horas si hay
/// cola. Volver a resolverlo aquí haría que la copia fuera a un repositorio distinto del que eligió
/// el trabajador que la atiende, y que dos copias pudieran caer a la vez en el mismo repositorio
/// **sin que nadie las hubiera serializado** —lo que `rustic_core` no admite: toma un bloqueo
/// exclusivo—. La tarea sí se vuelve a leer, porque el target y la retención son suyos y no deciden
/// quién atiende a quién.
pub(crate) fn ejecutar(contexto: &Contexto, fila: &Ejecucion, repository_id: Uuid) {
    ejecutar_con(
        contexto,
        fila,
        repository_id,
        || {
            Cliente::conectar(
                &contexto.ajustes.socket_del_motor,
                contexto.ajustes.espera_del_motor,
            )
            .map(|cliente| ControlDelCliente { contexto, cliente })
            .map_err(|causa| format!("no se pudo conectar con el motor de contenedores: {causa}"))
        },
        correr,
    );
}

/// El ciclo completo, con el control de contenedores y la copia **inyectados**.
///
/// Es la pieza que hace posibles las pruebas de orquestación sin Docker: `ejecutar` solo
/// suministra el control real y la copia real. Y es también la que garantiza el invariante
/// del rustdoc de [`ejecutar`]: pase lo que pase en el stop o en la copia, la fila acaba en
/// `failed` o `success` con su `finished_at`, nunca en `running`.
fn ejecutar_con<C, F, G>(
    contexto: &Contexto,
    fila: &Ejecucion,
    repository_id: Uuid,
    fabrica_de_control: G,
    correr: F,
) where
    C: ControlDeContenedores,
    G: FnOnce() -> Result<C, String>,
    F: FnOnce(&Contexto, &Ejecucion, &Arc<EnVivo>, Uuid) -> Cierre,
{
    // 1. La ejecución pasa a `running`, entrando en el runtime de la aplicación **solo** para la
    //    base. Y se publica la transición: el panel tiene que ver el cambio de estado aunque el
    //    proceso muera en el paso siguiente.
    let en_curso = match marcar_en_curso(contexto, fila) {
        Ok(Some(en_curso)) => en_curso,
        // La fila ya no está: la borró alguien entre el encolado y la ejecución, y el
        // `ON DELETE CASCADE` del §3 se llevó con ella su tarea. No hay nada que marcar ni nada que
        // copiar, y desde luego no se inventa una fila para contarlo.
        Ok(None) => {
            tracing::warn!(
                execution_id = %fila.id,
                "la fila de la ejecución ya no estaba al ir a empezar: no hay nada que ejecutar"
            );
            return;
        }
        Err(causa) => {
            tracing::error!(
                execution_id = %fila.id,
                %causa,
                "no se ha podido pasar la ejecución a `running`"
            );

            // Y el final se intenta antes de volver: sin él la fila se queda en `pending`, y esa
            // fila bloquea el disparo de su tarea para siempre. Ver el rustdoc de arriba.
            let motivo = recortar(&format!(
                "la ejecución no ha llegado a empezar: no se ha podido pasar a `running`: {causa}"
            ));
            fallar_si_no_termino(contexto, &fila.id, &motivo);

            return;
        }
    };

    let en_vivo = Arc::new(EnVivo::nueva(contexto, &en_curso));
    en_vivo.accion(ACCION_LEYENDO_LA_FILA);
    en_vivo.publicar();

    // 2 a 7: la copia entera. Si hay contenedores configurados, se detienen antes y se
    // reinician al terminar, tanto si la copia sale bien como si falla —y también si `correr`
    // entra en pánico, merced a la guardia RAII—.
    // Candado de proceso: `stop_containers` es global, pero hay **un worker por repositorio**.
    // Sin él, dos copias de repositorios distintos detendrían y reiniciarían los mismos
    // contenedores a la vez. Se toma aquí, dentro del worker, y nunca lo antes: ningún hilo
    // que tenga otro candado lo adquiere, así que no hay inversión.
    // Sin este candado, dos copias de repositorios distintos detendrían y reiniciarían
    // los mismos contenedores a la vez. Se toma dentro del worker y nunca antes.
    let (contenedores, objetivo, fallo_de_lectura) = match contexto.en_la_base(async {
        let Some(tarea) = contexto.dependencias.tareas.leer(&fila.job_id).await? else {
            return Err(crate::db::DbError::Consulta {
                consulta: "lectura de la tarea de una ejecución",
                causa: sqlx::Error::RowNotFound,
            });
        };
        let target = contexto
            .dependencias
            .targets
            .leer(&tarea.target_id)
            .await?
            .and_then(|fila| fila.container_name);
        Ok((tarea.stop_containers, target, None))
    }) {
        Ok(datos) => datos,
        Err(causa) => {
            let motivo = format!("no se pudo leer la lista de contenedores de la tarea: {causa}");
            tracing::error!(%motivo, "la ejecución no puede empezar sin saber qué parar");
            (Vec::new(), None, Some(recortar(&motivo)))
        }
    };

    let cierre = match fallo_de_lectura {
        Some(motivo) => Cierre::fallida(motivo),
        None => match con_candado_si_hay_paradas(&contenedores, || {
            copiar_con_contenedores(
                fabrica_de_control,
                || correr(contexto, fila, &en_vivo, repository_id),
                &contenedores,
                objetivo.as_deref(),
            )
        }) {
            Ok(cierre) => cierre,
            Err(motivo) => {
                tracing::error!(execution_id = %fila.id, %motivo);
                Cierre::fallida(recortar(&motivo))
            }
        },
    };

    // 8. La fila, con lo que se haya medido: los contadores se escriben también cuando la copia
    //    falla, porque lo que hay que contar es lo que llegó a pasar. `started_at` no se toca —es
    //    la fecha de nacimiento de la fila y la capa de acceso no la acepta en una actualización—.
    en_vivo.accion(ACCION_TERMINANDO);
    escribir_el_final(contexto, &en_curso, &cierre, en_vivo.cifras());

    // 9. Los avisos no fatales —un contenedor que no volvió a arrancar— se publican aparte:
    //    la copia pudo salir bien, pero el operador tiene que verlo.
    if let Some(aviso) = &cierre.aviso {
        contexto.hub.publicar(en_vivo.evento(cierre.estado, aviso));
    }

    // 10. Y el evento final, con el estado que acaba de escribirse.
    contexto
        .hub
        .publicar(en_vivo.evento(cierre.estado, ACCION_TERMINANDO));
}

/// Detiene los contenedores configurados, hace la copia y devuelve el [`Cierre`].
///
/// Los dos fallos previos a la copia —no poder construir el control y no poder detener un
/// contenedor— llegan como `Err` para que [`ejecutar_con`] escriba el final fallido en vez de
/// abandonar la fila en `running`. La guardia que reinicia los contenedores se crea **después**
/// del stop: si este falla, [`detener_contenedores`] ya devolvió los suyos a su estado.
/// Toma el candado global solo cuando hay contenedores que parar.
///
/// El `Mutex` es de proceso y no de tarea: dos workers de repositorios distintos
/// podrían parar el mismo contenedor a la vez si no se serializaran aquí.
fn con_candado_si_hay_paradas<T>(contenedores: &[String], operacion: impl FnOnce() -> T) -> T {
    static CANDADO_DE_CONTENEDORES: Mutex<()> = Mutex::new(());

    let _candado = (!contenedores.is_empty()).then(|| {
        CANDADO_DE_CONTENEDORES
            .lock()
            .unwrap_or_else(|veneno| veneno.into_inner())
    });
    operacion()
}

/// El ciclo completo de la copia, con el control y la copia inyectados.
fn copiar_con_contenedores<C, F, G>(
    fabrica_de_control: G,
    correr: F,
    contenedores: &[String],
    objetivo: Option<&str>,
) -> Result<Cierre, String>
where
    C: ControlDeContenedores,
    G: FnOnce() -> Result<C, String>,
    F: FnOnce() -> Cierre,
{
    if contenedores.is_empty() {
        return Ok(correr());
    }

    let control = fabrica_de_control()?;
    let candidatos: Vec<&String> = contenedores
        .iter()
        .filter(|nombre| {
            !crate::ipc::INFRAESTRUCTURA.contains(&nombre.as_str())
                && Some(nombre.as_str()) != objetivo
        })
        .collect();
    // El catálogo se vuelve a preguntar al motor aquí: una tarea puede haberse
    // editado o un contenedor puede haberse caído desde que se guardó la lista.
    let mut en_marcha = Vec::new();
    for nombre in candidatos {
        let estado = control.estado(nombre).map_err(|causa| {
            format!("no se pudo comprobar el estado de `{nombre}` antes del backup: {causa}")
        })?;
        if estado == "running" {
            en_marcha.push(nombre.clone());
        }
    }
    let detenidos = detener_contenedores_en_copia(&control, &en_marcha, objetivo)?;

    // RAII: mientras la guardia esté viva, cualquier salida —incluido un pánico de `correr`
    // que `cola.rs` recoge fuera— reinicia los contenedores que se detuvieron.
    let mut guardia = GuardiaDeContenedores::nuevo(&control, detenidos);
    let cierre = correr();
    let aviso = guardia.reiniciar();

    Ok(cierre.con_aviso(aviso))
}

/// Escribe el final de una ejecución en su fila, **desde el hilo del trabajador**.
///
/// Es la mitad bloqueante de [`escribir_el_final_desde_el_runtime`]: quien llama no está dentro de
/// un runtime, así que entra en el de la aplicación para escribir.
fn escribir_el_final(contexto: &Contexto, fila: &Ejecucion, cierre: &Cierre, cifras: Cifras) {
    let escrito = contexto.en_la_base(
        contexto
            .dependencias
            .ejecuciones
            .actualizar(&la_fila_final(fila, cierre, cifras)),
    );

    constancia_del_final(escrito, &fila.id);
}

/// La misma escritura del final, **desde dentro del runtime de la aplicación**.
///
/// Existe aparte porque `Motor::encolar` es un `async` y ya está dentro del runtime: desde ahí,
/// entrar con un `block_on` es un **pánico**. Lo que se comparte es lo que se escribe
/// ([`la_fila_final`]) y lo que se registra ([`constancia_del_final`]); lo único que cambia es cómo
/// se llega a la base.
async fn escribir_el_final_desde_el_runtime(
    contexto: &Contexto,
    fila: &Ejecucion,
    cierre: &Cierre,
    cifras: Cifras,
) {
    let escrito = contexto
        .dependencias
        .ejecuciones
        .actualizar(&la_fila_final(fila, cierre, cifras))
        .await;

    constancia_del_final(escrito, &fila.id);
}

/// La fila con el final que hay que escribir: estado, instantánea, motivo, contadores y fecha.
///
/// Va aparte y es **pura** para que las dos escrituras —la del hilo del trabajador y la del
/// runtime— escriban exactamente lo mismo: dos caminos que compusieran la fila por su cuenta se
/// separarían el día que uno de los dos campos cambiara. `started_at` **no** se toca: es la fecha de
/// nacimiento de la fila y la capa de acceso no la acepta en una actualización.
fn la_fila_final(fila: &Ejecucion, cierre: &Cierre, cifras: Cifras) -> Ejecucion {
    let mut final_de_la_fila = fila.clone();
    final_de_la_fila.status = cierre.estado;
    final_de_la_fila.snapshot_id = cierre.snapshot_id.clone();
    final_de_la_fila.error_message = cierre.motivo.clone().or_else(|| cierre.aviso.clone());
    final_de_la_fila.bytes_processed = como_entero(cifras.procesados);
    final_de_la_fila.bytes_uploaded = como_entero(cifras.subidos);
    final_de_la_fila.finished_at = Some(OffsetDateTime::now_utc());

    final_de_la_fila
}

/// Deja constancia de lo que pasó al escribir el final de una ejecución.
fn constancia_del_final(escrito: Result<bool, crate::db::DbError>, id: &Uuid) {
    match escrito {
        Ok(true) => {}
        // La fila ya no está: la borró alguien entre el encolado y el final. No es un fallo de la
        // copia —la copia ocurrió— y desde luego no se inventa una fila para contarla.
        Ok(false) => tracing::warn!(
            execution_id = %id,
            "la ejecución ha terminado y su fila ya no estaba: no hay dónde escribir el final"
        ),
        Err(causa) => tracing::error!(
            execution_id = %id,
            %causa,
            "no se ha podido escribir el final de la ejecución"
        ),
    }
}

/// Marca una ejecución como **fallida** si no ha terminado ya, **desde el hilo del trabajador**.
///
/// Es el envoltorio que entra en el runtime de la versión que hace el trabajo:
/// [`marcar_fallida_si_no_termino`].
pub(crate) fn fallar_si_no_termino(contexto: &Contexto, id: &Uuid, motivo: &str) {
    contexto.en_la_base(marcar_fallida_si_no_termino(contexto, id, motivo));
}

/// Marca una ejecución como **fallida** si no ha terminado ya, **desde dentro del runtime**.
///
/// La usan los dos caminos en los que el motor descubre un fallo **fuera** del ciclo normal de la
/// copia: el encolado que no llegó a su cola —una fila `pending` que nadie va a ejecutar es peor
/// que un error— y el pánico del trabajador, además del fallo al pasar la fila a `running`. El «si
/// no ha terminado ya» no es una precaución de más: el pánico puede llegar **después** de que la
/// fila se haya escrito —un fallo en un `Drop`, por ejemplo— y reescribir un `success` convertiría
/// una copia buena en un fallo sin motivo.
///
/// El motivo pasa por [`recortar`]: acaba en `error_message`, que es una columna que el panel
/// muestra y que la spec acota.
///
/// # Por qué hay dos entradas y una sola implementación
///
/// Porque los dos llamantes viven en sitios distintos: el bucle del trabajador corre en un hilo
/// propio **sin** runtime, y `Motor::encolar` es un `async` que ya está **dentro** del de la
/// aplicación. No es una comodidad de estilo: [`Contexto::en_la_base`] es un `block_on`, y un
/// `block_on` dentro de un runtime entra en **pánico** —está medido—. El camino del encolado que no
/// cabe lo cometía, y lo delató la prueba de la cola llena, que hasta entonces no existía: el
/// hallazgo era «esa mitad no está medida», y al medirla apareció esto.
pub(crate) async fn marcar_fallida_si_no_termino(contexto: &Contexto, id: &Uuid, motivo: &str) {
    let fila = match contexto.dependencias.ejecuciones.leer(id).await {
        Ok(Some(fila)) => fila,
        Ok(None) => {
            tracing::warn!(%id, "la ejecución que se quería marcar como fallida ya no está");
            return;
        }
        Err(causa) => {
            tracing::error!(
                %id,
                %causa,
                "no se ha podido leer la ejecución para marcarla como fallida"
            );
            return;
        }
    };

    if matches!(fila.status, Estado::Success | Estado::Failed) {
        return;
    }

    escribir_el_final_desde_el_runtime(
        contexto,
        &fila,
        &Cierre::fallida(recortar(motivo)),
        Cifras::nada(),
    )
    .await;
}

/// Pasa una ejecución a `running` en la base y devuelve la fila tal y como queda.
///
/// Devuelve la fila y no la escribe a medias para que el resto del ciclo trabaje sobre lo que
/// **quedó escrito**: lo que se lee de aquí es lo que la base tiene, no lo que se creía tener.
///
/// Y devuelve `None` cuando la fila **ya no está**: la capa de acceso informa con un `false` de que
/// no actualizó nada, y seguir adelante sería copiar para una ejecución que ya nadie puede leer. La
/// fila solo desaparece por un borrado a mano —y con ella su tarea, por el `ON DELETE CASCADE`—,
/// así que el caso es raro; lo que no es raro es lo que cuesta no distinguirlo, que es una línea.
fn marcar_en_curso(
    contexto: &Contexto,
    fila: &Ejecucion,
) -> Result<Option<Ejecucion>, crate::db::DbError> {
    let mut en_curso = fila.clone();
    en_curso.status = Estado::Running;

    if !contexto.en_la_base(contexto.dependencias.ejecuciones.actualizar(&en_curso))? {
        return Ok(None);
    }

    Ok(Some(en_curso))
}

/// El recorrido de la copia: de la fila a un [`Cierre`].
///
/// Va aparte de [`ejecutar`] porque lo que pasa **antes** del veredicto —leer, abrir, copiar,
/// retener— no necesita saber cómo se escribe un final, y al revés: el que escribe no necesita
/// saber por dónde salió la copia.
///
/// El `repository_id` que entra aquí es el que **decidió** la serialización, no el que la tarea
/// declare ahora, y por eso el repositorio se lee con él: ver el rustdoc de [`ejecutar`]. La
/// consecuencia, dicha para el operador: si entre el encolado y la copia alguien apunta la tarea a
/// otro repositorio, **esta** ejecución copia contra el de antes y su `snapshot_id` —y con él la
/// etiqueta de la instantánea, que sale del `job_id`— se refieren a ese. La tarea apunta ya a otro
/// sitio, así que el panel muestra una ejecución cuyo snapshot no está en el repositorio que la
/// tarea tiene hoy; lo que se elige con eso es la serialización, que es lo que `rustic_core` no
/// perdona: releer aquí es lo que dejaría dos copias a la vez sobre el mismo destino.
fn correr(
    contexto: &Contexto,
    fila: &Ejecucion,
    en_vivo: &Arc<EnVivo>,
    repository_id: Uuid,
) -> Cierre {
    let ajustes = &contexto.ajustes;

    // 2. La tarea, su target y su repositorio. Cualquiera de las tres puede haber desaparecido
    //    entre el encolado y la ejecución —una fila borrada a mano, con su `ON DELETE CASCADE`
    //    llevándose lo de detrás—, así que el motivo tiene que decir **cuál** falta: «no se pudo
    //    leer» manda al operador a mirar la base sin decirle qué buscar.
    let tarea = match leer_la_tarea(contexto, &fila.job_id) {
        Ok(tarea) => tarea,
        Err(motivo) => return Cierre::fallida(motivo),
    };

    let target = match leer_el_target(contexto, &tarea.target_id) {
        Ok(target) => target,
        Err(motivo) => return Cierre::fallida(motivo),
    };

    // El repositorio sale del identificador que trajo el encolado y **no** de `tarea.repository_id`:
    // ver el rustdoc de `ejecutar` para por qué. Es la única lectura del recorrido que no sale de
    // la tarea, y es a propósito.
    let repositorio = match leer_el_repositorio(contexto, &repository_id) {
        Ok(repositorio) => repositorio,
        Err(motivo) => return Cierre::fallida(motivo),
    };

    // 3. Por dónde sale la copia. Un objetivo incoherente —un directorio sin ruta, una base sin
    //    usuario— se cuenta aquí y no se intenta arreglar.
    let objetivo = Objetivo::from(&target);
    let por_donde = match ruta(&ajustes.raiz_de_copias, &objetivo) {
        Ok(por_donde) => por_donde,
        Err(causa) => return Cierre::fallida(recortar(&causa.to_string())),
    };

    // El acceso, con los dos secretos **ya descifrados** por la capa de acceso. Este módulo no
    // recibe la clave maestra: tenerla sería un segundo sitio del programa capaz de descifrar
    // credenciales, que es justo lo que el cifrado en reposo del §3 quiere evitar.
    let acceso = Acceso {
        endpoint: repositorio.endpoint.clone(),
        bucket: repositorio.bucket.clone(),
        region: repositorio.region.clone(),
        access_key_id: repositorio.access_key_id.clone(),
        secret_access_key: repositorio.secret_access_key.clone(),
        passphrase: repositorio.passphrase.clone(),
    };

    // El nombre del nodo y el de la copia son **la misma cadena** a partir de aquí. El puente lo
    // comprueba antes de archivar y rechaza la copia si no coinciden: la instantánea declara las
    // rutas que le da la copia y el nodo lo nombra el puente, así que dos nombres distintos dejan
    // una copia que dice contener lo que no tiene.
    let nombre = nombre_del_volcado(&target.name);
    let etiqueta = fila.job_id.hyphenated().to_string();
    let retencion = Retencion {
        keep_daily: tarea.keep_daily,
        keep_weekly: tarea.keep_weekly,
        keep_monthly: tarea.keep_monthly,
    };

    // 4. El repositorio, **fuera de todo `block_on`** y **por ejecución**: medido, reutilizarlo
    //    entre dos copias desactiva la deduplicación por completo —el índice en memoria no
    //    contiene el árbol que la copia anterior acaba de escribir—, así que un repositorio de
    //    larga vida no ahorra trabajo: lo esconde.
    //
    //    Y fuera de `block_on` porque llamar a Rustic desde dentro de un runtime entra en pánico
    //    —«Cannot start a runtime from within a runtime.»—. Aquí no se está dentro de ninguno:
    //    este hilo no tiene runtime propio y solo pisa el de la aplicación para la base.
    en_vivo.accion(ACCION_ABRIENDO_EL_REPOSITORIO);
    en_vivo.publicar();

    let barras = en_vivo.barras_de_esta_ejecucion();

    let (mut copia_del_repositorio, puesta_en_marcha) = match (ajustes.abridor)(&acceso, barras) {
        Ok(abierto) => abierto,
        Err(causa) => {
            return Cierre::fallida(motivo_de_la_biblioteca(&causa.to_string(), &acceso));
        }
    };

    // El desenlace se registra con su traza: «no existía, lo he creado» y «existía y he conectado»
    // no se leen igual —un destino recién creado está vacío y la primera copia que llegue será la
    // primera del repositorio; uno que ya existía tiene un historial que esta copia viene a
    // continuar—.
    match puesta_en_marcha {
        PuestaEnMarcha::Inicializado => tracing::info!(
            endpoint = %acceso.endpoint,
            "el destino no tenía repositorio y se ha creado con esta copia"
        ),
        PuestaEnMarcha::Conectado => tracing::info!(
            endpoint = %acceso.endpoint,
            "el destino ya tenía repositorio y se ha conectado con él"
        ),
    }

    // 5. La copia, según por dónde salga.
    let hecho = match por_donde {
        Ruta::PorFichero { ruta } => copiar_el_directorio(
            &copia_del_repositorio,
            &acceso,
            &ruta,
            &nombre,
            &etiqueta,
            en_vivo,
        ),
        Ruta::PorContenedor {
            contenedor,
            orden,
            db_path,
        } => copiar_el_volcado(
            &mut copia_del_repositorio,
            &acceso,
            &contenedor,
            orden,
            db_path,
            &nombre,
            &etiqueta,
            en_vivo,
            ajustes,
            detector_de_produccion,
            lanzar_el_productor,
        ),
    };

    let Ok(hecho) = hecho else {
        return hecho.unwrap_err();
    };

    // 7. La retención, con los tres `keep_*` de la tarea. Un fallo **no cambia el resultado de la
    //    copia**: la copia ya está hecha y es correcta, y lo que hay que contar es que la copia
    //    está y la retención no. Por eso se registra y se sigue.
    en_vivo.accion(ACCION_RETENIENDO);
    en_vivo.publicar();

    if let Err(causa) = copia_del_repositorio.aplicar_retencion(&retencion) {
        // El motivo pasa por la red de siempre, y no es un adorno de simetría: la retención va
        // contra el repositorio, su causa es la de la biblioteca, y un error de un backend puede
        // llevar dentro la URL del destino con su credencial. Que este registro no acabe en la fila
        // no lo exime —un registro acaba en el informe de un fallo—, así que se registra el motivo
        // depurado y no la causa en crudo.
        let motivo = motivo_de_la_biblioteca(&causa.to_string(), &acceso);

        tracing::warn!(
            %etiqueta,
            %motivo,
            "la copia ha terminado bien y la retención ha fallado: lo que hay que mirar es la \
             retención, no la copia"
        );
    }

    Cierre::hecha(&hecho)
}

/// Lee la tarea de la ejecución, o el motivo por el que no está.
fn leer_la_tarea(contexto: &Contexto, job_id: &Uuid) -> Result<crate::db::entities::Tarea, String> {
    match contexto.en_la_base(contexto.dependencias.tareas.leer(job_id)) {
        Ok(Some(tarea)) => Ok(tarea),
        Ok(None) => Err(format!(
            "la tarea `{job_id}` ya no está: la ejecución se encoló para una fila que se ha \
             borrado entre el encolado y la ejecución"
        )),
        Err(causa) => Err(recortar(&format!(
            "la tarea `{job_id}` no se ha podido leer: {causa}"
        ))),
    }
}

/// Lee el target de la tarea, o el motivo por el que no está.
fn leer_el_target(
    contexto: &Contexto,
    target_id: &Uuid,
) -> Result<crate::db::entities::Target, String> {
    match contexto.en_la_base(contexto.dependencias.targets.leer(target_id)) {
        Ok(Some(target)) => Ok(target),
        Ok(None) => Err(format!(
            "el target `{target_id}` de la tarea ya no está: sin él no hay nada que copiar"
        )),
        Err(causa) => Err(recortar(&format!(
            "el target `{target_id}` no se ha podido leer: {causa}"
        ))),
    }
}

/// Lee el repositorio de la tarea, o el motivo por el que no está.
fn leer_el_repositorio(
    contexto: &Contexto,
    repository_id: &Uuid,
) -> Result<crate::db::entities::Repositorio, String> {
    match contexto.en_la_base(contexto.dependencias.repositorios.leer(repository_id)) {
        Ok(Some(repositorio)) => Ok(repositorio),
        Ok(None) => Err(format!(
            "el repositorio `{repository_id}` de la tarea ya no está: sin él no hay dónde copiar"
        )),
        Err(causa) => Err(recortar(&format!(
            "el repositorio `{repository_id}` no se ha podido leer: {causa}"
        ))),
    }
}

/// Copia un directorio del sistema de ficheros: **sin Docker, sin túnel y sin productor**.
///
/// Es el camino de un target de tipo `directory`, que va contra la ruta que el `compose` del §8
/// monta dentro del contenedor de Kesto. Que este camino no pase por Docker es lo que hace que un
/// directorio se copie aunque el socket del motor esté caído.
///
/// Su límite conocido —el archivado silencia con un aviso el fallo de lectura de un fichero
/// concreto y sigue— está escrito en el encabezado del módulo.
fn copiar_el_directorio(
    repositorio: &crate::rustic::Repositorio,
    acceso: &Acceso,
    ruta: &Path,
    nombre: &str,
    etiqueta: &str,
    en_vivo: &Arc<EnVivo>,
) -> Result<CopiaHecha, Cierre> {
    // Las rutas de la copia son las del `host_path` **tal cual**: son lo que el origen local lee y
    // lo que la instantánea declara contener. El nombre se informa igual aunque este camino no lo
    // use como ruta —`archivar_directorio` no archiva un nodo con él, archiva el árbol del
    // directorio—: la instantánea es la misma clase de cosa, y el nombre es el del volcado que esa
    // tarea produce, que es lo que hace que dos copias de la misma tarea se lean igual.
    let copia = Copia {
        rutas: vec![ruta.to_path_buf()],
        nombre: nombre.to_owned(),
        etiqueta: etiqueta.to_owned(),
        host: HOST_DEL_MOTOR.to_owned(),
        // La procedencia: una frase que dice qué se copió. **Nunca** el `argv` de Kesto, que es lo
        // que la biblioteca graba por su cuenta cuando el campo no se informa.
        comando: format!("copia del directorio {}", ruta.display()),
    };

    en_vivo.accion(ACCION_ARCHIVANDO);
    en_vivo.publicar();

    repositorio
        .archivar_directorio(&copia)
        .map_err(|causa| Cierre::fallida(motivo_de_la_biblioteca(&causa.to_string(), acceso)))
}

/// Copia un volcado: el `exec`, el túnel, el archivado y **las tres comprobaciones**.
///
/// El orden no es negociable y es el que fija el puente: el productor en su hilo, el archivado en
/// éste, la unión al final y, **después**, la consulta de la entrega. Un productor que corriera en
/// el hilo del archivado se bloquearía en su primer `enviar` en cuanto el canal se llenara,
/// esperando a un consumidor que estaría esperándole.
///
/// # Por qué lleva ocho parámetros, y por qué el `allow` se queda
///
/// Cada uno es un dato **distinto** de este camino y ninguno se puede deducir de otro: el
/// repositorio ya abierto, el acceso para redactar los motivos, el contenedor, la orden, el nombre
/// del nodo, la etiqueta de la tarea, el estado en vivo y los ajustes. Agruparlos en una estructura
/// sería una estructura que existe para callar a un lint —son datos de un solo uso que se pasan y se
/// sueltan aquí mismo—, y el día que alguien lea esa estructura tendría que reconstruir mentalmente
/// la firma que se quería evitar. **Comprobado**: quitando el `allow`, clippy avisa «this function
/// has too many arguments (8/7)», así que no es un atributo olvidado.
#[allow(clippy::too_many_arguments)]
fn copiar_el_volcado<D, L>(
    repositorio: &mut Repositorio,
    acceso: &Acceso,
    contenedor: &str,
    orden: Orden,
    db_path: Option<String>,
    nombre: &str,
    etiqueta: &str,
    en_vivo: &Arc<EnVivo>,
    ajustes: &Ajustes,
    detector: D,
    lanzador: L,
) -> Result<CopiaHecha, Cierre>
where
    D: Fn(&Orden, &[(String, String)]) -> Option<Box<dyn ChangeDetector>>,
    L: FnOnce(
        String,
        Duration,
        String,
        Orden,
        Option<String>,
        ProductorDelVolcado,
    ) -> Result<std::thread::JoinHandle<VueltaDelProductor>, String>,
{
    // El túnel, antes de archivar nada: es lo que da el avance del productor, que el motor publica
    // en vivo.
    let tunel = tunel_del_volcado(nombre.to_owned(), CAPACIDAD_DEL_CANAL, INACTIVIDAD_MAXIMA)
        .map_err(|causa| Cierre::fallida(recortar(&causa.to_string())))?;

    let TunelDelVolcado {
        origen,
        productor,
        entrega,
        avance,
    } = tunel;

    // El avance del productor se conecta aquí: hasta esta línea no había ningún productor del que
    // leer, y el panel se enteró igual porque las transiciones de estado se publican siempre.
    en_vivo.conectar_el_volcado(avance);

    let copia = Copia {
        // Un volcado es **un solo** nodo, y su nombre es el que el puente fabrica dentro del
        // árbol: declarar aquí otra cosa dejaría una instantánea que dice contener lo que no tiene.
        rutas: vec![PathBuf::from(nombre)],
        nombre: nombre.to_owned(),
        etiqueta: etiqueta.to_owned(),
        host: HOST_DEL_MOTOR.to_owned(),
        // La procedencia es la orden: lo que hace la copia. **No** lleva la contraseña —va por el
        // entorno del `exec`, que no se toca— y **no** es el `argv` de Kesto.
        comando: orden.cmd.join(" "),
    };

    // El manifest se calcula **antes** de archivar y antes de tocar la acción de archivado:
    // es lo que decide si los bytes del volcado se suben o la copia reutiliza la instantánea
    // anterior. Para un target sin detector de su motor no hay manifest y el archivado hace su
    // subida completa de siempre; si el detector falla, tampoco aborta la copia.
    // El host y el puerto se leen del proceso: los clientes de detección corren aquí, no dentro
    // del contenedor de la base, y no pueden adivinar la red. libpq toma los suyos de `PGHOST` y
    // `PGPORT`; los clientes MariaDB reciben `MYSQL_HOST` y `MYSQL_PORT` por la misma vía.
    let conexion = ["PGHOST", "PGPORT", "MYSQL_HOST", "MYSQL_PORT"]
        .iter()
        .filter_map(|clave| {
            std::env::var(clave)
                .ok()
                .map(|valor| ((*clave).to_owned(), valor))
        })
        .collect::<Vec<_>>();
    let detector = detector(&orden, &conexion);
    let manifiesto = detector
        .as_ref()
        .and_then(|detector| detector.change_manifest());
    if manifiesto.is_none() {
        avisar_degradacion(&orden, detector.is_some(), nombre);
    }

    en_vivo.accion(ACCION_EXTRAYENDO_EL_VOLCADO);
    en_vivo.publicar();

    // El productor, a su hilo, con **su** runtime: el `exec` y su drenaje tienen que compartir el
    // runtime del hilo que los lanza —medido: si ese runtime muere mientras se drena, el drenaje
    // falla con «A Tokio 1.x context was found, but it is being shutdown»— y con **dos** hilos de
    // trabajo, porque con uno solo cualquier otra tarea de ese runtime —empezando por el plazo que
    // el transporte pone alrededor de cada trozo— se queda sin poll mientras el cierre bloquea, y
    // entonces el plazo no puede vencer.
    let hilo_del_productor = lanzador(
        ajustes.socket_del_motor.clone(),
        ajustes.espera_del_motor,
        contenedor.to_owned(),
        orden,
        db_path,
        productor,
    )
    .map_err(|motivo| Cierre::fallida(recortar(&motivo)))?;

    en_vivo.accion(ACCION_ARCHIVANDO);
    en_vivo.publicar();

    let archivado = repositorio.archivar_volcado(&copia, &origen, manifiesto);

    // La unión **antes** de decidir nada: la entrega completa la marca el lector dentro del
    // archivado, y el código de salida solo lo tiene el hilo del productor.
    let vuelta = hilo_del_productor.join();

    let hecho = match archivado {
        Ok(hecho) => hecho,
        Err(causa) => {
            return Err(Cierre::fallida(motivo_de_la_biblioteca(
                &causa.to_string(),
                acceso,
            )));
        }
    };

    // En la rama «sin cambios» se crea una instantánea nueva que apunta al mismo árbol, así
    // que no hay ficheros nuevos que contar —pero el volcado se ha leído y entregado igual—.
    // Su identificador es propio, distinto del de la copia real, así que si el productor falla
    // se puede olvidar sin tocar el historial anterior.
    let sin_cambios = hecho.sin_cambios;
    let ficheros_entregados = if sin_cambios { 1 } else { hecho.ficheros };

    let resultado = match vuelta {
        Ok(Ok(resultado)) => resultado,
        // El productor llegó a su término con un error propio de la extracción: no hay hechos que
        // contar y su motivo —ya redactado y recortado en el hilo del productor, que es el que
        // tiene la orden— es el mejor que se puede guardar. Pero el archivado ya escribió su
        // instantánea, así que se olvida: una copia que no se da por buena no puede dejar su
        // instantánea en el repositorio.
        Ok(Err(motivo)) => {
            return Err(descartar_copia_fallida(
                || olvidar_la_instantanea(repositorio, &hecho.id),
                motivo,
            ));
        }
        // El hilo del productor se cayó con un pánico. No se publica su contenido —el texto de un
        // pánico es arbitrario y podría llevar cualquier cosa—, pero tampoco se calla. Y por lo
        // mismo que arriba, la instantánea que el archivado escribió se retira.
        Err(_) => {
            return Err(descartar_copia_fallida(
                || olvidar_la_instantanea(repositorio, &hecho.id),
                recortar(
                    "el hilo que extraía el volcado se ha caído sin dejar hechos: la copia no se \
                     puede dar por buena",
                ),
            ));
        }
    };

    // ⚠️ Aquí está la condición de éxito, y **no** es el `Ok` del archivado —que ya se tiene y no
    // se mira—: el archivado silencia el error del lector, sigue y guarda la instantánea sin el
    // volcado dentro, y en el peor caso medido sin una sola línea de aviso. Heredar ese `Ok` da
    // por buena una copia que existe, ocupa sitio y no se puede restaurar.
    match el_volcado_se_entrego(entrega.completa(), resultado.codigo, ficheros_entregados) {
        Ok(()) => Ok(hecho),
        // La copia no se da por buena y su instantánea ya está escrita: se olvida de mejor
        // esfuerzo y el cierre conserva el motivo del volcado.
        Err(fallo) => Err(descartar_copia_fallida(
            || olvidar_la_instantanea(repositorio, &hecho.id),
            motivo_del_fallo(fallo, &resultado, ficheros_entregados),
        )),
    }
}

/// El cierre de una copia que **no** se da por buena después de que el archivado ya escribiera su
/// instantánea.
///
/// Olvida esa instantánea —de **mejor esfuerzo**— y devuelve el fallo **original**. El olvido no
/// decide el veredicto: si falla, se registra y la ejecución acaba igualmente en `failed` por lo
/// que de verdad pasó. La razón está en el requisito: el fallo que importa —y el que el operador
/// tiene que leer— es el de la copia, y convertir «no pude limpiar» en un error que oculta «no
/// pude copiar» sería peor que el residuo, que una purga posterior se llevará. Y un pánico aquí
/// se llevaría por delante al hilo del trabajador, que tiene que seguir con la siguiente copia.
///
/// # Por qué el olvido entra como cierre y no como repositorio
///
/// El olvido es lo único que este cierre necesita del mundo, y recibirlo como `FnOnce` —en vez de
/// un [`Repositorio`]— es lo que hace la función **pura**: se puede probar que el motivo sobrevive
/// a un fallo del olvido y que no se entra en pánico sin un repositorio de verdad y, con él, sin
/// Docker. Quien llama le pasa el `olvidar_instantanea` del repositorio ya abierto.
///
/// [`Repositorio`]: crate::rustic::Repositorio
fn descartar_copia_fallida<F>(olvidar: F, motivo: String) -> Cierre
where
    F: FnOnce() -> Result<(), String>,
{
    // El olvido va primero y su fallo **no** toca `motivo`: lo único que puede hacer aquí es dejar
    // constancia en el registro —donde el operador lo verá— de que, además de que la copia falló,
    // quedó un residuo. El texto del fallo es el del módulo de la biblioteca, compuesto con
    // `display_log`, que no lleva material de clave.
    if let Err(fallo_del_olvido) = olvidar() {
        tracing::warn!(
            motivo = %fallo_del_olvido,
            "no se ha podido retirar la instantánea de una copia que no se ha dado por buena: \
             queda como residuo hasta la próxima purga"
        );
    }

    Cierre::fallida(motivo)
}

/// Olvida, de **mejor esfuerzo**, la instantánea que el archivado escribió para una copia que no se
/// ha dado por buena.
///
/// Es la única cosa que hace falta para cerrar una copia fallida, y por eso los tres desenlaces de
/// [`copiar_el_volcado`] la comparten en vez de repetir la misma clausura: el cierre la recibe como
/// [`FnOnce`] —lo que mantiene a [`descartar_copia_fallida`] pura— y aquí se le da el repositorio ya
/// abierto y el identificador en hex de la instantánea.
///
/// El error de la biblioteca se aplancha a [`String`] con `to_string`, que es lo que
/// [`descartar_copia_fallida`] consume, y **no** lleva material de clave: es el texto compuesto con
/// `display_log` del módulo de la biblioteca.
fn olvidar_la_instantanea(repositorio: &Repositorio, id: &str) -> Result<(), String> {
    repositorio
        .olvidar_instantanea(id)
        .map_err(|causa| causa.to_string())
}

/// Lanza el hilo del productor, que es quien conduce el `exec`.
///
/// Devuelve el `JoinHandle` o el motivo por el que no se pudo lanzar. El hilo se lleva la orden,
/// el nombre del contenedor, el socket y el productor del puente: **nada** de eso se queda aquí.
///
/// # El runtime es de este hilo, y por eso se construye dentro
///
/// El productor necesita un runtime para drenar el `stream` del `exec`, y **no** puede usar el de
/// la aplicación: lo que hace es bloquearse esperando hueco en un canal acotado —la contrapresión
/// del puente—, y un `block_on` sobre el runtime que atiende las peticiones HTTP detendría el hilo
/// que despacha y, con él, el resto de la aplicación. Así que el hilo construye el suyo, lo usa
/// para todo el volcado y muere con él.
/// Los motores que pueden deduplicar por manifest, aunque una orden concreta no permita
/// construir el detector —un volcado global, por ejemplo—.
fn motor_con_detector(orden: &Orden) -> bool {
    matches!(
        orden.cmd.first().map(String::as_str),
        Some("pg_dump" | "pg_dumpall" | "mariadb-dump" | "mysqldump")
    )
}

/// Avisa de la degradación solo cuando el motor prometía dedup.
///
/// Un directorio o cualquier otro target sin detector nunca la prometió: callarse es lo
/// correcto. Un PostgreSQL o un MySQL con detector imposible —global, sin base— sí tiene que
/// decir por qué se archiva sin manifest, porque el operador esperaba la dedup.
fn avisar_degradacion(orden: &Orden, habia_detector: bool, nombre: &str) {
    if habia_detector || motor_con_detector(orden) {
        tracing::warn!(
            %nombre,
            "no se ha podido calcular el manifest: se archiva con subida completa"
        );
    }
}

/// El detector de producción: el motor de la orden, con la configuración de su cliente.
///
/// PostgreSQL toma el entorno de libpq del proceso; MariaDB reutiliza el usuario, la base y la
/// contraseña de la propia orden de volcado, sin meter la credencial en `argv`.
fn detector_de_produccion(
    orden: &Orden,
    conexion: &[(String, String)],
) -> Option<Box<dyn ChangeDetector>> {
    if let Some(detector) = PostgresChangeDetector::desde_la_orden(orden, conexion) {
        return Some(Box::new(detector) as Box<dyn ChangeDetector>);
    }
    MysqlChangeDetector::desde_la_orden(orden, conexion)
        .map(|detector| Box::new(detector) as Box<dyn ChangeDetector>)
}

fn lanzar_el_productor(
    socket: String,
    espera: Duration,
    contenedor: String,
    orden: Orden,
    db_path: Option<String>,
    productor: ProductorDelVolcado,
) -> Result<std::thread::JoinHandle<VueltaDelProductor>, String> {
    std::thread::Builder::new()
        .name(format!("kesto-volcado-{contenedor}"))
        .spawn(move || producir(socket, espera, contenedor, orden, db_path, productor))
        .map_err(|causa| format!("no se ha podido lanzar el hilo del volcado: {causa}"))
}

/// Lo que devuelve el hilo del productor: los hechos, o el motivo por el que no los hay.
///
/// El motivo es un [`String`] y no el error de la extracción porque cruza un `join`, que no admite
/// otra cosa; y se construye con la red de siempre —recorte y redacción— para que lo que se guarde
/// en la fila no lleve credenciales ni texto de más.
type VueltaDelProductor = Result<Resultado, String>;

/// Conduce el volcado: **aquí** se construye el runtime del productor y aquí se drena el `exec`.
///
/// El cliente se construye **dentro** de este runtime y **por ejecución**, y las dos cosas son
/// deliberadas: el `exec` y su drenaje tienen que compartir el runtime del hilo que los lanza
/// —está medido—, y este runtime es de la ejecución y muere con ella. El precio, que hay que
/// saber: no hay agrupador de conexiones compartido entre copias. Lo que se gana: que una copia no
/// pueda dejar el runtime de la aplicación esperando a nada.
fn producir(
    socket: String,
    espera: Duration,
    contenedor: String,
    orden: Orden,
    db_path: Option<String>,
    productor: ProductorDelVolcado,
) -> VueltaDelProductor {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(causa) => {
            return Err(recortar(&format!(
                "no se ha podido crear el runtime del volcado: {causa}"
            )));
        }
    };

    runtime.block_on(async move {
        let cliente =
            Cliente::conectar(&socket, espera).map_err(|causa| recortar(&causa.to_string()))?;

        volcar(
            &cliente,
            &contenedor,
            &orden,
            db_path.as_deref(),
            productor,
            INACTIVIDAD_MAXIMA,
        )
        .await
        .map_err(|causa| motivo_del_volcado(&causa, &orden))
    })
}

/// El techo de los contadores que se escriben en la fila.
///
/// Las columnas del §3 son `INTEGER` y lo que se cuenta son bytes, así que la conversión desde
/// `u64` es real y no formal: un `as i64` sobre un valor por encima del máximo daría un número
/// **negativo** —un contador que dice que la copia procesó bytes al revés—, que es peor que un
/// techo. El techo es inalcanzable en la práctica —nueve exabytes— y aun así está escrito, porque
/// el día que se alcance el problema no es el número grande: es el signo.
fn como_entero(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// El nombre del nodo y del fichero de un volcado, saneado a partir del nombre del target.
///
/// # Por qué se sanea
///
/// El nombre hace de vez de **dos** cosas a la vez: es el `path` de la entrada que se le entrega a
/// la biblioteca y el nombre del nodo dentro del árbol de la instantánea. Y un nombre de target lo
/// escribe un operador, así que puede traer un espacio, un paréntesis o una barra. Con un
/// separador dentro, el nombre deja de ser un nombre y pasa a ser un camino —la entrada se
/// partiría en trozos y el nodo llevaría un separador dentro de su propio nombre—, de modo que la
/// instantánea declararía contener algo que no tiene: el mismo fallo que el resto del módulo evita,
/// en versión de metadatos.
///
/// Lo que no sea letra, dígito, `.`, `-` o `_` se sustituye por `_`, y se le añade la extensión
/// `.sql`. Solo ASCII: el nombre acaba dentro de una instantánea que leen otras herramientas, y un
/// nombre en ASCII no plantea ninguna pregunta de codificación.
///
/// Un nombre que no deje ni un carácter —o que sea de solo espacios— no puede quedarse vacío: un
/// camino vacío es un **pánico** dentro de la biblioteca, no un error devuelto. En ese caso se usa
/// [`NOMBRE_DE_VOLCADO_POR_DEFECTO`]. No se recorta por dentro nada más: recortar el nombre de un
/// target sería cambiar en silencio lo que el operador escribió.
fn nombre_del_volcado(del_target: &str) -> String {
    let saneado: String = del_target
        .chars()
        .map(|caracter| {
            if caracter.is_ascii_alphanumeric() || matches!(caracter, '.' | '-' | '_') {
                caracter
            } else {
                '_'
            }
        })
        .collect();

    let base = if saneado.is_empty() {
        NOMBRE_DE_VOLCADO_POR_DEFECTO
    } else {
        &saneado
    };

    format!("{base}.sql")
}

/// Por qué **no** se dio por bueno un volcado.
///
/// Es un enumerado y no un `bool` porque cada desenlace nombra una cosa distinta y el motivo que
/// acaba en la fila tiene que decir cuál: «no se entregó entero» manda a mirar el contenedor,
/// «salió con 3» a mirar el comando, y «no llegó al árbol» a mirar el archivado. Un `false` a
/// secas obligaría al operador a adivinar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FalloDelVolcado {
    /// El productor cerró el canal sin declarar el final, o el lector no llegó a él.
    NoSeEntregoEntero,
    /// El proceso de extracción salió con un código distinto de cero.
    ElProcesoFallo {
        /// El código con el que salió.
        codigo: i32,
    },
    /// El archivado terminó sin error y la instantánea **no tiene** el volcado dentro.
    SinElVolcadoDentro,
}

/// **La condición de éxito de un volcado**, que no se hereda del archivado.
///
/// Las tres comprobaciones, y el porqué de cada una:
///
/// 1. **`entrega_completa`**: el único sitio del sistema que sabe si el volcado llegó entero es la
///    señal del puente. Medido: el error del lector **no** sirve de señal —la biblioteca lo
///    descarta con un aviso y `archive()` devuelve `Ok` igualmente—, así que sin esto un volcado
///    que murió a mitad y una copia buena son indistinguibles desde fuera.
/// 2. **`codigo == 0`**: el proceso de extracción tiene que haber salido bien. Es lo que ata la
///    condición al éxito del comando y no a «el archivado no se quejó».
/// 3. **`ficheros >= 1`**: la instantánea tiene que tener el volcado dentro. De los dos números
///    que el archivado cuenta, este es el que sirve, y está medido en las dos direcciones: un
///    volcado truncado deja `0` ficheros —el archivado descarta la entrada que falló— y uno
///    legítimamente vacío deja `1` con `bytes == 0`. `bytes` **no** sirve: vale `0` en los dos
///    casos, así que no distingue un fallo de un éxito, y una base vacía produce un volcado vacío
///    perfectamente bueno.
///
/// Y **ninguna de las tres es el `Ok` del archivado**, que es el fallo que este módulo existe para
/// no cometer.
fn el_volcado_se_entrego(
    entrega_completa: bool,
    codigo: i32,
    ficheros: u64,
) -> Result<(), FalloDelVolcado> {
    if !entrega_completa {
        return Err(FalloDelVolcado::NoSeEntregoEntero);
    }

    if codigo != 0 {
        return Err(FalloDelVolcado::ElProcesoFallo { codigo });
    }

    if ficheros < 1 {
        return Err(FalloDelVolcado::SinElVolcadoDentro);
    }

    Ok(())
}

/// El motivo que se guarda por un volcado que no se dio por bueno.
///
/// El motivo del contenedor entra tal cual **porque ya viene depurado**: lo construye
/// [`volcar`] con `motivo_para_guardar`, que quita los valores del entorno antes de recortar. Aquí
/// solo queda recortar el conjunto, y por eso no hace falta una orden con la que redactar —la
/// única orden de esta copia viajó al hilo del productor con el volcado—.
fn motivo_del_fallo(fallo: FalloDelVolcado, resultado: &Resultado, ficheros: u64) -> String {
    let que_paso = match fallo {
        // El código de salida entra aquí cuando no es cero, y no es un adorno: el desenlace más
        // frecuente de un volcado que no se entrega entero es justo ése —el proceso falla, el
        // productor se suelta sin declarar el final y el puente lee el cierre como truncado—, y
        // decir «no se entregó entero» sin decir con qué código salió obligaría al operador a
        // mirar el contenedor para averiguar algo que el motor ya sabe.
        FalloDelVolcado::NoSeEntregoEntero if resultado.codigo != 0 => format!(
            "el volcado no se entregó entero —el comando de extracción salió con el código {}—: \
             puede estar truncado, y archivarlo daría por buena una copia incompleta",
            resultado.codigo
        ),
        FalloDelVolcado::NoSeEntregoEntero => {
            "el volcado no se entregó entero: puede estar truncado, y archivarlo daría por buena \
             una copia incompleta"
                .to_owned()
        }
        FalloDelVolcado::ElProcesoFallo { codigo } => {
            format!("el comando de extracción salió con el código {codigo}")
        }
        FalloDelVolcado::SinElVolcadoDentro => format!(
            "la instantánea no tiene el volcado dentro: el archivado contó {ficheros} ficheros"
        ),
    };

    // El motivo del contenedor es la última frase que escribió antes de fallar y la que más ayuda
    // a diagnosticar. Vacío no deja un «el contenedor dijo:» colgando: eso se leería como que sí
    // dijo algo.
    let lo_que_dijo = resultado.motivo_del_contenedor.trim();
    if lo_que_dijo.is_empty() {
        return recortar(&que_paso);
    }

    recortar(&format!("{que_paso}; el contenedor dijo: {lo_que_dijo}"))
}

/// El motivo de un fallo de la extracción, listo para guardarse.
///
/// Se pasa por la red completa —redacción y recorte— y no solo por el recorte porque aquí **sí**
/// hay una orden con la que redactar: el `stderr` que la extracción acumuló ya viene depurado,
/// pero el error del transporte puede llevar dentro el nombre del socket y el contenedor, así que
/// una segunda pasada por la red es lo que evita que el día que algo cambie en la extracción el
/// valor acabe en la fila.
fn motivo_del_volcado(causa: &ErrorDeExtraccion, orden: &Orden) -> String {
    motivo_para_guardar(causa.to_string().into_bytes(), orden)
}

/// El motivo de un error de la biblioteca, listo para guardarse.
///
/// La razón de pasarlo por la red no es teórica: medido en el módulo del repositorio, el motivo de
/// un fallo del destino es el `display_log()` de la biblioteca, y un error de un backend puede
/// llevar dentro la URL del destino con su credencial. Se guarda en una columna que el panel
/// muestra, así que es texto que viene de fuera y se trata como tal.
///
/// Lo usa también la fachada del motor —`super`, el alta de un repositorio y el listado de sus
/// instantáneas—, que devuelve el mismo motivo ya depurado: es una red, y una sola.
///
/// El [`Orden`] que se construye aquí **no se ejecuta**: es la forma que tiene este crate de
/// nombrar un conjunto de valores que no pueden aparecer en un texto, y los dos valores que hay
/// que quitar de un motivo del repositorio son exactamente sus dos secretos. Su `Debug` publica
/// los nombres y nunca los valores, así que ni un registro de esta línea los saca.
pub(super) fn motivo_de_la_biblioteca(texto: &str, acceso: &Acceso) -> String {
    let a_quitar = Orden {
        cmd: Vec::new(),
        env: vec![
            format!("secret_access_key={}", acceso.secret_access_key.expose()),
            format!("passphrase={}", acceso.passphrase.expose()),
        ],
    };

    motivo_para_guardar(texto.as_bytes().to_vec(), &a_quitar)
}

/// Cómo acabó una ejecución, listo para escribirse en su fila.
struct Cierre {
    /// El estado final: `success` o `failed`, nunca otro.
    estado: Estado,
    /// El identificador de la instantánea, cuando la hubo.
    snapshot_id: Option<String>,
    /// El motivo, cuando falló. Ya **recortado y sin credenciales**.
    motivo: Option<String>,
    /// Aviso no fatal: la copia salió bien pero algo del alrededor —reiniciar un
    /// contenedor— no. Se guarda en `error_message` y se publica en el evento.
    aviso: Option<String>,
}

impl Cierre {
    /// Una copia que se dio por buena.
    fn hecha(hecho: &CopiaHecha) -> Self {
        Self {
            estado: Estado::Success,
            snapshot_id: Some(hecho.id.clone()),
            motivo: None,
            aviso: None,
        }
    }

    /// Una copia que no se dio por buena, con su motivo.
    fn fallida(motivo: String) -> Self {
        Self {
            estado: Estado::Failed,
            snapshot_id: None,
            motivo: Some(motivo),
            aviso: None,
        }
    }

    /// Añade un aviso no fatal, recortado para el panel.
    fn con_aviso(mut self, aviso: Option<String>) -> Self {
        self.aviso = aviso.map(|texto| recortar(&texto));
        self
    }
}

/// Los tres números que un aviso de progreso lleva, ya resueltos.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cifras {
    /// Los bytes que han salido de la extracción.
    procesados: u64,
    /// Los bytes que el archivador ha leído.
    subidos: u64,
    /// El porcentaje, solo cuando hay un total conocido y mayor que cero.
    percentage: Option<f64>,
}

impl Cifras {
    /// Las cifras de una ejecución de la que no se ha medido nada.
    const fn nada() -> Self {
        Self {
            procesados: 0,
            subidos: 0,
            percentage: None,
        }
    }
}

/// El progreso acumulado de una ejecución, tal y como lo va contando el gancho.
#[derive(Debug)]
struct Avance {
    /// El total que el gancho declaró, si lo declaró.
    ///
    /// Medido: un volcado por `stdout` **no recibe nunca** un `set_length` en su barra de bytes, así
    /// que aquí se queda en `None` para todo un volcado, y eso es lo correcto y no un hueco: un
    /// porcentaje sin denominador es una cifra inventada pintada como una barra de progreso.
    total: Option<u64>,
    /// Los bytes que el gancho ha ido sumando.
    subidos: u64,
    /// Cuándo se publicó el último aviso.
    ultimo_aviso: Instant,
    /// Cuántos bytes se habían sumado en el último aviso.
    ///
    /// Se guarda el valor y no un contador de bytes desde el aviso: la condición del umbral es
    /// `subidos - bytes_del_ultimo_aviso >= UMBRAL_DE_AVISO`, y llevarlo así no puede desviarse por
    /// un aviso que no llegara.
    bytes_del_ultimo_aviso: u64,
}

/// El estado de una ejecución **en curso**: lo que hace falta para publicar su avance.
///
/// Vive dentro de un [`Arc`] porque lo comparten el hilo del trabajador —que cambia la acción y
/// publica las transiciones— y el archivado, que llama al gancho **en el mismo hilo** y desde ahí
/// publica el avance. Los candados son de grano fino y **ninguno se mantiene mientras se publica**:
/// publicar vuelve a entrar a leer las cifras, y hacerlo con un candado tomado sería un bloqueo
/// consigo mismo.
struct EnVivo {
    /// El hub por el que sale todo.
    hub: Hub,
    /// La ejecución de la que habla cada aviso.
    execution_id: Uuid,
    /// Su tarea.
    job_id: Uuid,
    /// El avance del productor, cuando esta copia es un volcado de flujo.
    ///
    /// Nace en `None` y lo conecta el camino del contenedor en cuanto construye su túnel. Para un
    /// directorio no habrá ninguno —ahí los bytes procesados son el total que el origen declara—, y
    /// antes de que el túnel exista tampoco: las barras del motor se construyen al abrir el
    /// repositorio, que es antes de que haya productor.
    volcado: Mutex<Option<AvanceDelVolcado>>,
    /// Qué está haciendo la ejecución ahora mismo.
    accion: Mutex<&'static str>,
    /// Lo que el gancho ha contado hasta ahora.
    avance: Mutex<Avance>,
}

impl EnVivo {
    /// El estado de una ejecución recién puesta en `running`.
    fn nueva(contexto: &Contexto, fila: &Ejecucion) -> Self {
        Self {
            hub: contexto.hub.clone(),
            execution_id: fila.id,
            job_id: fila.job_id,
            volcado: Mutex::new(None),
            accion: Mutex::new(ACCION_ENCOLADA),
            avance: Mutex::new(Avance {
                total: None,
                subidos: 0,
                ultimo_aviso: Instant::now(),
                bytes_del_ultimo_aviso: 0,
            }),
        }
    }

    /// Un estado en vivo sin motor ni base: para la prueba del cable del detector.
    ///
    /// El hub no tiene suscriptores y los identificadores son nulos; lo único que se mide es
    /// qué manifest llega al archivado, no qué eventos se publican.
    #[cfg(test)]
    fn de_prueba() -> Arc<Self> {
        Arc::new(Self {
            hub: Hub::nuevo(),
            execution_id: Uuid::nil(),
            job_id: Uuid::nil(),
            volcado: Mutex::new(None),
            accion: Mutex::new(ACCION_ENCOLADA),
            avance: Mutex::new(Avance {
                total: None,
                subidos: 0,
                ultimo_aviso: Instant::now(),
                bytes_del_ultimo_aviso: 0,
            }),
        })
    }

    /// Las barras del motor que informan a **esta** ejecución.
    ///
    /// El cierre captura el `Arc` del estado en vivo, que es lo que permite que el gancho —que la
    /// biblioteca llama desde el hilo del archivado— publique sin saber nada del motor.
    fn barras_de_esta_ejecucion(self: &Arc<Self>) -> BarrasDelMotor {
        let en_vivo = Arc::clone(self);

        BarrasDelMotor::nuevas(Arc::new(move |aviso: AvisoDeProgreso| {
            en_vivo.al_avisar(aviso);
        }))
    }

    /// Conecta el avance del productor del volcado.
    fn conectar_el_volcado(&self, avance: AvanceDelVolcado) {
        *candado(&self.volcado) = Some(avance);
    }

    /// Cambia la acción que se está publicando.
    fn accion(&self, accion: &'static str) {
        *candado(&self.accion) = accion;
    }

    /// Los tres números del aviso, tal y como están ahora.
    ///
    /// `bytes_processed` sale de donde de verdad se mide, y no es el mismo sitio para las dos
    /// clases de origen: para un volcado es la cuenta del **productor** —lo que ha salido del
    /// `exec`— y para un directorio es el **total** que su origen declara, que es lo que el §5 mide.
    /// Con un `inc` sin `set_length` el total no se conoce y no se inventa: se cuenta lo leído.
    fn cifras(&self) -> Cifras {
        let avance = candado(&self.avance);
        let del_volcado = candado(&self.volcado).clone();

        let subidos = avance.subidos;
        let total = avance.total;
        let procesados = match del_volcado {
            Some(volcado) => volcado.bytes(),
            None => total.unwrap_or(subidos),
        };

        // Nulo cuando no hay total, y nulo cuando el total es cero: un directorio vacío no tiene
        // nada que proporcionar, y un `0 %` o un `100 %` inventados serían una barra sobre una
        // cifra falsa.
        //
        // Y acotado a `100`, que no es una precaución de más: el total es un **pre-escaneo** —lo
        // que el origen medía al empezar— mientras que lo que se cuenta son los bytes **leídos**,
        // así que un fichero que crezca durante la copia —el caso normal de un directorio con un
        // registro abierto, que es justo uno de los targets de esta herramienta— hace que la cuenta
        // supere al total. Pasarse no es un error de cuentas: es una carrera con el fichero que
        // crece, y el contrato del §5 promete «un número entre `0` y `100`».
        let percentage = match total {
            Some(total) if total > 0 => {
                Some((100.0 * subidos as f64 / total as f64).clamp(0.0, 100.0))
            }
            _ => None,
        };

        Cifras {
            procesados,
            subidos,
            percentage,
        }
    }

    /// El evento del estado que se le pida, con las cifras de ahora mismo.
    fn evento(&self, estado: Estado, accion: &str) -> EventoDeEjecucion {
        let cifras = self.cifras();

        EventoDeEjecucion {
            execution_id: self.execution_id,
            job_id: self.job_id,
            status: estado,
            bytes_processed: cifras.procesados,
            bytes_uploaded: cifras.subidos,
            percentage: cifras.percentage,
            current_action: accion.to_owned(),
        }
    }

    /// Publica un avance de la ejecución **en curso**.
    fn publicar(&self) {
        let accion = *candado(&self.accion);

        self.hub.publicar(self.evento(Estado::Running, accion));
    }

    /// Recibe un aviso del gancho del archivador y decide si merece publicarse.
    ///
    /// El ritmo es el del contrato y está en dos constantes de arriba: ni un evento por trozo —un
    /// volcado de 20 MB son doce mil trozos— ni un evento por minuto. Se publica cuando han pasado
    /// [`UMBRAL_DE_AVISO`] bytes desde el último aviso **o** cuando ha pasado
    /// [`INTERVALO_MINIMO_DE_AVISO`] con algo nuevo; lo segundo, porque un volcado de poco caudal
    /// dejaría el panel congelado. Las transiciones de estado se publican aparte y siempre.
    fn al_avisar(&self, aviso: AvisoDeProgreso) {
        let toca = {
            let mut avance = candado(&self.avance);

            match aviso {
                AvisoDeProgreso::TotalDeBytes(total) => avance.total = Some(total),
                AvisoDeProgreso::Bytes(bytes) => {
                    avance.subidos = avance.subidos.saturating_add(bytes);
                }
                // El final de la operación de bytes no cambia ninguna cifra: lo que se publica al
                // final de una copia lo publica el cierre de la ejecución, con su estado.
                AvisoDeProgreso::FinDeBytes => {}
            }

            let nuevos = avance.subidos > avance.bytes_del_ultimo_aviso;
            let por_bytes =
                avance.subidos.saturating_sub(avance.bytes_del_ultimo_aviso) >= UMBRAL_DE_AVISO;
            let por_tiempo = nuevos && avance.ultimo_aviso.elapsed() >= INTERVALO_MINIMO_DE_AVISO;

            if por_bytes || por_tiempo {
                avance.ultimo_aviso = Instant::now();
                avance.bytes_del_ultimo_aviso = avance.subidos;
            }

            por_bytes || por_tiempo
        };

        // Publicar **fuera** del candado: `publicar` vuelve a entrar en `cifras`.
        if toca {
            self.publicar();
        }
    }
}

/// Toma un candado **sin entrar en pánico** si otro hilo se cayó teniéndolo tomado.
///
/// Es la misma decisión que la del puente de `src/rustic`: el dato de dentro sigue siendo tan
/// válido como era —un `Option` y tres contadores—, y un motor no se cae por el pánico de otro.
fn candado<T>(candado: &Mutex<T>) -> MutexGuard<'_, T> {
    match candado.lock() {
        Ok(guardado) => guardado,
        Err(veneno) => veneno.into_inner(),
    }
}

/// Las dos operaciones del transporte que el backup necesita alrededor de la copia.
///
/// Se separan en un trait **solo** para que las pruebas puedan sustituir el motor de
/// contenedores por un testigo que anote las llamadas. En producción la implementación es
/// [`ControlDelCliente`], que entra en el runtime de la aplicación para las dos operaciones
/// asíncronas; en las pruebas no hace falta ningún runtime ni ningún socket.
trait ControlDeContenedores {
    /// Detiene un contenedor y devuelve el motivo si no se pudo.
    fn detener(&self, contenedor: &str) -> Result<(), String>;
    /// Detiene un contenedor declarando el target de la copia, para que el motor
    /// pueda excluirlo aunque no figure en su lista global.
    fn detener_con(&self, contenedor: &str, _objetivo: Option<&str>) -> Result<(), String> {
        self.detener(contenedor)
    }
    /// Estado actual del contenedor, vuelto a preguntar al motor en la ejecución.
    fn estado(&self, _contenedor: &str) -> Result<String, String> {
        Ok("running".to_owned())
    }
    /// Arranca un contenedor y devuelve el motivo si no se pudo.
    fn arrancar(&self, contenedor: &str) -> Result<(), String>;
}

/// El control real: el cliente del motor, conducido desde el hilo del trabajador.
struct ControlDelCliente<'a> {
    contexto: &'a Contexto,
    cliente: Cliente,
}

impl ControlDeContenedores for ControlDelCliente<'_> {
    fn detener(&self, contenedor: &str) -> Result<(), String> {
        self.contexto
            .en_la_base(self.cliente.stop_container(contenedor))
            .map_err(|causa| causa.to_string())
    }

    fn detener_con(&self, contenedor: &str, objetivo: Option<&str>) -> Result<(), String> {
        self.contexto
            .en_la_base(self.cliente.stop_container_con_target(contenedor, objetivo))
            .map_err(|causa| causa.to_string())
    }

    fn estado(&self, contenedor: &str) -> Result<String, String> {
        let objetivo = contenedor.trim_start_matches('/').to_owned();
        let catalogo = self
            .contexto
            .en_la_base(self.cliente.listar_contenedores())
            .map_err(|causa| causa.to_string())?;
        Ok(catalogo
            .into_iter()
            .find(|entry| entry.nombre.trim_start_matches('/') == objetivo)
            .map(|entry| entry.estado)
            .unwrap_or_else(|| "absent".to_owned()))
    }

    fn arrancar(&self, contenedor: &str) -> Result<(), String> {
        self.contexto
            .en_la_base(self.cliente.start_container(contenedor))
            .map_err(|causa| causa.to_string())
    }
}

/// Reinicia un contenedor, deja constancia del error y devuelve el aviso a quien propaga el fallo.
fn reiniciar_contenedor(control: &dyn ControlDeContenedores, contenedor: &str) -> Option<String> {
    if let Err(causa) = control.arrancar(contenedor) {
        tracing::error!(
            contenedor = %contenedor,
            error = %causa,
            "no se ha podido reiniciar el contenedor: revertirlo manualmente"
        );
        return Some(format!("`{contenedor}`: {causa}"));
    }
    None
}

/// Detiene los contenedores de una copia, rechazando el target y la infraestructura.
fn detener_contenedores_en_copia<'a>(
    control: &dyn ControlDeContenedores,
    contenedores: &'a [String],
    objetivo: Option<&str>,
) -> Result<Vec<&'a str>, String> {
    let mut candidatos = Vec::new();
    for contenedor in contenedores {
        let excluido = crate::ipc::INFRAESTRUCTURA.contains(&contenedor.as_str())
            || objetivo == Some(contenedor.as_str());
        if !excluido && !candidatos.contains(&contenedor.as_str()) {
            candidatos.push(contenedor.as_str());
        }
    }
    detener_contenedores_impl(control, candidatos, objetivo)
}

/// Detiene los contenedores indicados y devuelve prestados los que se han detenido.
#[cfg(test)]
fn detener_contenedores<'a>(
    control: &dyn ControlDeContenedores,
    contenedores: &'a [String],
) -> Result<Vec<&'a str>, String> {
    detener_contenedores_impl(
        control,
        contenedores.iter().map(String::as_str).collect(),
        None,
    )
}

fn detener_contenedores_impl<'a>(
    control: &dyn ControlDeContenedores,
    contenedores: Vec<&'a str>,
    objetivo: Option<&str>,
) -> Result<Vec<&'a str>, String> {
    let mut detenidos = Vec::new();

    for contenedor in contenedores {
        match control.detener_con(contenedor, objetivo) {
            Ok(()) => detenidos.push(contenedor),
            Err(causa) => {
                let avisos: Vec<_> = detenidos
                    .iter()
                    .filter_map(|ya_detenido| reiniciar_contenedor(control, ya_detenido))
                    .collect();
                let mut motivo = format!(
                    "no se pudo detener el contenedor `{contenedor}` antes del backup: {causa}"
                );
                if !avisos.is_empty() {
                    motivo.push_str(
                        "; además, no se han podido reiniciar todos los contenedores ya detenidos: ",
                    );
                    motivo.push_str(&avisos.join("; "));
                }
                return Err(motivo);
            }
        }
    }

    Ok(detenidos)
}

/// Guardia que reinicia los contenedores registrados **al soltarse**, pase lo que pase.
///
/// Existe para el desenlace que el camino normal no alcanza: un pánico dentro de `correr`.
/// `cola.rs` recoge ese pánico y marca la fila como fallida, pero el lazo de reinicio de
/// `copiar_con_contenedores` ya no se ejecuta. El `Drop`, en cambio, corre durante el unwind.
struct GuardiaDeContenedores<'a, C: ControlDeContenedores + ?Sized> {
    control: &'a C,
    /// `None` cuando ya se han reiniciado: evita hacerlo dos veces en el camino normal.
    detenidos: Option<Vec<&'a str>>,
}

impl<'a, C: ControlDeContenedores + ?Sized> GuardiaDeContenedores<'a, C> {
    fn nuevo(control: &'a C, detenidos: Vec<&'a str>) -> Self {
        Self {
            control,
            detenidos: Some(detenidos),
        }
    }

    /// Reinicia ahora y devuelve un aviso si alguno no volvió.
    fn reiniciar(&mut self) -> Option<String> {
        let detenidos = self.detenidos.take()?;
        let mut fallos = Vec::new();
        for contenedor in detenidos {
            if let Err(causa) = self.control.arrancar(contenedor) {
                fallos.push(format!("`{contenedor}`: {causa}"));
            }
        }
        (!fallos.is_empty()).then(|| {
            format!(
                "la copia terminó, pero no se han podido reiniciar todos los contenedores: {}",
                fallos.join("; ")
            )
        })
    }
}

impl<C: ControlDeContenedores + ?Sized> Drop for GuardiaDeContenedores<'_, C> {
    fn drop(&mut self) {
        if let Some(aviso) = self.reiniciar() {
            tracing::error!(%aviso, "reinicio de contenedores al soltar la guardia de la ejecución");
        }
    }
}

#[cfg(test)]
mod tests_de_contenedores {
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::time::Duration;

    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::{
        Cierre, Contexto, ControlDeContenedores, CopiaHecha, Ejecucion, Estado,
        detener_contenedores, ejecutar_con, reiniciar_contenedor,
    };
    use crate::db::entities::{
        AltaDeEjecucion, AltaDeRepositorio, AltaDeTarea, AltaDeTarget, TipoDeTarget,
    };
    use crate::secret::SecretString;
    use crate::state::EstadoDeBase;

    /// Testigo de las operaciones de contenedor: anota cada llamada y puede simular fallos.
    struct ControlFalso {
        detenidos: RefCell<Vec<String>>,
        arrancados: RefCell<Vec<String>>,
        fallan_al_detener: Vec<String>,
        fallan_al_arrancar: Vec<String>,
        estados: Vec<(String, String)>,
        fallan_al_consultar: Vec<String>,
    }

    impl ControlFalso {
        fn nuevo() -> Self {
            Self {
                detenidos: RefCell::new(Vec::new()),
                arrancados: RefCell::new(Vec::new()),
                fallan_al_detener: Vec::new(),
                fallan_al_arrancar: Vec::new(),
                estados: Vec::new(),
                fallan_al_consultar: Vec::new(),
            }
        }

        fn con_fallo_al_consultar(mut self, contenedor: &str) -> Self {
            self.fallan_al_consultar.push(contenedor.to_owned());
            self
        }

        /// Simula el catálogo vivo: solo los nombres here están en marcha.
        fn con_estados(mut self, estados: &[(&str, &str)]) -> Self {
            self.estados = estados
                .iter()
                .map(|(nombre, estado)| ((*nombre).to_owned(), (*estado).to_owned()))
                .collect();
            self
        }

        fn con_fallo_al_detener(mut self, contenedor: &str) -> Self {
            self.fallan_al_detener.push(contenedor.to_owned());
            self
        }

        fn con_fallo_al_arrancar(mut self, contenedor: &str) -> Self {
            self.fallan_al_arrancar.push(contenedor.to_owned());
            self
        }
    }

    impl ControlDeContenedores for ControlFalso {
        fn estado(&self, contenedor: &str) -> Result<String, String> {
            if self
                .fallan_al_consultar
                .iter()
                .any(|nombre| nombre == contenedor)
            {
                return Err("el motor no contestó al catálogo".to_owned());
            }
            Ok(self
                .estados
                .iter()
                .find(|(nombre, _)| nombre == contenedor)
                .map(|(_, estado)| estado.clone())
                .unwrap_or_else(|| "absent".to_owned()))
        }

        fn detener(&self, contenedor: &str) -> Result<(), String> {
            if self.fallan_al_detener.iter().any(|c| c == contenedor) {
                return Err(format!("fallo simulado al detener `{contenedor}`"));
            }
            self.detenidos.borrow_mut().push(contenedor.to_owned());
            Ok(())
        }

        fn arrancar(&self, contenedor: &str) -> Result<(), String> {
            // Se anota antes de decidir: lo que el test comprueba es que se **llamó**,
            // tanto si el arranque salió bien como si falló.
            self.arrancados.borrow_mut().push(contenedor.to_owned());
            if self.fallan_al_arrancar.iter().any(|c| c == contenedor) {
                return Err(format!("fallo simulado al arrancar `{contenedor}`"));
            }
            Ok(())
        }
    }

    #[test]
    fn detener_contenedores_con_lista_vacia_no_toca_nada() {
        let control = ControlFalso::nuevo();

        let detenidos = detener_contenedores(&control, &[]).expect("una lista vacía no falla");

        assert!(detenidos.is_empty(), "no se ha detenido ningún contenedor");
        assert!(
            control.detenidos.borrow().is_empty(),
            "no se ha llamado a detener ni una vez"
        );
        assert!(
            control.arrancados.borrow().is_empty(),
            "no se ha llamado a arrancar ni una vez"
        );
    }

    #[test]
    fn detener_contenedores_detiene_los_dos_y_los_devuelve() {
        let control = ControlFalso::nuevo();
        let nombres = vec!["web".to_owned(), "db".to_owned()];

        let detenidos = detener_contenedores(&control, &nombres).expect("los dos se detienen");

        assert_eq!(detenidos, vec!["web", "db"]);
        assert_eq!(*control.detenidos.borrow(), nombres);
        assert!(control.arrancados.borrow().is_empty());
    }

    #[test]
    fn detener_contenedores_reinicia_el_primero_si_el_segundo_falla() {
        let control = ControlFalso::nuevo().con_fallo_al_detener("db");
        let nombres = vec!["web".to_owned(), "db".to_owned()];

        let error = detener_contenedores(&control, &nombres)
            .expect_err("el fallo del segundo contenedor aborta la parada");

        assert!(
            error.contains("db"),
            "el error nombra el contenedor que falló: {error}"
        );
        assert_eq!(
            *control.detenidos.borrow(),
            vec!["web".to_owned()],
            "solo se intentó detener el primero"
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["web".to_owned()],
            "el primero se reinicia antes de devolver el error"
        );
    }

    #[test]
    fn detener_contenedores_nombra_el_reinicio_que_fallo_al_fallar_otra_parada() {
        let control = ControlFalso::nuevo()
            .con_fallo_al_detener("db")
            .con_fallo_al_arrancar("web");
        let nombres = vec!["web".to_owned(), "db".to_owned()];

        let error = detener_contenedores(&control, &nombres)
            .expect_err("el fallo del segundo contenedor aborta la parada");

        assert!(
            error.contains("db"),
            "no nombra el contenedor que falló al detenerse: {error}"
        );
        assert!(
            error.contains("web"),
            "no nombra el contenedor que no pudo reiniciarse: {error}"
        );
        assert!(
            error.contains("reiniciar"),
            "no describe el reinicio fallido: {error}"
        );
    }

    #[test]
    fn reiniciar_contenedor_llama_a_arrancar_y_no_propaga_el_error() {
        let control = ControlFalso::nuevo().con_fallo_al_arrancar("web");

        // El error no se propaga como `Err`: vuelve como aviso para el motivo del fallo.
        let aviso = reiniciar_contenedor(&control, "web");

        assert_eq!(*control.arrancados.borrow(), vec!["web".to_owned()]);
        assert!(
            aviso.as_ref().is_some_and(|texto| texto.contains("web")),
            "el aviso nombra el contenedor que no arrancó: {aviso:?}"
        );
    }

    // El control se inyecta por fabrica, así que un testigo tomado por referencia es suficiente:
    // no hace falta clonar lo que ya está anotando las llamadas.
    impl<T: ControlDeContenedores + ?Sized> ControlDeContenedores for &T {
        fn detener(&self, contenedor: &str) -> Result<(), String> {
            (**self).detener(contenedor)
        }

        fn detener_con(&self, contenedor: &str, objetivo: Option<&str>) -> Result<(), String> {
            (**self).detener_con(contenedor, objetivo)
        }

        fn estado(&self, contenedor: &str) -> Result<String, String> {
            (**self).estado(contenedor)
        }

        fn arrancar(&self, contenedor: &str) -> Result<(), String> {
            (**self).arrancar(contenedor)
        }
    }

    /// Base, runtime y contexto de una ejecución, sin Docker y sin red.
    ///
    /// El runtime se construye **fuera** de otro runtime: `Contexto::en_la_base` entra en él con
    /// `block_on`, y hacer eso desde dentro del propio executor es el pánico que el módulo
    /// prohíbe. Es multi-hilo y no `current_thread`: la lectura de la tarea añade un `block_on`
    /// más por ejecución, y con un solo hilo de executor esa lectura se queda esperando a una
    /// tarea de la base que solo puede avanzar en el mismo hilo cuando la suite corre con
    /// trabajadores del motor compartiendo el proceso.
    struct Aparato {
        contexto: Contexto,
        db: EstadoDeBase,
        runtime: tokio::runtime::Runtime,
        _directorio: crate::test_support::DirectorioDePrueba,
    }

    impl Aparato {
        fn nuevo(contenedores: &[&str]) -> Self {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("el runtime de la prueba debe construirse fuera de otro runtime");

            let (directorio, pool, clave) = runtime.block_on(crate::test_support::base_con_clave());
            let db = EstadoDeBase::nuevo(pool, clave);

            let contexto = Contexto {
                ajustes: crate::engine::Ajustes::nuevos("unix:///no/existe/kesto-prueba.sock")
                    .con_stop_containers(contenedores.iter().copied()),
                dependencias: crate::engine::Dependencias {
                    repositorios: db.repositorios.clone(),
                    targets: db.targets.clone(),
                    tareas: db.tareas.clone(),
                    ejecuciones: db.ejecuciones.clone(),
                    restauraciones: db.restauraciones.clone(),
                },
                runtime: runtime.handle().clone(),
                hub: crate::engine::Hub::nuevo(),
            };

            Self {
                contexto,
                db,
                runtime,
                _directorio: directorio,
            }
        }

        /// Una fila `pending` con su tarea, su target y su repositorio: la clave foránea del §3
        /// exige las tres cosas aunque la copia se inyecte.
        fn fila_pendiente(&self) -> Ejecucion {
            self.fila_pendiente_con(&[], None)
        }

        /// Una fila `pending` cuya tarea lleva la lista de contenedores dada y
        /// cuyo target apunta al contenedor que se quiere excluir.
        fn fila_pendiente_con(&self, contenedores: &[&str], target: Option<&str>) -> Ejecucion {
            self.runtime.block_on(async {
                let repositorio = self
                    .db
                    .repositorios
                    .alta(AltaDeRepositorio {
                        name: "repo-de-prueba".to_owned(),
                        endpoint: "https://s3.example.test".to_owned(),
                        bucket: "copias".to_owned(),
                        region: "eu-west-1".to_owned(),
                        access_key_id: "clave-publica".to_owned(),
                        secret_access_key: SecretString::new("secreto-de-prueba".to_owned()),
                        passphrase: SecretString::new("frase-de-prueba".to_owned()),
                    })
                    .await
                    .expect("el alta del repositorio no puede fallar");

                let target = self
                    .db
                    .targets
                    .alta(AltaDeTarget {
                        name: "target-de-prueba".to_owned(),
                        target_type: TipoDeTarget::Directory,
                        container_name: target.map(ToOwned::to_owned),
                        db_user: None,
                        db_password: None,
                        db_name: None,
                        host_path: Some("/backup_sources/target".to_owned()),
                        db_path: None,
                    })
                    .await
                    .expect("el alta del target no puede fallar");

                let tarea = self
                    .db
                    .tareas
                    .alta(AltaDeTarea {
                        target_id: target.id,
                        repository_id: repositorio.id,
                        cron_expression: "0 3 * * *".to_owned(),
                        keep_daily: 7,
                        keep_weekly: 4,
                        keep_monthly: 12,
                        enabled: true,
                        name: "tarea-de-prueba".to_owned(),
                        stop_containers: contenedores
                            .iter()
                            .map(|nombre| (*nombre).to_owned())
                            .collect(),
                    })
                    .await
                    .expect("el alta de la tarea no puede fallar");

                self.db
                    .ejecuciones
                    .alta(AltaDeEjecucion {
                        job_id: tarea.id,
                        status: Estado::Pending,
                        snapshot_id: None,
                        bytes_processed: 0,
                        bytes_uploaded: 0,
                        error_message: None,
                        started_at: OffsetDateTime::now_utc(),
                        finished_at: None,
                    })
                    .await
                    .expect("el alta de la ejecución no puede fallar")
            })
        }

        fn fila_final(&self, id: &Uuid) -> Ejecucion {
            let fila = self.runtime.block_on(self.db.ejecuciones.leer(id));
            fila.expect("la lectura de la fila final no puede fallar")
                .expect("la fila de la ejecución tiene que seguir en la base")
        }
    }

    /// Un fallo al detener aborta la copia y deja la fila cerrada, con su `finished_at`.
    #[test]
    fn un_fallo_al_detener_cierra_la_fila_y_reanima_los_detenidos() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["web", "db"], None);
        let control = ControlFalso::nuevo()
            .con_estados(&[("web", "running"), ("db", "running")])
            .con_fallo_al_detener("db");

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| {
                Cierre::fallida("la copia no tenía que empezar".to_owned())
            },
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Failed);
        assert!(
            final_de_la_fila.finished_at.is_some(),
            "una fila que no alcance la copia no puede quedarse en `running` sin `finished_at`"
        );
        assert!(
            final_de_la_fila
                .error_message
                .as_deref()
                .is_some_and(|motivo| motivo.contains("db")),
            "el motivo nombra el contenedor que no se pudo detener: {:?}",
            final_de_la_fila.error_message
        );
        assert_eq!(*control.detenidos.borrow(), vec!["web".to_owned()]);
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["web".to_owned()],
            "el contenedor que sí se detuvo vuelve antes de devolver el error"
        );
    }

    /// Un fallo de la copia no deja ningún contenedor detenido.
    #[test]
    fn un_fallo_de_la_copia_reinicia_todos_los_contenedores() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["web", "db"], None);
        let control = ControlFalso::nuevo().con_estados(&[("web", "running"), ("db", "running")]);

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| {
                Cierre::fallida("la copia falló".to_owned())
            },
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Failed);
        assert_eq!(
            final_de_la_fila.error_message.as_deref(),
            Some("la copia falló")
        );
        assert_eq!(
            *control.detenidos.borrow(),
            vec!["web".to_owned(), "db".to_owned()]
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["web".to_owned(), "db".to_owned()],
            "los dos contenedores se reinician aunque la copia falle"
        );
    }

    /// El pánico de `correr` también suelta la guardia: no llega al reinicio normal.
    #[test]
    fn un_panico_de_la_copia_reinicia_los_contenedores_al_solter_la_guardia() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["web", "db"], None);
        let control = ControlFalso::nuevo().con_estados(&[("web", "running"), ("db", "running")]);

        let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ejecutar_con(
                &aparato.contexto,
                &fila,
                Uuid::new_v4(),
                || Ok(&control),
                |_contexto, _fila, _en_vivo, _repository_id| -> Cierre {
                    panic!("pánico simulado dentro de la copia")
                },
            );
        }));

        assert!(
            resultado.is_err(),
            "el pánico tiene que subir hasta la cola"
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["web".to_owned(), "db".to_owned()],
            "el `Drop` de la guardia es el único camino que queda cuando `correr` entra en pánico"
        );
    }

    /// Un reinicio que falla es un aviso: la copia sigue siendo buena, pero se guarda y se
    /// publica para que el operador sepa que tiene que reactivar el contenedor a mano.
    #[test]
    fn un_reinicio_fallido_avis_sin_cambiar_el_exito_de_la_copia() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["web", "db"], None);
        let control = ControlFalso::nuevo()
            .con_estados(&[("web", "running"), ("db", "running")])
            .con_fallo_al_arrancar("db");
        let mut receptor = aparato
            .contexto
            .hub
            .suscribir()
            .expect("el hub del aparato admite suscriptores");

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| {
                Cierre::hecha(&CopiaHecha {
                    id: "instantanea-de-prueba".to_owned(),
                    ficheros: 1,
                    bytes: 10,
                    sin_cambios: false,
                })
            },
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Success);
        assert_eq!(
            final_de_la_fila.snapshot_id.as_deref(),
            Some("instantanea-de-prueba")
        );
        assert!(
            final_de_la_fila
                .error_message
                .as_deref()
                .is_some_and(|aviso| aviso.contains("db") && aviso.contains("reiniciar")),
            "el aviso se guarda en `error_message` aunque la copia haya salido bien: {:?}",
            final_de_la_fila.error_message
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["web".to_owned(), "db".to_owned()]
        );

        let avisos: Vec<_> = std::iter::from_fn(|| receptor.try_recv().ok())
            .filter_map(|evento| match evento {
                crate::engine::EventoDelMotor::Ejecucion(evento) => Some(evento),
                crate::engine::EventoDelMotor::Restauracion(_) => None,
            })
            .collect();
        assert!(
            avisos.iter().any(|evento| {
                evento.current_action.contains("no se han podido reiniciar")
                    && evento.status == Estado::Success
            }),
            "el aviso tiene que publicarse como evento de la ejecución: {avisos:?}"
        );
    }

    /// La lista la decide la tarea, no la configuración global, y el estado se
    /// vuelve a mirar al ejecutar.
    #[test]
    fn la_lista_de_la_tarea_respeta_el_estado_real_y_no_usa_la_global() {
        let aparato = Aparato::nuevo(&["contenedor-global"]);
        let fila = aparato.fila_pendiente_con(&["gitea", "gitea-db"], Some("gitea-db"));
        let control =
            ControlFalso::nuevo().con_estados(&[("gitea", "running"), ("gitea-db", "exited")]);

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| {
                Cierre::hecha(&CopiaHecha {
                    id: "instantanea-de-prueba".to_owned(),
                    ficheros: 1,
                    bytes: 10,
                    sin_cambios: false,
                })
            },
        );

        assert_eq!(
            *control.detenidos.borrow(),
            vec!["gitea".to_owned()],
            "solo se para quien seguía en marcha y estaba en la lista de la tarea"
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["gitea".to_owned()],
            "quien ya estaba parado no se reinicia"
        );
    }

    /// El target y la infraestructura se excluyen también en el motor.
    #[test]
    fn el_target_y_la_infraestructura_no_se_paran() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(
            &[
                "gitea",
                "gitea-db",
                "kesto",
                "kesto-motor",
                "kesto-ipc-init",
            ],
            Some("gitea-db"),
        );
        let control = ControlFalso::nuevo().con_estados(&[
            ("gitea", "running"),
            ("gitea-db", "running"),
            ("kesto", "running"),
            ("kesto-motor", "running"),
            ("kesto-ipc-init", "running"),
        ]);

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| {
                Cierre::fallida("copia fallida".to_owned())
            },
        );

        assert_eq!(
            *control.detenidos.borrow(),
            vec!["gitea".to_owned()],
            "el target y Kesto nunca se paran, vengan o no en la lista"
        );
    }

    /// Un fallo parcial al parar devuelve los ya parados y cierra la fila.
    #[test]
    fn un_fallo_parcial_con_la_lista_de_la_tarea_reinicia_y_no_archiva() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["gitea", "gitea_runner"], None);
        let control = ControlFalso::nuevo()
            .con_estados(&[("gitea", "running"), ("gitea_runner", "running")])
            .con_fallo_al_detener("gitea_runner");

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| panic!("la copia no tenía que empezar"),
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Failed);
        assert!(final_de_la_fila.snapshot_id.is_none());
        assert!(
            final_de_la_fila
                .error_message
                .as_deref()
                .is_some_and(|motivo| motivo.contains("gitea_runner"))
        );
        assert_eq!(
            *control.arrancados.borrow(),
            vec!["gitea".to_owned()],
            "el rollback no toca al que nunca se paró"
        );
    }

    /// El candado global solo se toma para listas no vacías.
    #[test]
    fn las_listas_no_vacias_se_serializan_y_las_vacias_no() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let activos = Arc::new(AtomicUsize::new(0));
        let tope = Arc::new(AtomicUsize::new(0));
        std::thread::scope(|alcance| {
            for _ in 0..2 {
                let activos = Arc::clone(&activos);
                let tope = Arc::clone(&tope);
                alcance.spawn(move || {
                    super::con_candado_si_hay_paradas(&["gitea".to_owned()], || {
                        let ahora = activos.fetch_add(1, Ordering::SeqCst) + 1;
                        tope.fetch_max(ahora, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(20));
                        activos.fetch_sub(1, Ordering::SeqCst);
                    });
                });
            }
        });
        assert_eq!(
            tope.load(Ordering::SeqCst),
            1,
            "dos copias con paradas se solaparon"
        );

        let barrera = Arc::new(std::sync::Barrier::new(2));
        std::thread::scope(|alcance| {
            for _ in 0..2 {
                let barrera = Arc::clone(&barrera);
                alcance.spawn(move || {
                    super::con_candado_si_hay_paradas(&[], || {
                        barrera.wait();
                    });
                });
            }
        });
    }

    /// Una tarea que ya no está no puede ejecutarse con una lista vacía: la
    /// lectura falla y la fila se cierra sin copiar.
    #[test]
    fn una_tarea_ausente_cierra_la_fila_sin_copiar() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente();
        let mut sin_tarea = fila.clone();
        sin_tarea.job_id = Uuid::new_v4();
        let control = ControlFalso::nuevo();

        ejecutar_con(
            &aparato.contexto,
            &sin_tarea,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| panic!("sin tarea no se puede copiar"),
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Failed);
        assert!(
            final_de_la_fila
                .error_message
                .as_deref()
                .is_some_and(|motivo| motivo.contains("tarea"))
        );
    }

    /// Un catálogo que no contesta no puede interpretarse como «no está en marcha»:
    /// la copia falla antes de tocar nada.
    #[test]
    fn un_fallo_al_reconsultar_el_estado_cierra_la_fila_sin_copiar() {
        let aparato = Aparato::nuevo(&[]);
        let fila = aparato.fila_pendiente_con(&["gitea"], None);
        let control = ControlFalso::nuevo().con_fallo_al_consultar("gitea");

        ejecutar_con(
            &aparato.contexto,
            &fila,
            Uuid::new_v4(),
            || Ok(&control),
            |_contexto, _fila, _en_vivo, _repository_id| panic!("sin estado no se puede copiar"),
        );

        let final_de_la_fila = aparato.fila_final(&fila.id);
        assert_eq!(final_de_la_fila.status, Estado::Failed);
        assert!(
            final_de_la_fila
                .error_message
                .as_deref()
                .is_some_and(|motivo| motivo.contains("estado de `gitea`"))
        );
        assert!(control.detenidos.borrow().is_empty());
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::{
        Ajustes, ChangeDetector, EnVivo, FalloDelVolcado, Orden, ProductorDelVolcado, Resultado,
        VueltaDelProductor, avisar_degradacion, copiar_el_volcado, descartar_copia_fallida,
        detector_de_produccion, el_volcado_se_entrego, nombre_del_volcado,
    };

    use crate::db::entities::Estado;
    use crate::rustic::{PREFIJO_DE_MANIFEST, poner_en_marcha_con};
    use crate::test_support::{
        PASSPHRASE_DE_PRUEBA, abrir_local, acceso_local, backends_locales, barras_mudas,
        capturar_log, directorio_de_prueba, volcado_guardado,
    };

    /// Un detector inyectado: devuelve exactamente el manifest que la prueba quiere, sin
    /// arrancar ningún `pg_dump`. Es lo que permite medir el cable motor → detector → archivado.
    type Detector = dyn Fn(&Orden, &[(String, String)]) -> Option<Box<dyn ChangeDetector>>;

    struct DetectorFalso {
        manifiesto: Option<String>,
    }

    impl ChangeDetector for DetectorFalso {
        fn change_manifest(&self) -> Option<String> {
            self.manifiesto.clone()
        }
    }

    fn detector_con(manifiesto: Option<String>) -> Box<Detector> {
        Box::new(move |_orden, _conexion| {
            manifiesto.clone().map(|hash| {
                Box::new(DetectorFalso {
                    manifiesto: Some(hash),
                }) as Box<dyn ChangeDetector>
            })
        })
    }

    /// Un productor inyectado: entrega el contenido por el mismo canal que el `exec`, con lo
    /// que el archivado y la comprobación de entrega siguen siendo los de producción.
    fn lanzador_con(
        contenido: Vec<u8>,
    ) -> impl FnOnce(
        String,
        Duration,
        String,
        Orden,
        Option<String>,
        ProductorDelVolcado,
    ) -> Result<std::thread::JoinHandle<VueltaDelProductor>, String> {
        move |_socket, _espera, _contenedor, _orden, _db_path, productor| {
            Ok(std::thread::spawn(move || {
                productor
                    .enviar(contenido.clone())
                    .expect("el archivado o el drenaje siguen leyendo");
                productor.terminar();
                Ok(Resultado {
                    codigo: 0,
                    bytes_leidos: contenido.len() as u64,
                    motivo_del_contenedor: String::new(),
                })
            }))
        }
    }

    fn orden_de_prueba() -> Orden {
        Orden {
            cmd: ["pg_dump", "-U", "usuario", "-d", "base"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: Vec::new(),
        }
    }

    /// **La condición de éxito de un volcado son las tres cosas, y ninguna es el `Ok` del
    /// archivado.**
    ///
    /// Se miden los cuatro desenlaces, y el primero es el que importa: un archivado que **no dio
    /// error** —de ahí que no aparezca por ninguna parte en esta llamada— con el volcado entregado
    /// a medias tiene que ser un fallo. Es la prueba que muerde contra la mutación obvia: quitar
    /// `entrega_completa` de la condición la deja caer con «un volcado que no se entregó entero se
    /// dio por bueno», que es exactamente el fallo medido que este módulo existe para no cometer.
    #[test]
    fn la_condicion_de_exito_del_volcado_no_se_hereda_del_archivado() {
        assert_eq!(
            el_volcado_se_entrego(true, 0, 1),
            Ok(()),
            "un volcado entregado entero, con el proceso en cero y con su nodo en la instantánea \
             es una copia buena"
        );

        assert_eq!(
            el_volcado_se_entrego(false, 0, 1),
            Err(FalloDelVolcado::NoSeEntregoEntero),
            "un volcado que no se entregó entero se dio por bueno: el archivado silencia el error \
             del lector y devuelve `Ok`, así que un `Ok` no puede ser la condición de éxito"
        );

        assert_eq!(
            el_volcado_se_entrego(true, 3, 1),
            Err(FalloDelVolcado::ElProcesoFallo { codigo: 3 }),
            "un proceso de extracción que sale con 3 no puede dar una copia buena"
        );

        assert_eq!(
            el_volcado_se_entrego(true, 0, 0),
            Err(FalloDelVolcado::SinElVolcadoDentro),
            "una instantánea sin el volcado dentro no es una copia: el archivado descartó la \
             entrada que falló y guardó el árbol sin ella"
        );
    }

    /// **Un volcado vacío es un éxito, y por eso la tercera condición es `ficheros` y no `bytes`.**
    ///
    /// Es la mitad que impide «arreglar» la condición con los bytes: medido, un volcado
    /// legítimamente vacío —un comando que no escribe nada y sale con cero— deja `ficheros == 1` y
    /// `bytes == 0`, así que exigir bytes convertiría una base vacía en una copia fallida.
    #[test]
    fn un_volcado_vacio_con_su_nodo_dentro_es_una_copia_buena() {
        assert_eq!(
            el_volcado_se_entrego(true, 0, 1),
            Ok(()),
            "un volcado de cero bytes sigue siendo un nodo dentro de la instantánea, y `bytes` \
             vale cero igual que en el truncado: por eso no sirve para decidir"
        );
    }

    /// **El nombre del volcado sale saneado del nombre del target.**
    ///
    /// Un nombre con un separador dentro dejaría la instantánea mintiendo sobre su contenido —el
    /// nodo llevaría un camino en vez de un nombre— y un nombre vacío sería un pánico dentro de la
    /// biblioteca, no un error devuelto. Se miden los tres casos: el normal, el que trae lo que no
    /// puede ir, y el que no deja nada.
    #[test]
    fn el_nombre_del_volcado_se_sanea_a_partir_del_target() {
        assert_eq!(
            nombre_del_volcado("tienda"),
            "tienda.sql",
            "un nombre normal no se toca más allá de la extensión"
        );
        assert_eq!(
            nombre_del_volcado("tienda-de-ropa_2026.v2"),
            "tienda-de-ropa_2026.v2.sql",
            "los caracteres que sí valen en un nombre de nodo no se sustituyen"
        );
        assert_eq!(
            nombre_del_volcado("volcados/tienda"),
            "volcados_tienda.sql",
            "un separador dentro del nombre partiría la entrada en trozos"
        );
        assert_eq!(
            nombre_del_volcado("la tienda (madrid)"),
            "la_tienda__madrid_.sql",
            "lo que no es letra, dígito, punto, guion o subrayado se sustituye"
        );
        assert_eq!(
            nombre_del_volcado(""),
            "volcado.sql",
            "un nombre vacío sería un pánico dentro de la biblioteca, no un error devuelto"
        );
        assert_eq!(
            nombre_del_volcado("   "),
            "___.sql",
            "un nombre de solo espacios sobrevive como subrayados: no queda vacío —un camino vacío \
             es un pánico dentro de la biblioteca— y no se recorta, que sería cambiar en silencio \
             lo que el operador escribió"
        );
        assert_eq!(
            nombre_del_volcado("años"),
            "a_os.sql",
            "el saneado es ASCII: el nombre acaba en una instantánea que leen otras herramientas"
        );
    }

    /// **Un fallo al olvidar la instantánea de una copia fallida no cambia el motivo ni tumba al
    /// worker.**
    ///
    /// Es la costura que hace testeable la retirada de #52 sin un repositorio —y, con él, sin
    /// Docker—: lo que se mide es que el motivo **original** del volcado sobrevive a un fallo del
    /// olvido, que el olvido se intenta exactamente una vez, y que la función **vuelve** en vez de
    /// entrar en pánico (un pánico aquí se llevaría por delante al hilo del trabajador).
    #[test]
    fn descartar_una_copia_fallida_conserva_el_motivo_original_aunque_falle_el_olvido() {
        let intentos = Cell::new(0);

        let cierre = descartar_copia_fallida(
            || {
                intentos.set(intentos.get() + 1);
                Err("el destino no deja retirar la instantánea".to_owned())
            },
            "el volcado no se entregó entero".to_owned(),
        );

        assert_eq!(
            intentos.get(),
            1,
            "la instantánea de una copia que no se da por buena tenía que intentar olvidarse una \
             vez"
        );
        assert_eq!(
            cierre.estado,
            Estado::Failed,
            "la copia no se dio por buena y su cierre no es `failed`"
        );
        assert_eq!(
            cierre.snapshot_id, None,
            "una copia que no se da por buena no puede publicar un `snapshot_id`"
        );
        assert_eq!(
            cierre.motivo.as_deref(),
            Some("el volcado no se entregó entero"),
            "el motivo de la retirada sustituyó al del volcado: el operador tiene que leer por qué \
             falló la copia, no por qué no se pudo limpiar el residuo —que la purga siguiente se \
             llevará—"
        );
    }

    /// **El olvido que va bien tampoco cambia el veredicto: sigue siendo `failed` por el motivo
    /// original.**
    ///
    /// La mitad que impide que «olvidar» se cuele como una vía de éxito: la copia no se dio por
    /// buena porque el volcado no llegó entero, y que la instantánea se retire limpia no la
    /// convierte en buena.
    #[test]
    fn descartar_una_copia_fallida_es_failed_con_el_motivo_original_cuando_el_olvido_va_bien() {
        let cierre =
            descartar_copia_fallida(|| Ok(()), "el proceso de extracción salió con 3".to_owned());

        assert_eq!(
            cierre.estado,
            Estado::Failed,
            "el olvido fue bien y con eso la copia se coló como buena: sigue sin serlo"
        );
        assert_eq!(
            cierre.snapshot_id, None,
            "una copia que no se da por buena no puede publicar un `snapshot_id`"
        );
        assert_eq!(
            cierre.motivo.as_deref(),
            Some("el proceso de extracción salió con 3"),
            "el motivo del cierre no es el original del volcado"
        );
    }

    /// Cable completo `copiar_el_volcado` → detector inyectado → `archivar_volcado`.
    ///
    /// Tres ejecuciones contra un repositorio local: la primera sube, la segunda recibe el
    /// mismo manifest y crea una instantánea nueva sobre el mismo árbol, y la tercera tiene un
    /// detector que falla y **no aborta** la copia. El productor y el detector se inyectan; el
    /// túnel, el archivado y la condición de entrega son los de producción.
    #[test]
    fn el_manifiesto_del_detector_llega_al_archivado_y_su_fallo_no_aborta_la_copia() {
        let directorio = directorio_de_prueba();
        let ruta = directorio.ruta().join("repositorio");
        let acceso = acceso_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let (mut repositorio, _) =
            poner_en_marcha_con(&acceso, backends_locales(&ruta), barras_mudas())
                .expect("el repositorio local se inicializa");
        let ajustes = Ajustes::nuevos("socket-que-no-existe");
        let en_vivo = EnVivo::de_prueba();
        let nombre = "volcado-cableado.sql";
        let contenido = b"-- volcado cableado\nCREATE TABLE t (id INT);\n".to_vec();
        let hash = "d".repeat(64);

        let primera = copiar_el_volcado(
            &mut repositorio,
            &acceso,
            "contenedor-de-prueba",
            orden_de_prueba(),
            None,
            nombre,
            "tarea-cableada",
            &en_vivo,
            &ajustes,
            detector_con(Some(hash.clone())),
            lanzador_con(contenido.clone()),
        )
        .unwrap_or_else(|cierre| panic!("la primera copia se archiva: {:?}", cierre.motivo));
        assert!(!primera.sin_cambios && primera.ficheros == 1);

        let segunda = copiar_el_volcado(
            &mut repositorio,
            &acceso,
            "contenedor-de-prueba",
            orden_de_prueba(),
            None,
            nombre,
            "tarea-cableada",
            &en_vivo,
            &ajustes,
            detector_con(Some(hash.clone())),
            lanzador_con(contenido.clone()),
        )
        .unwrap_or_else(|cierre| panic!("la segunda copia se archiva: {:?}", cierre.motivo));
        assert!(segunda.sin_cambios, "el detector llegó al archivado");
        assert_eq!(segunda.ficheros, 0, "la dedup no sube ficheros");
        assert_ne!(
            segunda.id, primera.id,
            "la dedup crea una instantánea nueva"
        );
        assert_eq!(
            volcado_guardado(&ruta, PASSPHRASE_DE_PRUEBA, &segunda.id, nombre),
            Some(contenido.clone()),
            "la nueva instantánea apunta al mismo árbol y se restaura"
        );
        let abierto = abrir_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let guardadas = abierto
            .get_all_snapshots()
            .expect("el repositorio se lista");
        let nueva = guardadas
            .iter()
            .find(|snapshot| snapshot.id.to_hex().as_str() == segunda.id)
            .expect("la instantánea sin cambios existe");
        assert!(
            nueva
                .tags
                .iter()
                .any(|tag| tag.contains(&format!("{PREFIJO_DE_MANIFEST}{hash}"))),
            "la instantánea nueva lleva el tag del manifest: {:?}",
            nueva.tags
        );

        // Un detector que no calcula manifest degrada a subida completa: la copia no se aborta
        // y la snapshot no lleva tag de manifiesto.
        let tercera = copiar_el_volcado(
            &mut repositorio,
            &acceso,
            "contenedor-de-prueba",
            orden_de_prueba(),
            None,
            nombre,
            "tarea-cableada",
            &en_vivo,
            &ajustes,
            detector_con(None),
            lanzador_con(contenido.clone()),
        )
        .unwrap_or_else(|cierre| {
            panic!(
                "un detector fallido no aborta el backup: {:?}",
                cierre.motivo
            )
        });
        assert!(
            !tercera.sin_cambios && tercera.ficheros == 1,
            "sin manifest se fuerza la subida completa"
        );
        let abierto = abrir_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let guardadas = abierto
            .get_all_snapshots()
            .expect("el repositorio se lista");
        let ultima = guardadas
            .iter()
            .find(|snapshot| snapshot.id.to_hex().as_str() == tercera.id)
            .expect("la instantánea de la tercera copia existe");
        assert!(
            ultima
                .tags
                .iter()
                .all(|tag| !tag.starts_with(PREFIJO_DE_MANIFEST)),
            "sin manifest no se inventa un tag: {:?}",
            ultima.tags
        );
    }

    /// Una orden de volcado MariaDB como la que construye `ruta`: la credencial solo en el entorno.
    fn orden_de_prueba_mysql() -> Orden {
        Orden {
            cmd: [
                "mariadb-dump",
                "--single-transaction",
                "--lock-tables=false",
                "-uoperador",
                "tienda",
            ]
            .iter()
            .map(|argumento| (*argumento).to_owned())
            .collect(),
            env: vec!["MYSQL_PWD=clave-de-prueba".to_owned()],
        }
    }

    /// Un detector presente que no calcula manifest: degrada, pero no elimina el detector.
    fn detector_mysql_que_falla() -> Box<Detector> {
        Box::new(|_orden, _conexion| {
            Some(Box::new(DetectorFalso { manifiesto: None }) as Box<dyn ChangeDetector>)
        })
    }

    /// Cable de un repositorio MySQL: el factory elige detector, el manifest llega al archivado y
    /// un fallo del detector degrada a subida completa sin abortar ni inventar un tag.
    #[test]
    fn el_repositorio_mysql_lleva_el_manifiesto_al_archivado_y_su_fallo_no_aborta_la_copia() {
        let orden = orden_de_prueba_mysql();
        assert!(
            detector_de_produccion(&orden, &[]).is_some(),
            "un repositorio MariaDB tiene que elegir el detector de su motor"
        );

        let directorio = directorio_de_prueba();
        let ruta = directorio.ruta().join("repositorio-mysql");
        let acceso = acceso_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let (mut repositorio, _) =
            poner_en_marcha_con(&acceso, backends_locales(&ruta), barras_mudas())
                .expect("el repositorio local se inicializa");
        let ajustes = Ajustes::nuevos("socket-que-no-existe");
        let en_vivo = EnVivo::de_prueba();
        let nombre = "volcado-mysql.sql";
        let contenido = b"-- volcado MariaDB\nCREATE TABLE t (id INT);\n".to_vec();
        let hash = "e".repeat(64);

        let primera = copiar_el_volcado(
            &mut repositorio,
            &acceso,
            "contenedor-de-prueba",
            orden_de_prueba_mysql(),
            None,
            nombre,
            "tarea-mysql",
            &en_vivo,
            &ajustes,
            detector_con(Some(hash.clone())),
            lanzador_con(contenido.clone()),
        )
        .unwrap_or_else(|cierre| panic!("la copia MySQL se archiva: {:?}", cierre.motivo));
        assert!(!primera.sin_cambios && primera.ficheros == 1);

        let abierto = abrir_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let guardadas = abierto
            .get_all_snapshots()
            .expect("el repositorio se lista");
        let snapshot = guardadas
            .iter()
            .find(|snapshot| snapshot.id.to_hex().as_str() == primera.id)
            .expect("la instantánea MySQL existe");
        assert!(
            snapshot
                .tags
                .iter()
                .any(|tag| tag.contains(&format!("{PREFIJO_DE_MANIFEST}{hash}"))),
            "el manifest del repositorio MySQL llega al archivado: {:?}",
            snapshot.tags
        );

        let segunda = copiar_el_volcado(
            &mut repositorio,
            &acceso,
            "contenedor-de-prueba",
            orden,
            None,
            nombre,
            "tarea-mysql",
            &en_vivo,
            &ajustes,
            detector_mysql_que_falla(),
            lanzador_con(contenido),
        )
        .unwrap_or_else(|cierre| {
            panic!(
                "un detector MySQL fallido no aborta el backup: {:?}",
                cierre.motivo
            )
        });
        assert!(
            !segunda.sin_cambios && segunda.ficheros == 1,
            "sin manifest se fuerza la subida completa"
        );

        let abierto = abrir_local(&ruta, PASSPHRASE_DE_PRUEBA);
        let guardadas = abierto
            .get_all_snapshots()
            .expect("el repositorio se lista");
        let ultima = guardadas
            .iter()
            .find(|snapshot| snapshot.id.to_hex().as_str() == segunda.id)
            .expect("la segunda instantánea MySQL existe");
        assert!(
            ultima
                .tags
                .iter()
                .all(|tag| !tag.starts_with(PREFIJO_DE_MANIFEST)),
            "un detector fallido no inventa un tag: {:?}",
            ultima.tags
        );
    }

    /// Un target sin detector nunca prometió dedup: callarse no es perder un aviso. Un motor con
    /// detector cuya orden concreta no lo permite —global, sin base— sí tiene que decir por qué
    /// se archiva sin manifest.
    #[test]
    fn el_aviso_de_degradacion_distingue_el_motor_sin_detector_del_detector_imposible() {
        const AVISO: &str = "no se ha podido calcular el manifest";

        let (buffer, guardia) = capturar_log();
        let global_mysql = Orden {
            cmd: ["mariadb-dump", "--all-databases"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: Vec::new(),
        };
        assert!(
            detector_de_produccion(&global_mysql, &[]).is_none(),
            "un volcado MySQL global no tiene detector"
        );
        avisar_degradacion(&global_mysql, false, "volcado-mysql.sql");
        let global_postgres = Orden {
            cmd: ["pg_dumpall", "-U", "usuario"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: Vec::new(),
        };
        assert!(
            detector_de_produccion(&global_postgres, &[]).is_none(),
            "pg_dumpall no tiene una sola base que checksumar"
        );
        avisar_degradacion(&global_postgres, false, "volcado-postgres.sql");
        assert!(
            buffer.texto().contains(AVISO),
            "un motor con detector imposible avisa: {}",
            buffer.texto()
        );
        drop(guardia);

        let (buffer, _guardia) = capturar_log();
        let sin_detector = Orden {
            cmd: ["tar", "-cf", "-", "directorio"]
                .iter()
                .map(|argumento| (*argumento).to_owned())
                .collect(),
            env: Vec::new(),
        };
        avisar_degradacion(&sin_detector, false, "directorio.tar");
        assert!(
            !buffer.texto().contains(AVISO),
            "un target sin detector no avisa de una dedup que nunca prometió: {}",
            buffer.texto()
        );
    }
}
