//! Sesión del operador: el JWT que viaja en la cookie y los atributos de esta.
//!
//! La sesión no tiene estado en servidor: es un JWT firmado con `KESTO_SECRET`
//! que sobrevive a un reinicio y no depende de que exista la base de datos.

use axum_extra::extract::cookie::{Cookie, SameSite};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode, get_current_timestamp,
};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::secret::SecretString;

/// Nombre de la cookie de sesión.
///
/// Es una constante y no un literal repetido: el `logout` tiene que borrar
/// exactamente esta cookie.
pub const SESSION_COOKIE_NAME: &str = "kesto_session";

/// Vida de la sesión: 8 horas.
///
/// Es una constante del módulo, no una variable de entorno nueva: el panel es
/// de un solo operador y una sesión que caduque en mitad de una copia obliga a
/// rehacer el flujo de entrada.
pub const SESSION_LIFETIME: std::time::Duration = std::time::Duration::from_secs(8 * 60 * 60);

/// Identidad de la sesión: exactamente `sub`, `email`, `iat`, `exp` y `jti`.
///
/// La estructura es la que sella la superficie: con esos cinco campos y
/// `deny_unknown_fields`, un token que traiga cualquier claim de más —un rol,
/// por ejemplo— no se puede deserializar y por tanto no se acepta. No hay que
/// acordarse de rechazarlo: no cabe.
///
/// `jti` es el identificador único de **esta** emisión: es lo que permite revocar
/// una sesión concreta antes de que `exp` llegue, y por eso es obligatorio y
/// **sin** `#[serde(default)]`: una cookie que no lo traiga no decodifica y el
/// *gate* la rechaza, así que un despliegue cierra las sesiones vivas en vez de
/// dejar un cierre de sesión que no hace nada en silencio.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claims {
    /// Identificador del usuario en el proveedor de identidad.
    pub sub: String,
    /// Correo del usuario, tomado del ID token ya verificado.
    pub email: String,
    /// Momento de emisión, en segundos desde la época.
    pub iat: u64,
    /// Momento de caducidad, en segundos desde la época.
    pub exp: u64,
    /// Identificador único de la sesión, aleatorio y distinto en cada emisión.
    ///
    /// Es la clave con la que se revoca una sesión concreta: solo vive dentro del
    /// JWT firmado, no viaja a ninguna URL ni a ninguna cabecera.
    pub jti: String,
}

/// Longitud del `jti`: 32 caracteres aleatorios alfanuméricos.
///
/// La misma que el `state`/`nonce` del login: con 32 caracteres alfanuméricos la
/// probabilidad de que dos emisiones colisionen es despreciable.
const JTI_LENGTH: usize = 32;

/// Un identificador aleatorio de 32 caracteres alfanuméricos.
///
/// Es el equivalente del `state`/`nonce` del login —que vive en `src/auth/oidc.rs` y no
/// se puede reutilizar desde aquí—, con la misma longitud y el mismo alfabeto.
fn identificador_de_sesion() -> String {
    use rand::Rng;

    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(JTI_LENGTH)
        .map(char::from)
        .collect()
}

/// Emite el JWT de sesión firmado con `HS256` y `secret`.
///
/// Devuelve el token, no la cookie: quien lo llame decide si además lo envuelve
/// en una cabecera `Set-Cookie`.
pub fn issue(secret: &SecretString, sub: String, email: String) -> Result<String, AppError> {
    let emitido = get_current_timestamp();
    let claims = Claims {
        sub,
        email,
        iat: emitido,
        exp: emitido + SESSION_LIFETIME.as_secs(),
        jti: identificador_de_sesion(),
    };

    let cabecera = Header::new(Algorithm::HS256);
    // La clave entra por el tipo que redacta y solo sale por `expose`, en el
    // único sitio donde hace falta: firmar.
    let clave =
        EncodingKey::from_secret(secret.expose().as_bytes()).expect("clave de firma inválida");

    encode(&cabecera, &claims, &clave).map_err(|error| {
        tracing::error!(%error, "no se pudo firmar el JWT de sesión");
        AppError::Other("no se pudo emitir la sesión".to_owned())
    })
}

