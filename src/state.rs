//! Estado compartido de la aplicación.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use sqlx::SqlitePool;
use tokio::sync::{Mutex, RwLock};

use crate::auth::limite::LimitadorDeLogin;
use crate::auth::oidc::Discovery;
use crate::config::{AuthMode, Config, ConfigError, OidcSettings};
use crate::db::crypto::Clave;
use crate::db::entities::{
    Ejecuciones, Repositorios, Restauraciones, SesionesRevocadas, Tareas, Targets, Tokens,
};
use crate::engine::Motor;
use crate::rustic::endpoint::{Resolutor, ResolutorDelSistema};
use crate::secret::SecretString;

/// Caducidad de un `state` emitido en el login: 5 minutos.
///
/// Un login que no se completa en ese plazo es un intento abandonado. La
/// comprobación de verdad se hace al consumir, en `AuthState::consumir_login`
/// —es el defecto de la plantilla que este change corrige: guardaba la marca de
/// tiempo y nunca la miraba—.
pub const STATE_TTL: Duration = Duration::from_secs(5 * 60);

/// TTL de la caché JWKS: 1 hora.
///
/// El JWKS se descarga del proveedor y se cachea. Si el proveedor rota sus
/// claves, un `kid` nuevo no estará en la caché vieja; el TTL acota el tiempo
/// que una clave revocada puede seguir aceptándose.
pub const JWKS_TTL: Duration = Duration::from_secs(60 * 60);

/// Tope duro de logins pendientes en el mapa.
///
/// Con una ventana de cinco minutos, mil veinticuatro entradas sostienen de sobra
/// el uso legítimo de un despliegue real; el tope está para que un caudal
/// automatizado no pueda hacer crecer el mapa sin límite.
pub const MAX_LOGINS: usize = 1024;

/// Un login en curso: el `nonce` emitido, el `code_verifier` PKCE y el instante en que se emitió.
///
/// El `nonce` y el `code_verifier` se guardan **junto** al `state`: el callback
/// los usa para comparar con el ID token y para enviar al `token_endpoint`. Con
/// la asociación hecha —`state → (nonce, code_verifier, instante)`— ninguna de
/// las dos comparaciones depende de nada más.
#[derive(Debug, Clone)]
pub struct PendingLogin {
    /// `nonce` que viajó en la petición de autorización.
    pub nonce: String,
    /// `code_verifier` PKCE: se envía en el canje del código al `token_endpoint`.
    pub code_verifier: String,
    /// Instante de emisión, para aplicar el TTL.
    pub issued_at: Instant,
}

impl PendingLogin {
    /// ¿Ha caducado esta entrada en `ahora`?
    ///
    /// `saturating_duration_since` y no `duration_since`: un instante anterior
    /// al de emisión —imposible con un reloj monótono, pero gratis de cubrir—
    /// no puede entrar en pánico.
    pub fn expirado_en(&self, ahora: Instant) -> bool {
        ahora.saturating_duration_since(self.issued_at) >= STATE_TTL
    }
}

/// Caché JWKS con su instante de expiración.
///
/// Se guarda como `Option<(JwkSet, Instant)>`: el `JwkSet` y el instante en que
/// caduca. `None` significa que no hay caché o que ha caducado.
type JwksCache = Arc<RwLock<Option<(JwkSet, Instant)>>>;

/// Por qué se rechaza un `state` al consumirlo en el callback.
///
/// Las tres condiciones son distintas y se distinguen en el código y en el
/// registro, aunque el mensaje que ve el cliente sea el mismo: quien no ha
/// entrado no aprende si su `state` era inventado, caducado o ya gastado. El
/// defecto de la plantilla que este change corrige es, precisamente, que la
/// caducidad no se comprobaba; separar los tres casos es lo que hace que la
/// comprobación no se pueda perder sin que un test lo note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RechazoState {
    /// El `state` no se emitió nunca: no está en el mapa ni entre los gastados.
    Desconocido,
    /// El `state` se emitió, pero hace más de [`STATE_TTL`].
    Caducado,
    /// El `state` ya lo gastó un callback anterior.
    Reutilizado,
}

