//! Las rutas de `/api/v1/executions`: el histórico de las copias y sus métricas.
//!
//! Es el único recurso **de solo lectura** del §5: no tiene `POST` ni `/:id`, y no se le
//! añaden, porque una ejecución no se crea desde el panel —la crea una copia que corre—. Las
//! tres escrituras de la capa de acceso existen desde `db-schema` y las usará el **motor**;
//! hoy no tienen ruta.
//!
//! El listado es el de la tabla que más crece de las cuatro —una fila por intento de copia—,
//! así que es el único que lleva **ventana**: `limit` con su valor por defecto y su tope, y
//! `offset`. Sin tope, un `limit` grande materializaría la tabla entera en memoria y ocuparía
//! una de las conexiones del pool mientras el motor quiere escribir.
//!
//! Cada fila sale con sus **métricas** —los dos contadores de bytes y sus dos fechas—, que es
//! el sentido del «y métricas» del §5: no hay endpoint de agregados, y quien sume los totales
//! es el panel.
//!
//! Y cada fila sale además con **`job_name`** (anulable), el nombre de su tarea: el histórico es la
//! pantalla que existe para saber qué se copió y cuándo, y sin el nombre dos tareas sobre el mismo
//! target se leen igual. Lo resuelve este módulo con una lectura por lotes de más —el vínculo
//! `job_executions.job_id → backup_jobs.name` es de la base, no de la fila— y su ausencia se
//! publica como `null`, que es un nombre desconocido y no un error: la fila se sigue listando.
//!
//! El manejador está **implementado**: valida lo que llega por el cable, se lo pasa a la capa
//! de acceso como un filtro ya resuelto y publica las filas con el formato del cable —el mismo
//! de los otros tres recursos—.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::api::contenido;
use crate::api::error_sanitizer::sanitize_error_message;
use crate::api::extract::Query;
use crate::api::response::ApiResponse;
use crate::db::entities::{Ejecucion, Estado, FiltroDeEjecuciones, PaginaDeEjecuciones};
use crate::error::AppError;
use crate::state::AppState;

/// Cuántas filas devuelve un listado que no informa `limit`.
///
/// Cincuenta y no todas: el panel pinta una página, y un defecto generoso convertiría cada
/// carga del histórico en la tabla entera. Quien quiera más lo pide, hasta el tope.
pub const LIMITE_POR_DEFECTO: i64 = 50;

/// El tope de `limit`.
///
/// Existe porque el histórico es la tabla que más crece: sin tope, un `limit` grande
/// materializaría la tabla entera en memoria y ocuparía una de las conexiones del pool
/// mientras el motor quiere escribir.
pub const LIMITE_MAXIMO: i64 = 200;

/// Las rutas del recurso: el listado, y solo el listado.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/executions", get(listado))
}

/// Los parámetros de consulta, tal y como llegan por el cable.
///
/// `deny_unknown_fields` porque un `?limits=5` ignorado en silencio devolvería el listado por
/// defecto y quien llamó creería haber acotado: es la misma razón por la que el cuerpo lo
/// lleva.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltrosDelCable {
    /// Ejecución concreta por la que filtrar.
    pub id: Option<String>,
    /// Tarea por la que filtrar.
    pub job_id: Option<String>,
    /// Estado por el que filtrar.
    pub status: Option<String>,
    /// Cuántas filas devolver como mucho.
    pub limit: Option<i64>,
    /// Cuántas filas saltar.
    pub offset: Option<i64>,
}

impl FiltrosDelCable {
    /// Valida los parámetros de la consulta y los convierte en el filtro de la capa de acceso.
    ///
    /// Todo lo que no encaja contesta `400` **nombrando el campo**: un `id` o un `job_id` que
    /// no son un UUID, un `status` que no es uno de los cuatro, un `limit` fuera de `1..=200` o
    /// un `offset` negativo. El mensaje dice el rango cuando el campo lo tiene y **nunca** repite
    /// el valor: la regla de la casa es que un `400` diga qué campo está mal, no lo que traía.
    ///
    /// Un `limit` fuera de rango **no se recorta**: recortarlo dejaría a quien pidió creyendo
    /// que ha recibido lo que pidió.
    fn validar(self) -> Result<FiltroDeEjecuciones, AppError> {
        let id = match self.id.as_deref() {
            Some(valor) => Some(Uuid::parse_str(valor).map_err(|_| {
                AppError::InvalidInput(
                    "el campo `id` de la consulta no tiene la forma de un UUID".to_owned(),
                )
            })?),
            None => None,
        };

        let job_id = match self.job_id.as_deref() {
            Some(valor) => Some(Uuid::parse_str(valor).map_err(|_| {
                AppError::InvalidInput(
                    "el campo `job_id` de la consulta no tiene la forma de un UUID".to_owned(),
                )
            })?),
            None => None,
        };

        let status = match self.status.as_deref() {
            Some(valor) => Some(Estado::desde_texto(valor).ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "el campo `status` de la consulta no es uno de los cuatro estados admitidos: {}",
                    estados_admitidos()
                ))
            })?),
            None => None,
        };

        let limite = match self.limit {
            Some(valor) if !(1..=LIMITE_MAXIMO).contains(&valor) => {
                return Err(AppError::InvalidInput(format!(
                    "el campo `limit` de la consulta tiene que ser un número entre 1 y {LIMITE_MAXIMO}"
                )));
            }
            Some(valor) => valor,
            None => LIMITE_POR_DEFECTO,
        };

        let desplazamiento = match self.offset {
            Some(valor) if valor < 0 => {
                return Err(AppError::InvalidInput(
                    "el campo `offset` de la consulta no puede ser negativo".to_owned(),
                ));
            }
            Some(valor) => valor,
            None => 0,
        };

        Ok(FiltroDeEjecuciones {
            id,
            job_id,
            status,
            limite,
            desplazamiento,
        })
    }
}