/// Verifica la firma, el algoritmo y la vigencia de un JWT de sesión.
///
/// Rechaza con [`AppError::Unauthorized`] todo token mal firmado, firmado con
/// otra clave, caducado o manipulado. La cookie **ausente** no llega hasta aquí:
/// la rechaza el *gate* de la superficie protegida antes de llamar a esta
/// función, que trabaja sobre un token ya extraído.
pub fn verify(secret: &SecretString, token: &str) -> Result<Claims, AppError> {
    // El algoritmo se fija aquí y no se lee de la cabecera del token: aceptar el
    // que traiga el propio token es la confusión de algoritmo de manual.
    let mut validacion = Validation::new(Algorithm::HS256);
    // La sesión no declara `aud` —el panel es su único destinatario— y hoy el
    // defecto de `Validation` tampoco lo rechazaría por ausencia: sin `aud` en la
    // validación, la rama que lo comprueba no se dispara. Se desactiva para que
    // el día que la sesión lleve un `aud` no quede a medio comprobar en silencio:
    // o se valida de verdad, con su valor esperado, o no se valida.
    validacion.validate_aud = false;
    // Sin margen de cortesía sobre `exp`: «`exp` en vigor» es literal. El
    // `leeway` que trae `Validation` por defecto —60 segundos— no cubre ningún
    // desfase entre relojes, porque no hay dos: el navegador no valida el JWT,
    // solo guarda la cookie, y el único reloj que interviene es el de este
    // proceso, que firma y verifica con el mismo. Lo único que haría ese minuto
    // es **alargar la vida de una sesión ya caducada**.
    validacion.leeway = 0;

    let clave =
        DecodingKey::from_secret(secret.expose().as_bytes()).expect("clave de firma inválida");

    decode::<Claims>(token, &clave, &validacion)
        .map(|datos| datos.claims)
        .map_err(|error| {
            // El detalle se queda en el registro, que es donde el operador lo
            // necesita; el cliente recibe el 401 con su motivo.
            tracing::debug!(%error, "cookie de sesión rechazada");
            AppError::Unauthorized("la cookie de sesión no es válida".to_owned())
        })
}

/// Construye la cookie de sesión con el JWT dado.
///
/// El atributo `Secure` es **incondicional**: sin él la cookie viajaría en
/// claro, y una sesión interceptable es peor que una sesión que no se establece.
/// Quien decide si el despliegue es admisible es el arranque —en modo OIDC
/// `OIDC_REDIRECT_URL` tiene que ser `https`—, no la forma de la respuesta.
pub fn session_cookie(token: String) -> Result<Cookie<'static>, AppError> {
    // El crate `cookie` espera una duración del crate `time`, que es una
    // dependencia transitiva y no se puede nombrar desde aquí. La conversión
    // desde `std::time::Duration` deja que el compilador infiera el tipo del
    // parámetro de `max_age`; con 8 horas no puede fallar, pero el error se
    // propaga tipado en vez de recurrir a un `unwrap`.
    let max_age = SESSION_LIFETIME.try_into().map_err(|_| {
        AppError::Other("la vida de la sesión no cabe en el Max-Age de la cookie".to_owned())
    })?;

    Ok(Cookie::build((SESSION_COOKIE_NAME, token))
        .http_only(true)
        .same_site(SameSite::Strict)
        .path("/")
        .secure(true)
        .max_age(max_age)
        .build())
}

#[cfg(test)]
mod tests {
    use axum_extra::extract::cookie::SameSite;

    use super::{Claims, SESSION_COOKIE_NAME, SESSION_LIFETIME, issue, session_cookie, verify};
    use crate::error::AppError;
    use crate::secret::SecretString;

    /// Clave de firma de la sesión, con la longitud de sobra.
    const SECRET: &str = "clave-de-firma-distinguible-000000000000000000000000000000000000";
    /// Otra clave de firma, distinguible de la anterior: es la que no vale.
    const OTHER_SECRET: &str = "otra-clave-de-firma-000000000000000000000000000000000000000000";
    /// Usuario distinguible de la sesión.
    const SUB: &str = "usuario-distinguible-1";
    /// Correo distinguible de la sesión.
    const EMAIL: &str = "operador-distinguible@example.test";
    /// ID token del proveedor, con forma de JWT ajeno: no puede pasar por sesión.
    const ID_TOKEN_DEL_PROVEEDOR: &str =
        "eyJhbGciOiJSUzI1NiJ9.ID-TOKEN-DEL-PROVEEDOR.firma-del-proveedor";

    /// Clave de firma, envuelta en el tipo que redacta.
    fn secret() -> SecretString {
        SecretString::new(SECRET.to_owned())
    }

    /// La otra clave de firma, la que no debe validar la sesión.
    fn otro_secreto() -> SecretString {
        SecretString::new(OTHER_SECRET.to_owned())
    }