/// Estado de la autenticación.
///
/// Existe **sólo** cuando el modo es `Oidc`: en `Disabled` no hay capa ninguna
/// que montar, y guardar un secreto que nadie va a usar sería guardar un secreto
/// de más. Por eso `AppState::auth` es un `Option` y no un campo vacío: el modo
/// se lee en el tipo, y quien tenga un `AuthState` en la mano sabe que hay
/// autenticación sin consultar la configuración.
#[derive(Debug, Clone)]
pub struct AuthState {
    /// Clave de firma de la sesión (`KESTO_SECRET`), ya resuelta por `Config`.
    ///
    /// Es un [`SecretString`] y no un `String` para que no pueda salir por
    /// `Debug` ni acabar en una línea de registro por descuido.
    pub secret: SecretString,
    /// Configuración del proveedor: emisor, `client_id`, secreto y retorno.
    ///
    /// Va tras un [`Arc`] porque el estado se clona en cada petición: clonar el
    /// `Arc` no vuelve a copiar las cadenas.
    pub(crate) settings: Arc<OidcSettings>,
    /// Descubrimiento cacheado del proveedor: `None` hasta que conteste.
    ///
    /// Va tras un [`RwLock`] y no un `Mutex`: el servidor es concurrente, y
    /// varios logins pueden leer la caché a la vez sin estorbarse. Se escribe
    /// solo cuando llega el primer resultado.
    pub(crate) discovery: Arc<RwLock<Option<Discovery>>>,
    /// Caché JWKS con TTL: `None` hasta que se descarga o hasta que caduca.
    ///
    /// Se guarda junto a `discovery` y se reutiliza entre verificaciones del ID
    /// token. Si al verificar llega un `kid` que la caché no conoce, se fuerza
    /// una recarga del JWKS.
    pub(crate) jwks_cache: JwksCache,
    /// Logins en curso: `state → (nonce, code_verifier, instante de emisión)`.
    ///
    /// Tras un [`Mutex`] porque insertar y purgar son mutaciones: el mapa no
    /// puede crecer sin límite con cada intento de entrada que nadie completa.
    pub(crate) logins: Arc<Mutex<HashMap<String, PendingLogin>>>,
    /// `state` ya consumidos, con el instante en que se gastaron.
    ///
    /// Se recuerdan para poder distinguir «reutilizado» de «desconocido» sin
    /// confundirlos: si un `state` consumido se descartara sin dejar rastro, un
    /// segundo callback con el mismo `state` parecería uno inventado. La purga
    /// por TTL acota su crecimiento igual que la de los pendientes.
    pub(crate) consumidos: Arc<Mutex<HashMap<String, Instant>>>,
}