/// Los cuatro estados admitidos, para poder nombrarlos sin volver a escribir sus literales.
///
/// El único sitio que los escribe es [`Estado::texto`]; aquí solo se reúnen para el mensaje.
fn estados_admitidos() -> String {
    [
        Estado::Pending,
        Estado::Running,
        Estado::Success,
        Estado::Failed,
    ]
    .map(Estado::texto)
    .join(", ")
}

/// Una fila del histórico tal y como viaja por el cable.
///
/// Son las nueve columnas del §3 con sus nombres, y **no** la entidad: el `status` sale como el
/// texto que el `CHECK` admite y las dos fechas como cadena RFC3339. `error_message` sale tal
/// cual —el panel necesita saber por qué falló una copia— y quien la escribe es el motor, que
/// no debe volcar credenciales ahí.
///
/// `job_name` es el campo que **no** sale de la tabla: es el nombre de la tarea de esa ejecución,
/// resuelto por el vínculo con `backup_jobs`, y es anulable porque la ejecución puede no casar con
/// ninguna tarea —una fila huérfana, que la clave foránea no deja escribir pero que un histórico
/// restaurado a mano sí puede traer—. Desde la `0007` la tarea **siempre** tiene nombre, así que el
/// `null` ya no significa «la tarea no tiene nombre». Viaja **siempre**, con `null`: una vista que
/// omitiera la clave dejaría al panel sin poder distinguir «la ejecución no casa con ninguna tarea»
/// de «el servidor no lo dice».
#[derive(Debug, Serialize)]
pub struct EjecucionDelCable {
    /// Identificador de la ejecución.
    pub id: String,
    /// Tarea a la que pertenece.
    pub job_id: String,
    /// Estado, en el texto del `CHECK`.
    pub status: String,
    /// Marca del `snapshot`; `null` mientras no hay.
    pub snapshot_id: Option<String>,
    /// Bytes procesados.
    pub bytes_processed: i64,
    /// Bytes subidos.
    pub bytes_uploaded: i64,
    /// Motivo del fallo; `null` si no falló.
    pub error_message: Option<String>,
    /// Cuándo empezó, en RFC3339.
    pub started_at: String,
    /// Cuándo terminó, en RFC3339; `null` si sigue en curso.
    pub finished_at: Option<String>,
    /// Nombre de la tarea de esta ejecución; `null` si no casa con ninguna.
    pub job_name: Option<String>,
}

impl EjecucionDelCable {
    /// Convierte una fila en su vista del cable, con el nombre de su tarea.
    ///
    /// Las fechas son las que la base guardó: la capa de acceso las normaliza a UTC **al
    /// enlazarlas**, así que el formateador no tiene que corregir nada —es el mismo reparto que
    /// en los otros tres recursos, y por eso el formato del cable es idéntico en los cuatro—.
    ///
    /// El nombre entra ya resuelto y como `Option`: no lo lee de la fila porque **no está en ella**
    /// —vive en `backup_jobs`—, y esta función no consulta la base. Quien llama resuelve el lote y
    /// pasa `None` cuando su tarea no está en el mapa: el único caso que queda es la ejecución
    /// **huérfana**, la que no casa con ninguna tarea.
    fn desde(fila: &Ejecucion, job_name: Option<String>) -> Result<Self, AppError> {
        Ok(Self {
            id: fila.id.hyphenated().to_string(),
            job_id: fila.job_id.hyphenated().to_string(),
            status: fila.status.texto().to_owned(),
            snapshot_id: fila.snapshot_id.clone(),
            bytes_processed: fila.bytes_processed,
            bytes_uploaded: fila.bytes_uploaded,
            error_message: sanitize_error_message(fila.error_message.as_deref())?,
            started_at: formatear(fila.started_at)?,
            finished_at: fila.finished_at.map(formatear).transpose()?,
            job_name,
        })
    }
}

/// Formatea una fecha como RFC3339, que es el formato del cable.
fn formatear(fecha: time::OffsetDateTime) -> Result<String, AppError> {
    fecha.format(&Rfc3339).map_err(|error| {
        AppError::Other(format!("la fecha de la fila no se pudo formatear: {error}"))
    })
}

/// El `data` del listado: las filas y el total.
///
/// Es un objeto y no un array pelado porque el contrato publica **una página acotada con el
/// total** —igual que el listado de restauraciones—: un array no tiene dónde llevar el total, y el
/// total es lo que permite al panel pintar el número de elementos y el de páginas sin una segunda
/// llamada ni una heurística. Las filas y su total salen de los **mismos filtros**, así que no
/// pueden acotar por cosas distintas, y el total es ajeno a `limit` y a `offset`.
#[derive(Debug, Serialize)]
struct ListadoDelCable {
    /// Las ejecuciones de la ventana, de la más reciente a la más antigua.
    executions: Vec<EjecucionDelCable>,
    /// Cuántas filas cumplen los filtros en total, sin aplicar la ventana.
    total: i64,
}