    /// Emite una sesión con los valores distinguibles de estas pruebas.
    fn sesion() -> String {
        issue(&secret(), SUB.to_owned(), EMAIL.to_owned()).expect("la emisión no puede fallar")
    }

    /// Cancela la firma de un JWT alterando un carácter de su contenido.
    ///
    /// Es una manipulación real: el token sigue teniendo tres partes y sigue
    /// siendo base64url, pero ya no lo respalda la firma original.
    fn manipular(token: &str) -> String {
        let mut caracteres: Vec<char> = token.chars().collect();
        let posicion = caracteres.len() / 2;

        if let Some(caracter) = caracteres.get_mut(posicion) {
            *caracter = if *caracter == 'a' { 'b' } else { 'a' };
        }

        caracteres.into_iter().collect()
    }

    /// Firma un JWT de sesión con el `exp` indicado, saltándose `issue`.
    ///
    /// Es lo que permite fabricar un token caducado: la emisión real siempre
    /// pone `exp` a ocho horas vista.
    fn firmar_con_caducidad(exp: u64) -> String {
        let claims = Claims {
            sub: SUB.to_owned(),
            email: EMAIL.to_owned(),
            iat: exp - SESSION_LIFETIME.as_secs(),
            exp,
            jti: "jti-de-prueba-de-caducidad-0000000".to_owned(),
        };

        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes())
                .expect("clave de prueba inválida"),
        )
        .expect("el token de prueba debe poder firmarse")
    }

    /// Claves del payload de un JWT, ordenadas y sin verificar la firma.
    fn claves_del_payload(token: &str) -> Vec<String> {
        let claims = payload(token);

        let mut claves: Vec<String> = claims
            .as_object()
            .expect("los claims deben ser un objeto JSON")
            .keys()
            .cloned()
            .collect();
        claves.sort();

        claves
    }

    /// El payload de un JWT como JSON, sin verificar la firma.
    fn payload(token: &str) -> serde_json::Value {
        jsonwebtoken::dangerous::insecure_decode_claims(token)
            .expect("el payload debe poder leerse como JSON")
    }

    /// Firma un payload JSON **crudo**, saltándose [`Claims`].
    ///
    /// Es lo que permite fabricar un JWT que `Claims` no aceptaría —sin `jti`, o con un claim de
    /// más— para probar que el verificador lo rechaza. Si se construyera con `Claims`, no habría
    /// forma de emitir un token inválido.
    fn firmar_payload(claims: &serde_json::Value) -> String {
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            claims,
            &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes())
                .expect("clave de prueba inválida"),
        )
        .expect("el payload de prueba debe poder firmarse")
    }

    /// Los cuatro claims base de una sesión, con el `exp` dado y **sin** `jti`.
    ///
    /// Es la sesión «vieja»: la que se emitió antes de que el `jti` existiera. El `jti` se añade
    /// aparte en cada prueba que lo necesite.
    fn claims_sin_jti(exp: u64) -> serde_json::Value {
        serde_json::json!({
            "sub": SUB,
            "email": EMAIL,
            "iat": exp - SESSION_LIFETIME.as_secs(),
            "exp": exp,
        })
    }

    #[test]
    fn los_atributos_de_la_cookie() {
        let cookie = session_cookie(sesion()).expect("la cookie se construye");

        assert_eq!(
            cookie.name(),
            SESSION_COOKIE_NAME,
            "el logout tendrá que borrar exactamente esta cookie"
        );
        assert_eq!(
            cookie.http_only(),
            Some(true),
            "la cookie debe ser HttpOnly"
        );
        assert_eq!(
            cookie.same_site(),
            Some(SameSite::Strict),
            "la cookie debe ser SameSite=Strict"
        );
        assert_eq!(
            cookie.path(),
            Some("/"),
            "la cookie debe valer para todo el panel"
        );
        assert!(
            cookie.max_age().is_some(),
            "la cookie debe llevar Max-Age, o el navegador la trataría de sesión"
        );

        // Y el renderizado, que es lo que viaja de verdad en la cabecera.
        let cabecera = cookie.to_string();

        for atributo in [
            "HttpOnly",
            "SameSite=Strict",
            "Path=/",
            "Max-Age=",
            "Secure",
        ] {
            assert!(
                cabecera.contains(atributo),
                "la Set-Cookie no trae {atributo}: {cabecera}"
            );
        }
    }

    #[test]
    fn el_secure_no_depende_del_esquema_de_retorno() {
        // El atributo es incondicional: quien decide si el despliegue es admisible es el arranque
        // —con OIDC la URL de retorno tiene que ser `https`—, no la forma de la respuesta, y
        // `session_cookie` ni siquiera recibe esa URL. La cookie va `Secure` siempre.
        let cookie = session_cookie(sesion()).expect("la cookie se construye");

        assert_eq!(
            cookie.secure(),
            Some(true),
            "la cookie tiene que ir Secure sin depender de ninguna URL de retorno"
        );
        assert!(
            cookie.to_string().contains("Secure"),
            "la Set-Cookie tiene que declarar Secure: {cookie}"
        );
    }

    #[test]
    fn los_claims_de_la_sesion_son_los_cinco_sin_roles() {
        let token = sesion();

        let claves = claves_del_payload(&token);

        assert_eq!(
            claves,
            ["email", "exp", "iat", "jti", "sub"],
            "los claims de la sesión deben ser exactamente los cinco —con el `jti` que la \
             identifica para poder revocarla—: {token}"
        );

        // El SRS no define ni un rol, así que la superficie no se inventa.
        for rol in ["role", "roles", "rol"] {
            assert!(
                !claves.iter().any(|clave| clave == rol),
                "la sesión lleva el claim de rol {rol}: {token}"
            );
        }
    }

    #[test]
    fn la_vida_de_la_sesion_es_una_constante_de_ocho_horas() {
        assert_eq!(
            SESSION_LIFETIME.as_secs(),
            8 * 60 * 60,
            "la vida de la sesión debe ser de 8 horas"
        );

        let token = sesion();
        let claims = verify(&secret(), &token).expect("el JWT emitido debe verificarse");
        let cookie = session_cookie(token).expect("la cookie se construye");

        let max_age = cookie
            .max_age()
            .map(|duracion| duracion.whole_seconds())
            .expect("la cookie debe llevar Max-Age");

        assert_eq!(
            max_age,
            SESSION_LIFETIME.as_secs() as i64,
            "el Max-Age de la cookie y la constante de vida deben coincidir"
        );
        assert_eq!(
            claims.exp - claims.iat,
            SESSION_LIFETIME.as_secs(),
            "el exp del JWT y la constante de vida deben coincidir"
        );
    }

    #[test]
    fn una_cookie_firmada_con_otra_clave_no_se_acepta() {
        let error = verify(&otro_secreto(), &sesion())
            .expect_err("una clave distinta de KESTO_SECRET no puede validar la sesión");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }

    #[test]
    fn una_cookie_caducada_no_se_acepta() {
        let error = verify(
            &secret(),
            &firmar_con_caducidad(jsonwebtoken::get_current_timestamp() - 60 * 60),
        )
        .expect_err("una sesión caducada no se acepta");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }

    #[test]
    fn una_cookie_con_el_exp_apenas_pasado_no_se_acepta() {
        // Este es el candado de `validacion.leeway = 0`, y el único test que lo
        // sostiene: `exp` treinta segundos atrás lo rechaza el leeway cero y lo
        // **aceptaría** el de cortesía que trae `Validation::new` por defecto
        // —sesenta segundos—, de modo que revertir esa decisión pone este test
        // en rojo. No es «otro caso de caducado»: es el que distingue las dos
        // situaciones. Y el margen no cubriría ningún desfase entre relojes,
        // porque no hay dos: el navegador no valida el JWT, solo guarda la
        // cookie, y el único reloj que interviene es el de este proceso, que
        // firma y verifica con el mismo. Lo único que haría es alargar la vida
        // de una sesión ya caducada.
        let error = verify(
            &secret(),
            &firmar_con_caducidad(jsonwebtoken::get_current_timestamp() - 30),
        )
        .expect_err("una sesión caducada hace 30 segundos no se acepta");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }

    #[test]
    fn una_cookie_manipulada_no_se_acepta() {
        let error = verify(&secret(), &manipular(&sesion()))
            .expect_err("alterar el contenido sin volver a firmarlo no puede colar");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }

    #[test]
    fn el_payload_de_la_cookie_son_exactamente_los_cinco_claims() {
        // Es un candado del **esquema del payload**, no una prueba de fuga por
        // marcador: en M1 `issue` no tiene por dónde recibir un ID token, así que
        // no hay camino en el que acabe en la cookie. La prueba de fuga de verdad
        // —credenciales distinguibles buscadas literalmente en el log de un flujo
        // completo— es el escenario 1.38, en `src/api/auth.rs`.
        let token = sesion();
        let cookie = session_cookie(token.clone()).expect("la cookie se construye");

        assert_eq!(
            cookie.value(),
            token,
            "la cookie debe llevar únicamente el JWT de sesión"
        );

        // La superficie del JWT es lo que lo garantiza: con exactamente cinco
        // claims no hay dónde meter el ID token ni el token de acceso, y
        // cualquier claim de más rompe esta igualdad.
        assert_eq!(
            claves_del_payload(&token),
            ["email", "exp", "iat", "jti", "sub"],
            "la sesión no puede llevar claims del proveedor: {token}"
        );

        // Y si el proveedor hubiera dejado su ID token en la cookie, tampoco
        // valdría como sesión: aquí solo firma Kesto, con KESTO_SECRET, así que
        // un token `RS256` del proveedor no pasa la comprobación de algoritmo.
        assert!(
            verify(&secret(), ID_TOKEN_DEL_PROVEEDOR).is_err(),
            "un token del proveedor no puede pasar por sesión de Kesto"
        );
    }

    /// 1.1 — Cada emisión lleva un `jti` propio: no vacío y distinto del de otra emisión.
    ///
    /// Sin identificador por emisión no hay nada que revocar por sesión: dos cookies
    /// distintas del mismo operador serían indistinguibles y el cierre de una cerraría
    /// las dos, o ninguna.
    #[test]
    fn cada_emision_lleva_un_jti_propio() {
        let primero = sesion();
        let segundo = sesion();

        let jti_primero = payload(&primero)["jti"]
            .as_str()
            .expect("la sesión tiene que llevar un `jti` de texto")
            .to_owned();
        let jti_segundo = payload(&segundo)["jti"]
            .as_str()
            .expect("la sesión tiene que llevar un `jti` de texto")
            .to_owned();

        assert!(
            !jti_primero.is_empty(),
            "el `jti` emitido no puede estar vacío"
        );
        assert_eq!(
            jti_primero.chars().count(),
            32,
            "el `jti` es un identificador aleatorio de 32 caracteres: {jti_primero}"
        );
        assert_ne!(
            jti_primero, jti_segundo,
            "dos emisiones no pueden compartir `jti`: cada sesión necesita el suyo"
        );
    }

    /// 1.1 — `verify` devuelve el `jti`, el mismo que viaja en el token.
    #[test]
    fn verify_devuelve_el_jti_de_la_sesion() {
        let token = sesion();
        let claims = verify(&secret(), &token).expect("el JWT emitido debe verificarse");
        let claims = serde_json::to_value(&claims).expect("los claims se serializan");

        assert!(
            claims["jti"].as_str().is_some_and(|jti| !jti.is_empty()),
            "`verify` tiene que devolver un `jti` no vacío: {claims}"
        );
        assert_eq!(
            claims["jti"],
            payload(&token)["jti"],
            "el `jti` que devuelve `verify` no es el del token"
        );
    }

    /// 1.1 — Una cookie **sin** `jti` no verifica: el `jti` es obligatorio.
    ///
    /// Es lo que cierra el agujero de las sesiones viejas: si el `jti` fuera opcional,
    /// una cookie sin él no se podría revocar y el cierre sería un no-op en silencio.
    #[test]
    fn una_cookie_sin_jti_no_se_acepta() {
        let sin_jti = firmar_payload(&claims_sin_jti(
            jsonwebtoken::get_current_timestamp() + SESSION_LIFETIME.as_secs(),
        ));

        let error = verify(&secret(), &sin_jti)
            .expect_err("una sesión sin `jti` no se puede revocar, así que no se acepta");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }

    /// El `deny_unknown_fields` de `Claims` sigue en pie: un claim de autorización no cabe.
    /// (Contrapeso ya verde: fija que la frontera mono-operador no admite roles.)
    #[test]
    fn un_claim_de_rol_no_cabe_en_la_sesion() {
        let mut con_rol =
            claims_sin_jti(jsonwebtoken::get_current_timestamp() + SESSION_LIFETIME.as_secs());
        let objeto = con_rol
            .as_object_mut()
            .expect("los claims de prueba son un objeto");
        objeto.insert(
            "jti".to_owned(),
            serde_json::Value::String("jti-de-prueba-000000000000000000".to_owned()),
        );
        objeto.insert(
            "role".to_owned(),
            serde_json::Value::String("admin".to_owned()),
        );

        let error = verify(&secret(), &firmar_payload(&con_rol))
            .expect_err("la sesión no admite claims de autorización: no hay roles");

        assert!(
            matches!(error, AppError::Unauthorized(_)),
            "el rechazo debe ser un 401 tipado: {error}"
        );
    }
}
