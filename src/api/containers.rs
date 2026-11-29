//! Catálogo de contenedores del panel: Tests RED del cambio #226.

use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use serde::Serialize;

use crate::api::jobs::ConsultaDelCable;
use crate::api::response::{ApiResponse, Data, PaginatedResponse};
use crate::error::AppError;
use crate::state::AppState;

/// Las rutas del catálogo, que cuelgan de la mitad de negocio del router.
pub fn router() -> Router<AppState> {
    Router::new().route("/api/v1/containers", get(listado))
}

/// Un contenedor tal y como lo pinta el panel.
#[derive(Debug, Serialize)]
pub struct ContenedorDelCable {
    /// Nombre legible, sin la barra que antepone el daemon.
    pub name: String,
    /// Estado informado por el daemon (`running`, `exited`, …).
    pub state: String,
}

/// `GET /api/v1/containers` — el catálogo paginado del daemon.
///
/// La API **no abre un socket de Docker**: pide el catálogo al motor por el canal
/// IPC y el motor es quien habla con el daemon. Un canal caído es `503`.
pub async fn listado(
    State(state): State<AppState>,
    Query(consulta): Query<ConsultaDelCable>,
) -> Result<ApiResponse, AppError> {
    let (limite, desplazamiento) = consulta.paginacion()?;
    let cliente = crate::docker::ipc_cliente::Cliente::conectar(
        &state.config.motor_socket,
        Duration::from_secs(5),
    )
    .map_err(|causa| AppError::ServiceUnavailable(causa.to_string()))?;
    let catalogo = cliente
        .listar_contenedores()
        .await
        .map_err(|causa| AppError::ServiceUnavailable(causa.to_string()))?;

    let vistas: Vec<ContenedorDelCable> = catalogo
        .into_iter()
        .map(|contenedor| ContenedorDelCable {
            name: contenedor.nombre.trim_start_matches('/').to_owned(),
            state: contenedor.estado,
        })
        .collect();
    let total = vistas.len() as i64;
    let pagina: Vec<serde_json::Value> = vistas
        .into_iter()
        .skip(desplazamiento as usize)
        .take(limite as usize)
        .map(|vista| {
            serde_json::to_value(vista)
                .map_err(|causa| AppError::Other(format!("error serializando: {causa}")))
        })
        .collect::<Result<_, _>>()?;

    Ok(ApiResponse::new(
        StatusCode::OK,
        "contenedores listados",
        Data::Paginated(PaginatedResponse::new(
            pagina,
            total,
            limite,
            desplazamiento,
        )),
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::StatusCode;

    use crate::api::api_router;
    use crate::state::{AppState, EstadoDeBase};
    use crate::test_support::{
        DirectorioDePrueba, base_con_clave, body_json, config_con_socket, get,
    };

    async fn estado_con_catalogo(socket: &str) -> (DirectorioDePrueba, AppState) {
        let (directorio, pool, clave) = base_con_clave().await;
        let estado = estado_de_prueba(
            config_con_socket(&directorio.dsn(), socket),
            EstadoDeBase::nuevo(pool, Arc::clone(&clave)),
        );

        (directorio, estado)
    }

    use crate::test_support::estado_de_prueba;

    #[tokio::test]
    async fn el_catalogo_llega_en_la_envoltura_paginada_de_los_listados() {
        let (socket, _motor) = crate::test_support::motor_con_catalogo(&[
            ("gitea", "running"),
            ("gitea-db", "exited"),
        ])
        .await;
        let (_directorio, estado) = estado_con_catalogo(&socket).await;

        let respuesta = get(api_router(estado), "/api/v1/containers").await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(status, StatusCode::OK, "contestó {status} con {cuerpo}");
        assert_eq!(cuerpo["data"]["total"], 2);
        assert_eq!(cuerpo["data"]["limit"], 50);
        assert_eq!(cuerpo["data"]["offset"], 0);
        assert_eq!(cuerpo["data"]["items"][0]["name"], "gitea");
        assert_eq!(cuerpo["data"]["items"][0]["state"], "running");
        assert_eq!(cuerpo["data"]["items"][1]["state"], "exited");
        assert!(
            !cuerpo.to_string().contains("motor.sock")
                && !cuerpo.to_string().contains("DOCKER_HOST"),
            "la respuesta publicó el canal o el entorno del daemon: {cuerpo}"
        );
    }

    #[tokio::test]
    async fn la_paginacion_se_aplica_al_catalogo() {
        let (socket, _motor) = crate::test_support::motor_con_catalogo(&[
            ("gitea", "running"),
            ("gitea-db", "exited"),
        ])
        .await;
        let (_directorio, estado) = estado_con_catalogo(&socket).await;

        let respuesta = get(api_router(estado), "/api/v1/containers?limit=1&offset=1").await;
        let cuerpo = body_json(respuesta).await;

        assert_eq!(cuerpo["data"]["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(cuerpo["data"]["items"][0]["name"], "gitea-db");
        assert_eq!(cuerpo["data"]["total"], 2);
    }

    #[tokio::test]
    async fn un_catalogo_que_no_contesta_contesta_503() {
        let (_directorio, estado) =
            estado_con_catalogo("/no/existe/kesto-catalogo-endpoint-caido.sock").await;

        let respuesta = get(api_router(estado), "/api/v1/containers").await;
        let status = respuesta.status();
        let cuerpo = body_json(respuesta).await;

        assert_eq!(
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            "contestó {status} con {cuerpo}"
        );
        assert!(
            !cuerpo.to_string().contains("DOCKER_HOST"),
            "el error publicó el entorno del daemon: {cuerpo}"
        );
    }
}