/// `GET /api/v1/executions` — el histórico, con filtros y ventana.
///
/// Una tabla sin filas es un listado de cero elementos, **no** un recurso ausente: contesta
/// `200` con una envoltura de cero filas y su total a cero.
///
/// # El nombre de la tarea de cada fila
///
/// El vínculo `job_executions.job_id → backup_jobs.name` no lo puede resolver la consulta del
/// histórico sin arrastrar un `JOIN` a cada fila, así que se resuelve **después** y con **una sola**
/// lectura por lotes para toda la página —hasta 200 filas, una consulta por fila sería pagar 200
/// idas y vueltas para pintar una pantalla—. El orden de las dos lecturas es deliberado: primero las
/// filas con sus filtros y su ventana, y solo con los identificadores que han salido se piden los
/// nombres. Los filtros, la ventana, el orden y las métricas **no** se tocan: el nombre es un dato
/// añadido a la vista y no un criterio de la consulta.
///
/// La fusión es por el identificador de la tarea y el resultado de no encontrarlo es `null`, no una
/// fila menos: una ejecución que no case con ninguna tarea —la huérfana, que la clave foránea no
/// deja escribir pero que un histórico restaurado a mano sí puede traer— tiene que seguir listándose
/// con su hueco de nombre, que es lo que el contrato publica.
pub async fn listado(
    State(estado): State<AppState>,
    Query(filtros): Query<FiltrosDelCable>,
) -> Result<ApiResponse, AppError> {
    let filtro = filtros.validar()?;

    let PaginaDeEjecuciones { filas, total } =
        estado.db.ejecuciones.listar_filtrado(&filtro).await?;

    let tareas: Vec<Uuid> = filas.iter().map(|fila| fila.job_id).collect();

    let nombres = estado.db.tareas.nombres(&tareas).await?;

    let vistas: Vec<EjecucionDelCable> = filas
        .iter()
        .map(|fila| EjecucionDelCable::desde(fila, nombres.get(&fila.job_id).cloned()))
        .collect::<Result<_, _>>()?;

    Ok(ApiResponse::new(
        StatusCode::OK,
        "ejecuciones listadas",
        contenido(&ListadoDelCable {
            executions: vistas,
            total,
        })?,
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::{StatusCode, header};
    use time::format_description::well_known::Rfc3339;
    use time::macros::datetime;
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use crate::api::api_router;
    use crate::db::entities::{
        AltaDeEjecucion, AltaDeRepositorio, AltaDeTarea, AltaDeTarget, Estado, TipoDeTarget,
    };
    use crate::secret::SecretString;
    use crate::state::{AppState, EstadoDeBase};
    use crate::test_support::{
        DirectorioDePrueba, base_con_clave, body_json, body_text, config_con_dsn, estado_de_prueba,
        estado_desarrollo, get, nombre_de_tarea_de_prueba,
    };

    /// Siembra un target, un repositorio y una tarea, y devuelve el identificador de la tarea.
    ///
    /// `job_executions` tiene clave foránea a `backup_jobs`, y ésta a su vez a `backup_targets`
    /// y a `repositories`: no hay forma de tener una ejecución sin la cadena entera. Se siembra
    /// por la **capa de acceso** y no por la API porque lo que estas pruebas miden es el
    /// listado, no el alta de sus antecesores.
    async fn sembrar_tarea(estado: &AppState) -> Uuid {
        let target = estado
            .db
            .targets
            .alta(AltaDeTarget {
                name: "target-de-ejecuciones".to_owned(),
                target_type: TipoDeTarget::Directory,
                container_name: None,
                db_user: None,
                db_password: None,
                db_name: None,
                host_path: Some("/srv/datos".to_owned()),
                db_path: None,
            })
            .await
            .expect("el target de prueba se da de alta");

        let repositorio = estado
            .db
            .repositorios
            .alta(AltaDeRepositorio {
                name: "repositorio-de-ejecuciones".to_owned(),
                endpoint: "https://s3.example.test/ejecuciones".to_owned(),
                bucket: "cubo-de-ejecuciones".to_owned(),
                region: "eu-west-1".to_owned(),
                access_key_id: "AKIAIOSFODNN7EXAMPLE".to_owned(),
                secret_access_key: SecretString::new(
                    "credencial-de-prueba-0000000000000001".to_owned(),
                ),
                passphrase: SecretString::new("passphrase-de-prueba-00000000000001".to_owned()),
            })
            .await
            .expect("el repositorio de prueba se da de alta");

        let tarea = estado
            .db
            .tareas
            .alta(AltaDeTarea {
                target_id: target.id,
                repository_id: repositorio.id,
                cron_expression: "0 3 * * *".to_owned(),
                keep_daily: 7,
                keep_weekly: 4,
                keep_monthly: 6,
                enabled: true,
                name: nombre_de_tarea_de_prueba(),
                stop_containers: Vec::new(),
            })
            .await
            .expect("la tarea de prueba se da de alta");

        tarea.id
    }

    /// Da de alta una ejecución y devuelve su identificador.
    ///
    /// La fecha de inicio y el estado son **parámetros** porque varias pruebas necesitan
    /// controlarlos: la del orden empatado necesita dos filas con el mismo instante, y la de la
    /// ventana necesita un orden conocido de antemano.
    async fn sembrar_ejecucion(
        estado: &AppState,
        job_id: Uuid,
        estado_de_la_fila: Estado,
        iniciada: OffsetDateTime,
        procesados: i64,
    ) -> Uuid {
        let fila = estado
            .db
            .ejecuciones
            .alta(AltaDeEjecucion {
                job_id,
                status: estado_de_la_fila,
                snapshot_id: Some("snapshot-de-prueba-00000000000000000001".to_owned()),
                bytes_processed: procesados,
                bytes_uploaded: procesados / 2,
                error_message: None,
                started_at: iniciada,
                finished_at: Some(iniciada + Duration::seconds(30)),
            })
            .await
            .expect("la ejecución de prueba se da de alta");

        fila.id
    }

    /// Monta el estado **con su pool y su clave**, para poder sembrar antes de pedir.
    ///
    /// Devuelve el `AppState` y la guarda del directorio temporal, que tiene que seguir **viva**
    /// hasta el final de la prueba: si se suelta, el directorio se borra y la base desaparece
    /// bajo los pies del router.
    async fn estado_con_base() -> (AppState, DirectorioDePrueba) {
        let (directorio, pool, clave) = base_con_clave().await;

        let estado = estado_de_prueba(
            config_con_dsn(&directorio.dsn()),
            EstadoDeBase::nuevo(pool, Arc::clone(&clave)),
        );

        (estado, directorio)
    }

    #[tokio::test]
    async fn el_listado_sin_filtros_devuelve_las_ejecuciones_con_sus_metricas() {
        // Escenario 1.38.
        //
        // El listado es el del histórico: sin filtros devuelve las filas, cada una con sus
        // cuatro métricas, y **la más reciente primero**. El orden no es cosmético —el panel
        // pinta lo último arriba— y por eso se comprueba por el `bytes_processed`, que
        // distingue una fila de otra.
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        for (desplazamiento, procesados) in [(0_i64, 1000_i64), (10, 2000), (20, 3000)].into_iter()
        {
            sembrar_ejecucion(
                &estado,
                tarea,
                Estado::Success,
                base + Duration::seconds(desplazamiento),
                procesados,
            )
            .await;
        }

        let respuesta = get(api_router(estado), "/api/v1/executions").await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el listado contesta {status}: {cuerpo}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 3, "sin filtros salen las tres filas");
        assert_eq!(
            cuerpo["data"]["total"], 3,
            "y la envoltura trae el total de las filas que casan: {cuerpo}"
        );

        for clave in [
            "bytes_processed",
            "bytes_uploaded",
            "started_at",
            "finished_at",
        ] {
            assert!(
                filas[0].get(clave).is_some(),
                "la fila del listado tiene que traer la métrica `{clave}`: {}",
                filas[0]
            );
        }

        assert_eq!(
            filas[0]["bytes_processed"], 3000,
            "el orden es descendente por la fecha de inicio y la más reciente es la primera"
        );
        assert_eq!(
            filas[2]["bytes_processed"], 1000,
            "la más antigua tiene que quedar la última"
        );
    }

    #[tokio::test]
    async fn los_filtros_por_job_id_y_por_status_acotan_el_listado() {
        // Escenario 1.39.
        //
        // Los dos filtros del contrato, y su combinación. Se siembran **dos** tareas porque un
        // filtro que no acotara sería indistinguible con una sola: las tres filas caen en dos
        // tareas distintas y el filtro por `job_id` tiene que dejar fuera la de la otra.
        let (estado, _directorio) = estado_con_base().await;
        let tarea_a = sembrar_tarea(&estado).await;
        let tarea_b = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        sembrar_ejecucion(&estado, tarea_a, Estado::Success, base, 1000).await;
        sembrar_ejecucion(
            &estado,
            tarea_a,
            Estado::Failed,
            base + Duration::seconds(10),
            2000,
        )
        .await;
        sembrar_ejecucion(
            &estado,
            tarea_b,
            Estado::Success,
            base + Duration::seconds(20),
            3000,
        )
        .await;

        let respuesta = get(
            api_router(estado.clone()),
            &format!("/api/v1/executions?job_id={tarea_a}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el filtro por tarea contesta {status}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 2, "la tarea A tiene dos ejecuciones");

        for fila in filas {
            assert_eq!(
                fila["job_id"],
                tarea_a.hyphenated().to_string(),
                "el filtro por tarea no puede devolver filas de otra"
            );
        }

        let respuesta = get(
            api_router(estado.clone()),
            "/api/v1/executions?status=failed",
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el filtro por estado contesta {status}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "solo una ejecución falló");
        assert_eq!(filas[0]["status"], "failed", "y es la fallida");

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea_a}&status=success"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "los dos filtros juntos contestan {status}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "de la tarea A solo una terminó bien");
        assert_eq!(filas[0]["status"], "success", "y es la satisfactoria");
    }

    #[tokio::test]
    async fn el_filtro_por_id_resuelve_una_ejecucion_y_su_ausencia_no_es_error() {
        // api-resources: «El filtro por id devuelve una sola ejecución» y «Un id válido sin fila
        // devuelve el listado vacío».
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);
        let primera = sembrar_ejecucion(&estado, tarea, Estado::Success, base, 1000).await;
        sembrar_ejecucion(
            &estado,
            tarea,
            Estado::Failed,
            base + Duration::seconds(10),
            2000,
        )
        .await;

        let respuesta = get(
            api_router(estado.clone()),
            &format!("/api/v1/executions?id={primera}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(status, StatusCode::OK, "el filtro por id contesta {status}");

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "el `id` resuelve una sola ejecución");
        assert_eq!(filas[0]["id"], primera.hyphenated().to_string());

        assert_eq!(
            cuerpo["data"]["total"], 1,
            "el `id` acota también el total, que es el de las filas que casan: {cuerpo}"
        );

        // Un identificador válido sin fila devuelve el listado vacío, no un 404.
        let respuesta = get(
            api_router(estado.clone()),
            &format!("/api/v1/executions?id={}", Uuid::new_v4()),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "un id sin fila no es un error: contesta {status}"
        );
        assert!(
            cuerpo["data"]["executions"]
                .as_array()
                .is_some_and(|filas| filas.is_empty()),
            "un id válido sin fila tiene que devolver el listado vacío: {cuerpo}"
        );

        assert_eq!(
            cuerpo["data"]["total"], 0,
            "un id válido sin fila deja el total a cero, no a uno: {cuerpo}"
        );

        // Y con forma inválida, un `400` que nombra el campo y no repite el valor.
        let respuesta = get(api_router(estado), "/api/v1/executions?id=no-es-un-uuid").await;
        let status = respuesta.status();
        let texto = body_text(respuesta).await;

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "un id inválido contesta {status}"
        );
        assert!(
            texto.contains("id"),
            "el 400 tiene que nombrar el campo: {texto}"
        );
        assert!(
            !texto.contains("no-es-un-uuid"),
            "el 400 no puede repetir el valor: {texto}"
        );
    }

    #[tokio::test]
    async fn el_limite_acota_y_el_desplazamiento_avanza() {
        // Escenario 1.40.
        //
        // La ventana sobre la tabla que más crece. `limit=2` está para que se vea que acota y
        // no que devuelve una de casualidad, y el `assert_ne!` de las dos primeras filas es lo
        // que fija que `offset` **avanza** en vez de repetir la primera página.
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        for (desplazamiento, procesados) in [(0_i64, 1000_i64), (10, 2000), (20, 3000)].into_iter()
        {
            sembrar_ejecucion(
                &estado,
                tarea,
                Estado::Success,
                base + Duration::seconds(desplazamiento),
                procesados,
            )
            .await;
        }

        let primera =
            body_json(get(api_router(estado.clone()), "/api/v1/executions?limit=1").await).await;
        let filas = primera["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "`limit=1` tiene que devolver una sola fila");

        let identificador_primero = filas[0]["id"]
            .as_str()
            .expect("la fila trae su identificador")
            .to_owned();

        let segunda = body_json(
            get(
                api_router(estado.clone()),
                "/api/v1/executions?limit=1&offset=1",
            )
            .await,
        )
        .await;
        let filas = segunda["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "`limit=1&offset=1` devuelve una sola fila");

        let identificador_segundo = filas[0]["id"]
            .as_str()
            .expect("la fila trae su identificador")
            .to_owned();

        assert_ne!(
            identificador_primero, identificador_segundo,
            "el desplazamiento tiene que avanzar, no repetir la primera página"
        );

        let dos = body_json(get(api_router(estado), "/api/v1/executions?limit=2").await).await;
        let filas = dos["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 2, "`limit=2` tiene que devolver dos filas");
    }

    #[tokio::test]
    async fn un_limite_fuera_de_rango_o_no_numerico_contesta_400_sin_recortar() {
        // Escenario 1.41.
        //
        // Los cinco desenlaces del parámetro `limit`/`offset` que no se pueden admitir. Ninguno
        // recorta el valor: un `limit=201` recortado a 200 dejaría a quien pidió creyendo que
        // ha recibido lo que pidió. Y ninguno devuelve listado: `data` es `null` en el cuerpo.
        let (estado, _directorio) = estado_con_base().await;
        let router = api_router(estado);

        for ruta in [
            "/api/v1/executions?limit=201",
            "/api/v1/executions?limit=0",
            "/api/v1/executions?limit=-1",
            "/api/v1/executions?limit=abc",
            "/api/v1/executions?offset=-1",
        ] {
            let respuesta = get(router.clone(), ruta).await;
            let status = respuesta.status();
            let cuerpo = body_json(respuesta).await;

            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "`{ruta}` tiene que contestar 400 y contestó {status}: {cuerpo}"
            );
            assert!(
                cuerpo["data"].is_null(),
                "un rechazo no puede traer listado: {cuerpo}"
            );
        }

        let respuesta = get(router, "/api/v1/executions?limit=201").await;
        let cuerpo = body_json(respuesta).await;
        let mensaje = cuerpo["message"]
            .as_str()
            .expect("el rechazo trae mensaje")
            .to_owned();

        assert!(
            mensaje.contains("limit"),
            "el mensaje tiene que nombrar el campo: {mensaje}"
        );
        assert!(
            !mensaje.contains("201"),
            "el mensaje no repite el valor que llegó: {mensaje}"
        );
    }

    #[tokio::test]
    async fn dos_llamadas_seguidas_dan_el_mismo_orden_con_filas_empatadas() {
        // Escenario 1.42.
        //
        // El desempate del contrato: `ORDER BY started_at DESC, id`. `CURRENT_TIMESTAMP` no
        // tiene más resolución que el segundo, así que dos ejecuciones que arrancan a la vez
        // empatan; sin desempate, dos peticiones seguidas con el mismo `offset` pueden repetir
        // una fila y saltarse otra. Se comprueba por partida doble: las dos llamadas dan la
        // misma secuencia, y esa secuencia está ordenada por identificador.
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let empate = datetime!(2026-10-25 03:00:00 UTC);

        sembrar_ejecucion(&estado, tarea, Estado::Success, empate, 1000).await;
        sembrar_ejecucion(&estado, tarea, Estado::Failed, empate, 2000).await;

        let mut secuencias = Vec::new();

        for _ in 0..2 {
            let cuerpo =
                body_json(get(api_router(estado.clone()), "/api/v1/executions").await).await;
            let filas = cuerpo["data"]["executions"]
                .as_array()
                .expect("el listado tiene que traer `executions` como array");

            assert_eq!(filas.len(), 2, "las dos filas empatadas tienen que salir");

            secuencias.push(
                filas
                    .iter()
                    .map(|fila| {
                        fila["id"]
                            .as_str()
                            .expect("la fila trae su identificador")
                            .to_owned()
                    })
                    .collect::<Vec<_>>(),
            );
        }

        assert_eq!(
            secuencias[0], secuencias[1],
            "el orden tiene que ser estable entre dos llamadas seguidas"
        );

        let mut ordenada = secuencias[0].clone();
        ordenada.sort();

        assert_eq!(
            secuencias[0], ordenada,
            "con la misma fecha, el desempate es el identificador"
        );
    }

    #[tokio::test]
    async fn las_fechas_de_una_fila_de_ejecucion_son_cadenas_rfc3339() {
        // Escenario 1.47.
        //
        // Las dos fechas del cable. La serialización por defecto de `time` **no** es una
        // cadena, así que esta prueba delata un cambio de formateo: compara el literal exacto,
        // sin fracción —solo se escribe si los nanosegundos no son cero— y con la `Z` del UTC,
        // y vuelve a leerlo para que el texto signifique el instante que se sembró.
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let inicio = datetime!(2026-10-25 03:00:00 UTC);

        sembrar_ejecucion(&estado, tarea, Estado::Success, inicio, 1000).await;

        let cuerpo = body_json(get(api_router(estado), "/api/v1/executions").await).await;
        let fila = &cuerpo["data"]["executions"][0];

        let empezada = fila["started_at"]
            .as_str()
            .unwrap_or_else(|| panic!("`started_at` tiene que ser una cadena: {fila}"));
        let terminada = fila["finished_at"]
            .as_str()
            .unwrap_or_else(|| panic!("`finished_at` tiene que ser una cadena: {fila}"));

        assert_eq!(
            empezada, "2026-10-25T03:00:00Z",
            "el formato del cable es RFC3339"
        );
        assert_eq!(
            terminada, "2026-10-25T03:00:30Z",
            "y el fin, treinta segundos después"
        );

        assert!(
            !empezada.contains('.'),
            "la fracción solo se escribe si los nanosegundos no son cero: {empezada}"
        );

        let instante = OffsetDateTime::parse(empezada, &Rfc3339)
            .expect("la fecha del cable tiene que releerse como RFC3339");

        assert_eq!(
            instante, inicio,
            "el texto tiene que significar el instante que se sembró"
        );
    }

    #[tokio::test]
    async fn un_parametro_de_consulta_mal_formado_contesta_400_con_la_envoltura() {
        // Escenario 1.25.
        //
        // El delta `api-shell` para la otra mitad de la familia del cuerpo ilegible: lo que no
        // se puede interpretar. El rechazo por defecto describe el fallo con el texto del
        // intérprete —`invalid digit found in string`— y ese texto **no** puede salir por el
        // cable: la API contesta JSON con un mensaje propio. No hace falta base sembrada: el
        // rechazo ocurre antes de consultar nada.
        let respuesta = get(
            api_router(estado_desarrollo().await),
            "/api/v1/executions?limit=abc",
        )
        .await;

        let status = respuesta.status();
        let tipo = respuesta
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|valor| valor.to_str().ok())
            .map(ToOwned::to_owned);
        let texto = body_text(respuesta).await;

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "el rechazo es un 400: {texto}"
        );
        assert!(
            tipo.as_deref()
                .is_some_and(|tipo| tipo.starts_with("application/json")),
            "el rechazo tiene que salir por la envoltura, no en texto plano: {tipo:?}"
        );
        assert!(
            !texto.contains("invalid digit"),
            "el texto del intérprete no puede salir por el cable: {texto}"
        );
        assert!(
            !texto.contains("abc"),
            "el valor del parámetro no puede volver en el mensaje: {texto}"
        );

        let cuerpo: serde_json::Value =
            serde_json::from_str(&texto).expect("el rechazo tiene que traer JSON en el cuerpo");

        assert_eq!(
            cuerpo["status"], 400,
            "y el estado del cuerpo es el del 400"
        );
        assert!(
            cuerpo["message"]
                .as_str()
                .is_some_and(|mensaje| !mensaje.is_empty()),
            "el rechazo trae un mensaje: {texto}"
        );
    }

    #[tokio::test]
    async fn un_parametro_de_consulta_desconocido_se_rechaza() {
        // La errata del parámetro: `limits` por `limit`. Sin `deny_unknown_fields` se ignoraría
        // en silencio y devolvería el listado por defecto —cincuenta filas— mientras quien
        // llamó creería haber acotado. Se comprueba además que el texto del intérprete
        // —`unknown field`— no sale por el cable.
        let respuesta = get(
            api_router(estado_desarrollo().await),
            "/api/v1/executions?limits=5",
        )
        .await;

        let status = respuesta.status();
        let texto = body_text(respuesta).await;

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "la errata es un 400: {texto}"
        );
        assert!(
            !texto.contains("unknown field"),
            "el texto del intérprete no puede salir por el cable: {texto}"
        );

        let cuerpo: serde_json::Value =
            serde_json::from_str(&texto).expect("el rechazo tiene que traer JSON en el cuerpo");

        assert_eq!(
            cuerpo["status"], 400,
            "y el estado del cuerpo es el del 400"
        );
        assert!(
            cuerpo["message"]
                .as_str()
                .is_some_and(|mensaje| !mensaje.is_empty()),
            "el rechazo trae un mensaje: {texto}"
        );
    }

    /// 1.5 — Cada fila del listado publica `job_name`: el nombre de su tarea, o `null`.
    ///
    /// Cubre `api-resources`, escenario «El listado sin filtros devuelve las ejecuciones con sus
    /// métricas», en la parte que añade este change: la fila lleva además **el nombre de la tarea**,
    /// resuelto por el vínculo `job_executions.job_id → backup_jobs.name`. Se mide **la clave** —una
    /// vista que omitiera `job_name` dejaría al panel sin poder distinguir «el servidor no lo dice»
    /// de un nombre real— y luego el valor, que sigue al de la tarea.
    ///
    /// Desde la `0007` el nombre es obligatorio, así que una tarea **siempre** trae uno: el `null`
    /// solo lo produce una tarea ausente del mapa, caso que este listado no puede darse —cada fila
    /// resuelve su `job_id` contra una tarea que existe, porque la clave foránea lo garantiza— y que
    /// sí cubre el de instantáneas, con su copia huérfana. Aquí se mide que el valor publicado es el
    /// de la tarea y que sigue sus cambios.
    #[tokio::test]
    async fn el_listado_publica_el_nombre_de_la_tarea_o_null() {
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        sembrar_ejecucion(
            &estado,
            tarea,
            Estado::Success,
            datetime!(2026-10-25 03:00:00 UTC),
            1000,
        )
        .await;

        // El nombre que la tarea recibió al darse de alta: desde la `0007` es obligatorio, así que
        // una tarea **siempre** tiene uno y el listado tiene que publicarlo.
        let nombre: String = sqlx::query_scalar("SELECT name FROM backup_jobs WHERE id = ?1")
            .bind(tarea.hyphenated().to_string())
            .fetch_one(&estado.db.pool)
            .await
            .expect("la tarea sembrada tiene que estar");

        let router = api_router(estado.clone());

        let respuesta = get(router.clone(), "/api/v1/executions").await;

        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el listado contesta {status}: {cuerpo}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "la fila sembrada tiene que salir: {cuerpo}");

        assert!(
            filas[0].get("job_name").is_some(),
            "cada fila tiene que traer la **clave** `job_name`: {cuerpo}"
        );
        assert_eq!(
            filas[0]["job_name"], nombre,
            "la fila tiene que publicar el nombre de su tarea: {cuerpo}"
        );

        // Y sigue al dato: al cambiar el nombre en la tarea, el listado publica el nuevo. Es lo que
        // distingue un nombre resuelto del vínculo con `backup_jobs` de un valor fijo.
        sqlx::query("UPDATE backup_jobs SET name = ?1 WHERE id = ?2")
            .bind("copia nocturna")
            .bind(tarea.hyphenated().to_string())
            .execute(&estado.db.pool)
            .await
            .expect("poner el nombre de la tarea es preparación de la prueba y no puede fallar");

        let respuesta = get(router, "/api/v1/executions").await;

        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el listado contesta {status}: {cuerpo}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "la fila sembrada tiene que salir: {cuerpo}");

        assert_eq!(
            filas[0]["job_name"], "copia nocturna",
            "la fila tiene que publicar el nombre de su tarea: {cuerpo}"
        );
    }

    /// `api-resources` del change: el listado sin filtros viaja como **envoltura** `{executions,
    /// total}` y no como array pelado.
    ///
    /// Es el cambio de contrato del change: un array no tiene dónde llevar el total, y el total es
    /// lo que permite al panel saber cuántas páginas hay sin pedirlas todas. Se mide **la forma**
    /// —`data` es un objeto con las dos claves, no un array— y luego el valor del total, que sin
    /// filtros es el de todas las filas.
    #[tokio::test]
    async fn el_listado_sin_filtros_trae_la_envoltura_con_las_ejecuciones_y_su_total() {
        // api-resources: «El listado sin filtros devuelve las ejecuciones con sus métricas».
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        for (desplazamiento, procesados) in [(0_i64, 1000_i64), (10, 2000), (20, 3000)].into_iter()
        {
            sembrar_ejecucion(
                &estado,
                tarea,
                Estado::Success,
                base + Duration::seconds(desplazamiento),
                procesados,
            )
            .await;
        }

        let respuesta = get(api_router(estado), "/api/v1/executions").await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el listado contesta {status}: {cuerpo}"
        );

        let filas = cuerpo["data"]["executions"].as_array().unwrap_or_else(|| {
            panic!("el listado tiene que traer `executions` como array: {cuerpo}")
        });

        assert_eq!(filas.len(), 3, "sin filtros salen las tres filas");

        assert_eq!(
            cuerpo["data"]["total"], 3,
            "el total tiene que ser el de las filas que casan: {cuerpo}"
        );

        assert!(
            cuerpo["data"].as_array().is_none(),
            "el listado ya no puede ser un array pelado: {cuerpo}"
        );
    }

    /// El total **refleja el acotado** de los filtros: cuenta lo que casa, no la tabla entera.
    ///
    /// Sin esto el panel pintaría el número de todas las filas aunque el filtro dejara fuera casi
    /// todas, y el paginador prometería páginas que no existen.
    #[tokio::test]
    async fn el_total_de_las_ejecuciones_refleja_el_acotado_por_status_y_por_job_id() {
        // api-resources: «El total refleja el acotado por los filtros».
        let (estado, _directorio) = estado_con_base().await;
        let tarea_a = sembrar_tarea(&estado).await;
        let tarea_b = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        sembrar_ejecucion(&estado, tarea_a, Estado::Success, base, 1000).await;
        sembrar_ejecucion(
            &estado,
            tarea_a,
            Estado::Failed,
            base + Duration::seconds(10),
            2000,
        )
        .await;
        sembrar_ejecucion(
            &estado,
            tarea_b,
            Estado::Success,
            base + Duration::seconds(20),
            3000,
        )
        .await;

        let respuesta = get(
            api_router(estado.clone()),
            "/api/v1/executions?status=failed",
        )
        .await;
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            cuerpo["data"]["total"], 1,
            "el total tiene que ser el de las fallidas, no el de todas: {cuerpo}"
        );

        let respuesta = get(
            api_router(estado.clone()),
            &format!("/api/v1/executions?job_id={tarea_a}"),
        )
        .await;
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            cuerpo["data"]["total"], 2,
            "el total por tarea cuenta solo las de esa tarea: {cuerpo}"
        );

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea_b}&status=success"),
        )
        .await;
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            cuerpo["data"]["total"], 1,
            "los dos filtros juntos acotan el total: {cuerpo}"
        );
    }

    /// El total es **ajeno a la ventana**: `limit` y `offset` acotan la página, no la cuenta.
    ///
    /// Es lo que el paginador necesita: dos páginas distintas de la misma consulta tienen que
    /// informar el mismo total, y ese total es el de todas las filas que casan.
    #[tokio::test]
    async fn el_total_de_las_ejecuciones_no_lo_cambian_limit_ni_offset() {
        // api-resources: «El total no lo cambian limit ni offset».
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        for (desplazamiento, procesados) in [
            (0_i64, 1000_i64),
            (10, 2000),
            (20, 3000),
            (30, 4000),
            (40, 5000),
        ]
        .into_iter()
        {
            sembrar_ejecucion(
                &estado,
                tarea,
                Estado::Success,
                base + Duration::seconds(desplazamiento),
                procesados,
            )
            .await;
        }

        let primera = body_json(
            get(
                api_router(estado.clone()),
                "/api/v1/executions?limit=2&offset=0",
            )
            .await,
        )
        .await;
        let segunda = body_json(
            get(
                api_router(estado.clone()),
                "/api/v1/executions?limit=2&offset=2",
            )
            .await,
        )
        .await;

        assert_eq!(
            primera["data"]["total"], 5,
            "la primera página tiene que informar el total de las cinco: {primera}"
        );
        assert_eq!(
            segunda["data"]["total"], 5,
            "la segunda página informa el mismo total: {segunda}"
        );

        assert_eq!(
            primera["data"]["executions"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            2,
            "la primera página trae dos filas: {primera}"
        );
        assert_eq!(
            segunda["data"]["executions"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            2,
            "y la segunda, otras dos: {segunda}"
        );
    }

    /// SEC-15: error_message es null cuando la ejecución no tiene error.
    ///
    /// Cubre el spec delta `executions-error_message`: cuando la ejecución fue exitosa,
    /// el campo `error_message` tiene que ser `null` en la respuesta JSON.
    #[tokio::test]
    async fn error_message_es_null_cuando_no_hay_error() {
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);
        let _ejecucion = sembrar_ejecucion(&estado, tarea, Estado::Success, base, 1000).await;

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "el listado contesta {status} para ejecución exitosa"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "solo una ejecución");
        assert_eq!(
            filas[0]["error_message"],
            serde_json::Value::Null,
            "error_message ha de ser null cuando no hay error: {cuerpo}"
        );
    }

    /// SEC-15: error_message con credenciales debe contestar 400.
    ///
    /// Cubre el spec delta `executions-error_message`: si el motor devuelve un error_message
    /// que contiene `password=` o `secret=`, la API debe contestar `400` con un mensaje
    /// de validación.
    #[tokio::test]
    async fn error_message_con_credenciales_contesta_400() {
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        // Siembra una ejecución con error_message que contiene datos sensibles.
        let _fila = estado
            .db
            .ejecuciones
            .alta(AltaDeEjecucion {
                job_id: tarea,
                status: Estado::Failed,
                snapshot_id: Some("snapshot-de-prueba-00000000000000000001".to_owned()),
                bytes_processed: 500,
                bytes_uploaded: 250,
                error_message: Some("Password 'admin' failed for db user".to_owned()),
                started_at: base,
                finished_at: Some(base + Duration::seconds(30)),
            })
            .await
            .expect("la ejecución de prueba se da de alta");

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        // La validación aún no está implementada: el error_message se devuelve tal cual.
        // Este test debería fallar (ROJO) hasta que se añada el saneado.
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "error_message con datos sensibles tiene que contestar 400: {cuerpo}"
        );

        let mensaje = cuerpo["message"]
            .as_str()
            .expect("el 400 tiene que traer mensaje")
            .to_owned();

        assert!(
            mensaje.contains("error_message"),
            "el mensaje ha de nombrar el campo error_message: {mensaje}"
        );
        assert!(
            !mensaje.contains("Password") && !mensaje.contains("admin"),
            "el mensaje no ha de contener credenciales: {mensaje}"
        );
    }

    /// SEC-15: error_message vacío se trata como sin error.
    ///
    /// Cubre el spec delta `executions-error_message`: si el motor devuelve
    /// `error_message: ""`, la API debe tratarlo como `null` y contestar `200`.
    #[tokio::test]
    async fn error_message_vacio_es_sin_error() {
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        // Siembra una ejecución con error_message vacío.
        let _fila = estado
            .db
            .ejecuciones
            .alta(AltaDeEjecucion {
                job_id: tarea,
                status: Estado::Failed,
                snapshot_id: Some("snapshot-de-prueba-00000000000000000001".to_owned()),
                bytes_processed: 500,
                bytes_uploaded: 250,
                error_message: Some("".to_owned()),
                started_at: base,
                finished_at: Some(base + Duration::seconds(30)),
            })
            .await
            .expect("la ejecución de prueba se da de alta");

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::OK,
            "error_message vacío ha de contestar 200: {cuerpo}"
        );

        let filas = cuerpo["data"]["executions"]
            .as_array()
            .expect("el listado tiene que traer `executions` como array");

        assert_eq!(filas.len(), 1, "solo una ejecución");
        assert_eq!(
            filas[0]["error_message"],
            serde_json::Value::Null,
            "error_message vacío ha de ser null: {cuerpo}"
        );
    }

    /// SEC-15: error_message no contiene patrones de stack trace.
    ///
    /// Cubre el spec delta `executions-error_message`: si el motor devuelve un error_message
    /// que parece un stack trace, la API debe contestar `400`.
    #[tokio::test]
    async fn error_message_sin_stack_trace() {
        let (estado, _directorio) = estado_con_base().await;
        let tarea = sembrar_tarea(&estado).await;

        let base = datetime!(2026-10-25 03:00:00 UTC);

        // Siembra una ejecución con error_message que parece un stack trace.
        let _fila = estado
            .db
            .ejecuciones
            .alta(AltaDeEjecucion {
                job_id: tarea,
                status: Estado::Failed,
                snapshot_id: Some("snapshot-de-prueba-00000000000000000001".to_owned()),
                bytes_processed: 500,
                bytes_uploaded: 250,
                error_message: Some("Stack trace at module.rs:42 in main".to_owned()),
                started_at: base,
                finished_at: Some(base + Duration::seconds(30)),
            })
            .await
            .expect("la ejecución de prueba se da de alta");

        let respuesta = get(
            api_router(estado),
            &format!("/api/v1/executions?job_id={tarea}"),
        )
        .await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        // La validación aún no está implementada.
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "error_message con stack trace tiene que contestar 400: {cuerpo}"
        );
    }
}