impl AuthState {
    /// Construye el estado de autenticación en modo `Oidc`.
    pub(crate) fn new(settings: OidcSettings, secret: SecretString) -> Self {
        Self {
            secret,
            settings: Arc::new(settings),
            discovery: Arc::new(RwLock::new(None)),
            jwks_cache: Arc::new(RwLock::new(None)),
            logins: Arc::new(Mutex::new(HashMap::new())),
            consumidos: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Registra un `state` emitido junto a su `nonce`, el `code_verifier` de PKCE y
    /// su marca de tiempo.
    ///
    /// El `code_verifier` entra por valor prestado y **siempre**: quien registra un
    /// login lo emitió con PKCE, así que un pendiente sin él solo nace de un registro
    /// corrupto o de un sembrado de test, no de esta llamada.
    ///
    /// Purga las entradas caducadas **al insertar** y, si aun así el mapa está
    /// lleno, desaloja la **más antigua** por su marca de tiempo. El tope es
    /// duro —el mapa no crece con cada intento de entrada que nadie completa— y
    /// el desalojo es el **último recurso**: rechazar el login nuevo por estar el
    /// mapa lleno convertiría el tope en una denegación de servicio de
    /// disponibilidad, y el `state` más antiguo es, de todos, el que menos
    /// probabilidad tiene de volver.
    pub async fn registrar_login(&self, state: &str, nonce: &str, code_verifier: &str) {
        let ahora = Instant::now();
        let mut logins = self.logins.lock().await;

        // Primero la purga por caducidad: el desalojo solo entra si sigue lleno.
        logins.retain(|_, pendiente| !pendiente.expirado_en(ahora));

        while logins.len() >= MAX_LOGINS {
            let Some(mas_antigua) = logins
                .iter()
                .min_by_key(|(_, pendiente)| pendiente.issued_at)
                .map(|(clave, _)| clave.clone())
            else {
                break;
            };

            logins.remove(&mas_antigua);
        }

        logins.insert(
            state.to_owned(),
            PendingLogin {
                nonce: nonce.to_owned(),
                code_verifier: code_verifier.to_owned(),
                issued_at: ahora,
            },
        );
    }

    /// Consume un `state`: lo extrae del mapa y lo descarta una sola vez.
    ///
    /// Distingue los tres rechazos —desconocido, caducado y reutilizado— y
    /// comprueba la caducidad **de verdad** al consumir, no solo la registra:
    /// es el defecto de la plantilla que este change corrige. La purga de
    /// entradas caducadas y de marcas de consumo viejas ocurre aquí, de modo
    /// que el mapa y su rastro de gastados no crecen sin límite.
    pub(crate) async fn consumir_login(&self, state: &str) -> Result<PendingLogin, RechazoState> {
        let ahora = Instant::now();
        let mut logins = self.logins.lock().await;
        let mut consumidos = self.consumidos.lock().await;

        // La entrada objetivo se saca **antes** de purgar: si la purga la
        // borrara primero, una entrada caducada se volvería indistinguible de una
        // desconocida y las dos condiciones dejarían de separarse.
        let entrada = logins.remove(state);

        // Purga al consumir: pendientes caducados y marcas de consumo viejas. El
        // mapa no crece con intentos abandonados, ni el rastro de gastados con el
        // tiempo.
        logins.retain(|_, pendiente| !pendiente.expirado_en(ahora));
        consumidos.retain(|_, gastado_en| ahora.saturating_duration_since(*gastado_en) < STATE_TTL);

        match entrada {
            None => {
                if consumidos.contains_key(state) {
                    Err(RechazoState::Reutilizado)
                } else {
                    Err(RechazoState::Desconocido)
                }
            }
            Some(pendiente) if pendiente.expirado_en(ahora) => Err(RechazoState::Caducado),
            Some(pendiente) => {
                consumidos.insert(state.to_owned(), ahora);
                Ok(pendiente)
            }
        }
    }
}

/// El estado de base: el pool, la clave de cifrado y las capas de acceso.
///
/// Se construye **una sola vez**, al arrancar, y viaja dentro de [`AppState`] como
/// campo **no opcional**: un Kesto sin base de datos no es un estado válido —sin base
/// no hay panel ni una fila que servir— y un campo `Option` lo declararía posible. El
/// pool llega **ya abierto y migrado** desde fuera, así que [`AppState::new`] no
/// necesita ser asíncrona: quien abre la base y aplica el esquema es `src/main.rs` (y
/// el arnés de pruebas), no el constructor del estado.
///
/// Las capas se construyen sobre **este** pool y **esta** clave, y no sobre
/// otras: abrir un segundo pool sobre el mismo fichero no falla al abrirse —SQLite
/// admite varias conexiones y WAL tolera que las dos lean y escriban— y el daño
/// aparece más tarde y de forma intermitente, como una fila que una petición acaba de
/// escribir y otra no ve. Y hay un motivo de configuración: los pragmas que la base
/// necesita —`foreign_keys`, que es **por conexión**, WAL y el `busy_timeout`— se
/// fijan en las opciones del pool que se abre aquí y en ningún otro sitio; un pool
/// abierto por otro camino tendría que acordarse de fijarlos.
///
/// Las capas van tras un [`Arc`] porque el estado **se clona en cada petición**
/// y las capas no son clonables: clonar el estado no vuelve a construir ninguna, solo
/// copia el puntero. La clave también va en un `Arc` porque es el material de cifrado
/// del proceso, y cada capa que lo necesita recibe **el mismo**.
#[derive(Clone)]
pub struct EstadoDeBase {
    /// El pool abierto y migrado al arrancar: **el único** de la instancia.
    pub pool: SqlitePool,
    /// La clave con la que se cifran y descifran los tres secretos del §3.
    pub clave: Arc<Clave>,
    /// La capa de acceso de `repositories`.
    pub repositorios: Arc<Repositorios>,
    /// La capa de acceso de `backup_targets`.
    pub targets: Arc<Targets>,
    /// La capa de acceso de `backup_jobs`.
    pub tareas: Arc<Tareas>,
    /// La capa de acceso de `job_executions`.
    pub ejecuciones: Arc<Ejecuciones>,
    /// La capa de acceso de `restore_executions`.
    pub restauraciones: Arc<Restauraciones>,
    /// La capa de acceso de `api_tokens`.
    ///
    /// Es la única que **no** recibe la clave: `api_tokens` no tiene ninguna columna de secreto
    /// que descifrar —guarda el hash, no el token—, y pasarle una clave que no usa sugeriría que
    /// ahí se cifra algo.
    pub tokens: Arc<Tokens>,
    /// La capa de acceso de `sesiones_revocadas`: los `jti` de las sesiones cerradas antes de
    /// su caducidad, para que el *gate* las rechace.
    ///
    /// Tampoco recibe la clave: el `jti` es un identificador, no una credencial.
    pub sesiones: Arc<SesionesRevocadas>,
}

impl EstadoDeBase {
    /// Construye las capas sobre el pool y la clave **dados**.
    ///
    /// `Tareas` no recibe la clave: `backup_jobs` no tiene ninguna columna de secreto, y
    /// pasarle una clave que no se usa sugeriría que ahí se cifra algo. `Ejecuciones` sí, y no
    /// por `job_executions` —que tampoco tiene secretos— sino porque su resolución «instantánea
    /// → target» une `backup_targets` y se lleva el `db_password` de esa fila **descifrado**,
    /// con la misma clave y el mismo camino que `Targets`.
    pub fn nuevo(pool: SqlitePool, clave: Arc<Clave>) -> Self {
        Self {
            repositorios: Arc::new(Repositorios::nuevo(pool.clone(), clave.clone())),
            targets: Arc::new(Targets::nuevo(pool.clone(), clave.clone())),
            tareas: Arc::new(Tareas::nuevo(pool.clone())),
            ejecuciones: Arc::new(Ejecuciones::nuevo(pool.clone(), clave.clone())),
            restauraciones: Arc::new(Restauraciones::nuevo(pool.clone())),
            // `Tokens` guarda su **propia** copia de la clave HMAC —vive todo el
            // proceso y no puede tomar prestada la de `Clave`—, así que el `*`
            // hace una copia transitoria en la pila que no va en un `Zeroizing`.
            // Es inevitable mientras la capa tenga la clave por valor: `nuevo` la
            // envuelve acto seguido, y la copia intermedia desaparece al volver.
            tokens: Arc::new(Tokens::nuevo(pool.clone(), *clave.api_token_key())),
            sesiones: Arc::new(SesionesRevocadas::nuevo(pool.clone())),
            pool,
            clave,
        }
    }
}

/// Estado que comparten los manejadores de la API.
#[derive(Clone)]
pub struct AppState {
    /// Configuración efectiva, cargada una sola vez al arrancar.
    pub config: Arc<Config>,
    /// Estado de la autenticación: `None` cuando no se monta ninguna capa.
    pub auth: Option<AuthState>,
    /// Limitador de tasa de la ruta de entrada.
    ///
    /// Va en el estado —y tras un `Arc<Mutex<…>>`— porque cada petición recibe un clon del
    /// estado: sin el `Arc`, cada clon tendría su propio mapa de ventanas y el límite no
    /// limitaría nada.
    pub(crate) limite: Arc<Mutex<LimitadorDeLogin>>,
    /// El estado de base: el pool, la clave y las capas de acceso.
    ///
    /// **No** es un `Option`, y no es un detalle de estilo: un estado sin base
    /// declararía válido un Kesto sin base de datos, y no lo es. El tipo lo dice, así
    /// que no hay ninguna forma de construir un estado servible sin haber abierto la
    /// base antes.
    pub db: EstadoDeBase,
    /// El motor de copias: la cola, los trabajadores y el hub de eventos.
    ///
    /// **Tampoco** es un `Option`, y por el mismo razonamiento que la base: un estado
    /// sin motor declararía válido un Kesto que no puede copiar. Y ahí el daño sería
    /// peor que un `404`, porque el panel estaría en pie y contestaría `200` a las
    /// rutas del §5 mientras la primera copia descubriera que no hay quien la
    /// ejecute. El tipo lo dice: no hay estado servible sin motor, y montarlo es cosa
    /// del arranque, no del constructor —el motor captura el `Handle` del runtime, y
    /// eso solo se puede hacer desde dentro de uno—.
    ///
    /// Se clona como el resto del estado, y clonarlo no cuesta nada: el motor es un
    /// `Arc` por dentro, así que un clon no copia ni la cola ni un solo evento.
    pub motor: Motor,
    /// El resolvedor de nombres del borde.
    ///
    /// Va en el estado para que el alta y la edición compartan el mismo y para que las pruebas
    /// inyecten uno que no consulta la red. En producción es [`ResolutorDelSistema`].
    pub(crate) resolutor: Arc<dyn Resolutor>,
}

impl AppState {
    /// Construye el estado a partir de la configuración efectiva, la base **ya
    /// abierta** y el motor **ya arrancado**.
    ///
    /// Falla —en vez de degradar a superficie pública en silencio— si el modo
    /// es `Oidc` y no hay clave de firma. `Config` ya garantiza que en `Oidc` la
    /// clave está, así que ese camino es inalcanzable por construcción; y
    /// precisamente por eso no puede quedarse en un `None`, que aquí significaría
    /// «panel sin *gate*»: un fallo de invariante no puede abrir la superficie
    /// sin que nadie se entere.
    ///
    /// La base y el motor entran por parámetro **ya construidos** en vez de abrirse
    /// aquí: abrir la base y arrancar el motor exigen, respectivamente, un `await` y
    /// estar dentro de un runtime, y el orden —abrir, migrar, montar el motor y solo
    /// entonces escuchar— es una decisión del arranque: un fallo de migración es un
    /// arranque fallido, no un modo degradado. Con las dos piezas fuera, esta función
    /// sigue siendo síncrona y no puede quedarse a medias.
    pub fn new(config: Config, db: EstadoDeBase, motor: Motor) -> Result<Self, ConfigError> {
        Self::con_resolutor(config, db, motor, Arc::new(ResolutorDelSistema))
    }

    /// Construye el estado con un resolvedor de nombres **inyectado**.
    ///
    /// Es el gemelo de [`AppState::new`] en el punto de inyección del resolvedor: en producción
    /// entra [`ResolutorDelSistema`], y las pruebas inyectan uno que no consulta la red. El cuerpo
    /// común vive aquí para que los dos constructores no puedan discrepar.
    pub(crate) fn con_resolutor(
        config: Config,
        db: EstadoDeBase,
        motor: Motor,
        resolutor: Arc<dyn Resolutor>,
    ) -> Result<Self, ConfigError> {
        let auth = match &config.auth {
            AuthMode::Oidc(settings) => match &config.secret {
                Some(secret) => Some(AuthState::new(settings.clone(), secret.clone())),
                None => {
                    return Err(ConfigError::MissingVariable {
                        name: "KESTO_SECRET",
                    });
                }
            },
            AuthMode::Disabled => None,
        };

        Ok(Self {
            config: Arc::new(config),
            auth,
            limite: Arc::new(Mutex::new(LimitadorDeLogin::new())),
            db,
            motor,
            resolutor,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use time::OffsetDateTime;

    use super::{AuthState, EstadoDeBase, MAX_LOGINS, PendingLogin, STATE_TTL};
    use crate::config::Config;
    use crate::db::entities::{
        AltaDeEjecucion, AltaDeRepositorio, AltaDeTarea, AltaDeTarget, Estado, TipoDeTarget,
    };
    use crate::secret::SecretString;
    use crate::test_support::{
        MASTER_KEY, OIDC_CLIENT_ID, OIDC_CLIENT_SECRET, OIDC_ISSUER_URL, OIDC_REDIRECT_URL,
        SESSION_SECRET, auth_oidc, base_con_clave, config_con_dsn, estado_de_prueba, lookup_from,
        nombre_de_tarea_de_prueba,
    };

    /// Registra un pendiente **sin** `code_verifier`.
    ///
    /// `registrar_login` en producción siempre recibe el verifier de PKCE; los tests
    /// de purga y de tope no tienen ninguno —no llegan al callback—, así que lo dejan
    /// vacío desde aquí en vez de repetir el literal.
    async fn registrar_sin_verifier(auth: &AuthState, state: &str, nonce: &str) {
        auth.registrar_login(state, nonce, "").await;
    }

    #[tokio::test]
    async fn la_purga_descarta_las_entradas_caducadas() {
        // Tarea 3.5: el mapa de `state`/`nonce` no crece sin límite. Borrar el
        // `retain` de `registrar_login` deja este test en rojo: la entrada
        // caducada sobreviviría y el mapa tendría dos entradas en vez de una.
        let auth = auth_oidc().await;

        // La entrada se inserta con su marca de tiempo **ya retrasada** más allá
        // del TTL: determinista, sin dormir y sin inyectar un reloj en el estado
        // de producción.
        let hace = Instant::now()
            .checked_sub(STATE_TTL + Duration::from_secs(1))
            .expect("la purga necesita un uptime mayor que STATE_TTL");
        {
            let mut logins = auth.logins.lock().await;
            logins.insert(
                "state-caducado".to_owned(),
                PendingLogin {
                    nonce: "nonce-caducado".to_owned(),
                    code_verifier: String::new(),
                    issued_at: hace,
                },
            );
            assert_eq!(logins.len(), 1, "el mapa arranca con la entrada caducada");
        }

        registrar_sin_verifier(&auth, "state-nuevo", "nonce-nuevo").await;

        let logins = auth.logins.lock().await;

        assert_eq!(
            logins.len(),
            1,
            "la entrada caducada debe purgarse al insertar: el mapa no puede crecer: {logins:?}"
        );
        assert!(
            !logins.contains_key("state-caducado"),
            "la entrada caducada sigue en el mapa: {logins:?}"
        );
        assert!(
            logins.contains_key("state-nuevo"),
            "la entrada nueva debe quedar registrada: {logins:?}"
        );
    }

    /// Llena el mapa con `MAX_LOGINS` entradas de la marca de tiempo dada.
    ///
    /// Se llena a mano —y no con `registrar_login`— para fijar la marca: el tope
    /// se prueba sobre un mapa ya lleno, sin depender de cuánto tarde un bucle.
    async fn mapa_lleno(auth: &AuthState, issued_at: Instant, desde: usize) {
        let mut logins = auth.logins.lock().await;
        for i in desde..MAX_LOGINS {
            logins.insert(
                format!("state-{i}"),
                PendingLogin {
                    nonce: format!("nonce-{i}"),
                    code_verifier: String::new(),
                    issued_at,
                },
            );
        }
        assert_eq!(
            logins.len(),
            MAX_LOGINS,
            "el mapa tiene que arrancar lleno en la prueba"
        );
    }

    #[tokio::test]
    async fn el_mapa_de_logins_tiene_un_tope_duro() {
        // Sin tope, el mapa crecería una entrada por cada login que nadie
        // completa: es el AVISO que este change cierra.
        let auth = auth_oidc().await;
        mapa_lleno(&auth, Instant::now(), 0).await;

        registrar_sin_verifier(&auth, "state-de-mas", "nonce-de-mas").await;

        let logins = auth.logins.lock().await;

        assert_eq!(
            logins.len(),
            MAX_LOGINS,
            "el mapa no puede pasar de MAX_LOGINS entradas"
        );
        assert!(
            logins.contains_key("state-de-mas"),
            "el login nuevo no puede rechazarse por estar el mapa lleno: rechazarlo sería una denegación de servicio de disponibilidad"
        );
    }

    #[tokio::test]
    async fn al_llenarse_el_mapa_se_desaloja_la_mas_antigua() {
        // La desalojada es la de menor `issued_at`, no una cualquiera: si se
        // desalojara al azar, el mapa dejaría de ser una cola de antigüedad.
        let auth = auth_oidc().await;

        let mas_antigua = Instant::now()
            .checked_sub(Duration::from_secs(60))
            .expect("la prueba necesita un uptime mayor que un minuto");
        {
            let mut logins = auth.logins.lock().await;
            logins.insert(
                "state-mas-antigua".to_owned(),
                PendingLogin {
                    nonce: "nonce-mas-antigua".to_owned(),
                    code_verifier: String::new(),
                    issued_at: mas_antigua,
                },
            );
        }
        // El resto, un minuto más nuevas y con la misma marca entre ellas.
        mapa_lleno(&auth, Instant::now(), 1).await;

        registrar_sin_verifier(&auth, "state-de-mas", "nonce-de-mas").await;

        let logins = auth.logins.lock().await;

        assert!(
            !logins.contains_key("state-mas-antigua"),
            "la entrada más antigua tenía que ser la desalojada"
        );
        assert!(
            logins.contains_key("state-de-mas"),
            "la entrada nueva tiene que quedar registrada"
        );
        assert_eq!(
            logins.len(),
            MAX_LOGINS,
            "el mapa tiene que seguir lleno, ni más ni menos"
        );
    }

    #[tokio::test]
    async fn la_purga_por_caducidad_va_antes_del_desalojo() {
        // El desalojo es el último recurso: si la purga deja hueco, no se
        // desaloja ninguna entrada vigente.
        let auth = auth_oidc().await;

        let caducada = Instant::now()
            .checked_sub(STATE_TTL + Duration::from_secs(1))
            .expect("la purga necesita un uptime mayor que STATE_TTL");
        {
            let mut logins = auth.logins.lock().await;
            logins.insert(
                "state-caducada".to_owned(),
                PendingLogin {
                    nonce: "nonce-caducada".to_owned(),
                    code_verifier: String::new(),
                    issued_at: caducada,
                },
            );
        }
        mapa_lleno(&auth, Instant::now(), 1).await;

        registrar_sin_verifier(&auth, "state-de-mas", "nonce-de-mas").await;

        let logins = auth.logins.lock().await;

        assert!(
            !logins.contains_key("state-caducada"),
            "la entrada caducada tenía que purgarse"
        );
        assert!(
            logins.contains_key("state-1"),
            "ninguna entrada vigente puede desalojarse si la purga deja hueco"
        );
        assert!(
            logins.contains_key("state-de-mas"),
            "la entrada nueva tiene que quedar registrada"
        );
        assert_eq!(
            logins.len(),
            MAX_LOGINS,
            "el mapa tiene que quedar lleno y no más"
        );
    }

    #[tokio::test]
    async fn con_el_mapa_lleno_un_state_vigente_se_consume() {
        // Contrapeso: el tope no puede romper el camino bueno. Consumir un
        // `state` vigente con el mapa lleno tiene que seguir funcionando.
        let auth = auth_oidc().await;
        mapa_lleno(&auth, Instant::now(), 0).await;

        let pendiente = auth
            .consumir_login("state-7")
            .await
            .expect("un state vigente con el mapa lleno tiene que consumirse");

        assert_eq!(
            pendiente.nonce, "nonce-7",
            "el nonce devuelto tiene que ser el de la entrada consumida"
        );

        let logins = auth.logins.lock().await;
        assert!(
            !logins.contains_key("state-7"),
            "el state consumido no puede quedarse en el mapa"
        );
    }

    #[test]
    fn el_ttl_del_state_es_de_cinco_minutos() {
        // Fija el valor de la constante: la spec dice «más de 5 minutos» y el
        // callback rechaza por `expirado_en`, que compara contra `STATE_TTL`.
        assert_eq!(
            STATE_TTL,
            Duration::from_secs(300),
            "el TTL del state debe ser de 5 minutos"
        );
    }

    #[tokio::test]
    async fn en_desarrollo_no_hay_estado_de_autenticacion() {
        // El permiso explícito es lo que deja arrancar sin proveedor: sin él, una
        // configuración sin `OIDC_*` no es válida desde el endurecimiento del arranque.
        let config = Config::from_lookup(&lookup_from(&[
            ("KESTO_MASTER_KEY", MASTER_KEY),
            ("KESTO_ALLOW_INSECURE", "1"),
        ]))
        .expect("la configuración de desarrollo es válida");

        // La guarda del directorio se mantiene viva en la prueba: la base que el estado
        // lleva dentro tiene que existir mientras el pool esté abierto.
        let (_directorio, pool, clave) = base_con_clave().await;

        let estado = estado_de_prueba(config, EstadoDeBase::nuevo(pool, clave));

        assert!(
            estado.auth.is_none(),
            "sin proveedor no hay capa que montar ni secreto que guardar"
        );
    }

    #[tokio::test]
    async fn con_oidc_el_estado_lleva_la_clave_y_no_la_publica() {
        let config = Config::from_lookup(&lookup_from(&[
            ("KESTO_MASTER_KEY", MASTER_KEY),
            ("KESTO_SECRET", SESSION_SECRET),
            ("OIDC_ISSUER_URL", OIDC_ISSUER_URL),
            ("OIDC_CLIENT_ID", OIDC_CLIENT_ID),
            ("OIDC_CLIENT_SECRET", OIDC_CLIENT_SECRET),
            ("OIDC_REDIRECT_URL", OIDC_REDIRECT_URL),
        ]))
        .expect("la configuración OIDC es válida");

        let (_directorio, pool, clave) = base_con_clave().await;

        let estado = estado_de_prueba(config, EstadoDeBase::nuevo(pool, clave));
        let auth = estado
            .auth
            .as_ref()
            .expect("con Oidc hay capa de autenticación");

        assert_eq!(auth.secret.expose(), SESSION_SECRET);

        // El estado acaba en un `Debug` en cuanto alguien registre `?state`, y
        // la clave de firma no puede salir por ahí.
        let en_debug = format!("{auth:?}");

        assert!(
            !en_debug.contains(SESSION_SECRET),
            "el Debug del estado publica la clave de firma: {en_debug}"
        );
    }

    /// 1.1 — El estado lleva el pool y las cuatro capas de acceso.
    ///
    /// Cubre `api-resources`, requisito 1 (escenario «El estado lleva el pool y las
    /// cuatro capas»): el estado que comparten los manejadores lleva el pool migrado y
    /// las cuatro capas del §3, y las cuatro comparten **ese** pool y **esa** clave.
    ///
    /// Se comprueba por el camino que importa y no por la presencia de los campos: lo
    /// que escribe cada capa se relee con **SQL directo** sobre el fichero de la base
    /// —sin pasar por la API ni por el estado—, y el sobre que queda en la columna del
    /// secreto se descifra con la clave **del estado**. Si una capa se construyera
    /// sobre otro pool o con otra clave, esta prueba lo delata.
    #[tokio::test]
    async fn el_estado_lleva_el_pool_y_las_cuatro_capas() {
        /// Secreto de acceso distinguible y largo: si aparece en claro en la columna, el
        /// cifrado en reposo no ocurrió.
        const SECRETO: &str = "AKIAIOSFODNN7EXAMPLE-estado-1-1";
        /// Passphrase distinguible y larga, por el mismo motivo.
        const PASSPHRASE: &str = "passphrase-distinguible-000000000000000000000000001-1";

        let (directorio, pool, clave) = base_con_clave().await;

        let estado = estado_de_prueba(
            config_con_dsn(&directorio.dsn()),
            EstadoDeBase::nuevo(pool.clone(), clave),
        );

        let repositorio = estado
            .db
            .repositorios
            .alta(AltaDeRepositorio {
                name: "repo-1-1".to_owned(),
                endpoint: "https://s3.example.test/repo-1-1".to_owned(),
                bucket: "cubo-repo-1-1".to_owned(),
                region: "eu-west-1".to_owned(),
                access_key_id: "AKIAIOSFODNN7EXAMPLE".to_owned(),
                secret_access_key: SecretString::new(SECRETO.to_owned()),
                passphrase: SecretString::new(PASSPHRASE.to_owned()),
            })
            .await
            .expect("el alta por la capa del estado no puede fallar");

        // 1. La capa de repositorios escribe en **el** pool del estado: la fila está en
        //    el fichero con el que se abrió, y se ve con SQL directo.
        let nombre: String = sqlx::query_scalar("SELECT name FROM repositories WHERE id = ?1")
            .bind(repositorio.id.hyphenated().to_string())
            .fetch_one(&pool)
            .await
            .expect("la fila debe estar en el fichero de la base del estado");

        assert_eq!(
            nombre, "repo-1-1",
            "la capa de repositorios no escribió en el pool del estado"
        );

        // 2. Y con **la** clave del estado: el sobre almacenado se descifra con ella y da
        //    el valor que entró, así que no es otra clave.
        let guardado: String =
            sqlx::query_scalar("SELECT secret_access_key FROM repositories WHERE id = ?1")
                .bind(repositorio.id.hyphenated().to_string())
                .fetch_one(&pool)
                .await
                .expect("el sobre almacenado debe poder leerse");

        assert!(
            guardado.starts_with("v2:"),
            "el secreto no quedó cifrado en la columna: {guardado}"
        );
        assert_eq!(
            estado
                .db
                .clave
                .descifrar(&guardado)
                .expect("la clave del estado debe descifrar lo que escribió su propia capa")
                .expose(),
            SECRETO,
            "la capa de repositorios no cifró con la clave del estado"
        );

        // 3. Las otras tres capas están y comparten el mismo pool. El grafo entero del §3
        //    —target → repositorio → tarea → ejecución— se ata sobre las cuatro capas del
        //    estado, y cada fila se relee con SQL directo sobre ese mismo pool.
        let target = estado
            .db
            .targets
            .alta(AltaDeTarget {
                name: "target-1-1".to_owned(),
                target_type: TipoDeTarget::Directory,
                container_name: None,
                db_user: None,
                db_password: None,
                db_name: None,
                host_path: Some("/srv/target-1-1".to_owned()),
                db_path: None,
            })
            .await
            .expect("el alta del target por la capa del estado no puede fallar");

        let tarea = estado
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
                name: nombre_de_tarea_de_prueba(),
                stop_containers: Vec::new(),
            })
            .await
            .expect("el alta de la tarea por la capa del estado no puede fallar");

        let ejecucion = estado
            .db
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
            .expect("el alta de la ejecución por la capa del estado no puede fallar");

        let targets_en_la_base: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM backup_targets WHERE id = ?1")
                .bind(target.id.hyphenated().to_string())
                .fetch_one(&pool)
                .await
                .expect("el recuento de targets no puede fallar");

        assert_eq!(
            targets_en_la_base, 1,
            "la capa de targets no escribió en el pool del estado"
        );

        let tareas_en_la_base: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM backup_jobs WHERE id = ?1")
                .bind(tarea.id.hyphenated().to_string())
                .fetch_one(&pool)
                .await
                .expect("el recuento de tareas no puede fallar");

        assert_eq!(
            tareas_en_la_base, 1,
            "la capa de tareas no escribió en el pool del estado"
        );

        let ejecuciones_en_la_base: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM job_executions WHERE id = ?1")
                .bind(ejecucion.id.hyphenated().to_string())
                .fetch_one(&pool)
                .await
                .expect("el recuento de ejecuciones no puede fallar");

        assert_eq!(
            ejecuciones_en_la_base, 1,
            "la capa de ejecuciones no escribió en el pool del estado"
        );
    }
}
