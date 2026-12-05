//! Qué `endpoint` de S3 es admisible.
//!
//! El `endpoint` lo escribe el operador y Kesto lo usa para **conectar**: es el único campo
//! de una fila de repositorio que decide a dónde va el proceso. Sin comprobación, quien ya
//! tiene una sesión de operador puede apuntarlo al loopback del propio Kesto —su API, su
//! base, el socket del daemon— o a la dirección de metadatos de la instancia, donde viven
//! las credenciales de la máquina.
//!
//! Lo que cierra es el valor **literal**: el esquema, las credenciales embebidas —que acabarían
//! en la fila y en los registros—, el loopback —con el nombre `localhost`—, la dirección de
//! enlace local, la de metadatos y la no especificada. El permiso para destinos inseguros solo
//! rebaja el esquema y el loopback; el resto no se rebaja nunca.
//!
//! Lo que este módulo **sí** hace con el nombre es resolverlo: [`validar_resuelto`] consulta el
//! resolvedor que se le pasa y juzga **todas** las direcciones que devuelve. [`validar`] y
//! [`comprobar`] son la mitad **sin red** —la forma del valor y qué falta por juzgar—, y las usan
//! las pruebas y quien solo necesita decidir sin consultar un resolvedor.
//!
//! Lo que no se cierra es la **dirección de la conexión**: entre la consulta y la conexión cabe un
//! cambio de DNS, y el cliente S3 no ofrece el punto de enganche para fijarla. Queda declarado como
//! limitación.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// Clase por la que se rechaza una dirección.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DireccionRechazada {
    /// La dirección es el loopback y no hay permiso para destinos inseguros.
    Loopback,
    /// La dirección pertenece al rango de enlace local.
    EnlaceLocal,
    /// La dirección es la de metadatos de la instancia.
    Metadatos,
    /// La dirección no está especificada.
    NoEspecificada,
}

/// Por qué no se admite un `endpoint`.
///
/// Se distinguen los motivos porque el operador arregla cada uno de una manera: un esquema
/// `http` se arregla poniendo `https` —o declarando el permiso—, una dirección de metadatos
/// no se arregla declarando nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// El valor no es una URL absoluta con esquema y host.
    NoEsUnaUrlAbsoluta,
    /// El esquema no es `https` ni, con el permiso declarado, `http`.
    EsquemaNoAdmitido,
    /// El host es una dirección de enlace local (`169.254.0.0/16`, `fe80::/10`).
    EnlaceLocal,
    /// El host es la dirección de metadatos de la instancia.
    Metadatos,
    /// El host es la dirección no especificada (`0.0.0.0`, `::`).
    NoEspecificada,
    /// La URL lleva credenciales embebidas.
    CredencialesEmbebidas,
    /// El host es el loopback y no hay permiso para destinos inseguros.
    Loopback,
    /// El host es un nombre local y no hay permiso para destinos inseguros.
    NombreLocal,
    /// El nombre resuelve a una dirección que no se admite.
    NombreResuelveA(DireccionRechazada),
}

impl std::fmt::Display for Motivo {
    fn fmt(&self, formateador: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let texto = match self {
            Self::NoEsUnaUrlAbsoluta => "no es una URL absoluta con esquema y host",
            Self::EsquemaNoAdmitido => "el esquema tiene que ser `https`",
            Self::EnlaceLocal => "el host es una dirección de enlace local",
            Self::Metadatos => "el host es una dirección de metadatos de la instancia",
            Self::NoEspecificada => "el host es la dirección no especificada",
            Self::CredencialesEmbebidas => "la URL no puede llevar credenciales embebidas",
            Self::Loopback => "el host es el loopback y no hay permiso para destinos inseguros",
            Self::NombreLocal => "el nombre es local y no hay permiso para destinos inseguros",
            Self::NombreResuelveA(clase) => match clase {
                DireccionRechazada::Loopback => {
                    "el nombre resuelve a una dirección de loopback y no hay permiso para destinos inseguros"
                }
                DireccionRechazada::EnlaceLocal => {
                    "el nombre resuelve a una dirección de enlace local"
                }
                DireccionRechazada::Metadatos => {
                    "el nombre resuelve a la dirección de metadatos de la instancia"
                }
                DireccionRechazada::NoEspecificada => {
                    "el nombre resuelve a la dirección no especificada"
                }
            },
        };

        formateador.write_str(texto)
    }
}

/// El `endpoint` de una fila de repositorio no se puede admitir.
///
/// El mensaje **no** repite la URL recibida: la escribió el operador, puede llevar
/// credenciales embebidas y acabaría en un registro o en el cuerpo de una respuesta.
#[derive(Debug, thiserror::Error)]
#[error("el campo `endpoint` no es admisible: {motivo}")]
pub struct ErrorDeEndpoint {
    /// Qué hace inadmisible el valor.
    pub motivo: Motivo,
}

/// Comprueba que un `endpoint` se puede usar.
///
/// El permiso `permitir_inseguro` rebaja **dos** cosas a la vez: el esquema (`http` se admite)
/// y el loopback —con su nombre `localhost`—. Son el mismo caso, «el destino está en mi propia
/// máquina y en claro», que es lo que hacen el desarrollo local y la batería. Lo que **no**
/// rebaja nunca es la dirección de enlace local, la de metadatos ni la no especificada: no hay
/// laboratorio que necesite alcanzar el servicio de metadatos, y dejarlas fuera mantiene
/// cerrado el agujero más caro incluso con el permiso puesto.
///
/// # Errors
///
/// Devuelve [`ErrorDeEndpoint`] nombrando el motivo cuando el valor no es admisible.
pub fn validar(valor: &str, permitir_inseguro: bool) -> Result<(), ErrorDeEndpoint> {
    let url = Url::parse(valor.trim()).map_err(|_| rechazo(Motivo::NoEsUnaUrlAbsoluta))?;

    // Las credenciales embebidas se rechazan **siempre**, también con el permiso declarado:
    // acabarían en la fila y en los registros, y el destino no las necesita —la credencial del
    // repositorio es un campo aparte—.
    if !url.username().is_empty() || url.password().is_some() {
        return Err(rechazo(Motivo::CredencialesEmbebidas));
    }

    match url.scheme() {
        "https" => {}
        "http" if permitir_inseguro => {}
        _ => return Err(rechazo(Motivo::EsquemaNoAdmitido)),
    }

    let Some(host) = url.host() else {
        return Err(rechazo(Motivo::NoEsUnaUrlAbsoluta));
    };

    match host {
        Host::Ipv4(direccion) => validar_direccion(IpAddr::V4(direccion), permitir_inseguro),
        Host::Ipv6(direccion) => validar_direccion(IpAddr::V6(direccion), permitir_inseguro),
        Host::Domain(nombre) => validar_nombre(nombre, permitir_inseguro),
    }
}

/// Qué falta por comprobar de un `endpoint` bien formado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comprobacion {
    /// No hay nada más que juzgar.
    Admisible,
    /// El host es un nombre: hay que resolverlo y juzgar sus direcciones.
    Resolver { nombre: String, puerto: u16 },
}

/// De dónde salen las direcciones de un nombre.
///
/// Devuelve un futuro **boxeado** para que el trait sea object-safe: el estado lleva el resolvedor
/// como `Arc<dyn Resolutor>` y las pruebas inyectan el suyo sin que cambie el tipo del estado.
pub trait Resolutor: Send + Sync {
    fn resolver(
        &self,
        nombre: &str,
        puerto: u16,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<IpAddr>>> + Send + '_>>;
}

/// Tope de la consulta de resolución en el borde.
///
/// Un resolvedor colgado no puede dejar el `PUT` esperando. Agotado el plazo se trata como
/// «no se pudo juzgar», el mismo trato que un fallo de resolución: no hay dirección que
/// juzgar y no se rechaza.
///
/// No se prueba con un resolvedor que no termina: el plazo vive en la implementación del
/// sistema y probarlo exigiría red. Lo que sí se prueba es que un resolvedor que devuelve
/// `None` —el camino en el que desembocan tanto el fallo como el plazo— admite el nombre.
const ESPERA_MAXIMA_DE_RESOLUCION: std::time::Duration = std::time::Duration::from_secs(3);

/// El resolvedor del sistema.
pub struct ResolutorDelSistema;

impl Resolutor for ResolutorDelSistema {
    fn resolver(
        &self,
        nombre: &str,
        puerto: u16,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<IpAddr>>> + Send + '_>> {
        let nombre = nombre.to_owned();
        Box::pin(async move {
            // Un fallo de resolución **no** es un rechazo: no hay dirección que juzgar, y un corte
            // de DNS no debe bloquear una edición. Por eso se devuelve `None` y no un error. El
            // plazo agotado cae en el mismo camino: no se pudo juzgar y no se rechaza.
            tokio::time::timeout(
                ESPERA_MAXIMA_DE_RESOLUCION,
                tokio::net::lookup_host((nombre.as_str(), puerto)),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .map(|direcciones| direcciones.map(|direccion| direccion.ip()).collect())
        })
    }
}

/// Comprueba la forma de un `endpoint` y dice qué falta por juzgar.
///
/// # Errors
///
/// Devuelve [`ErrorDeEndpoint`] nombrando el motivo cuando el valor no es admisible.
pub fn comprobar(valor: &str, permitir_inseguro: bool) -> Result<Comprobacion, ErrorDeEndpoint> {
    validar(valor, permitir_inseguro)?;

    // `validar` acaba de aceptar el valor, así que el análisis no puede fallar; si lo hiciera,
    // el valor no es una URL y ese es el motivo que se devuelve.
    let url = Url::parse(valor.trim()).map_err(|_| rechazo(Motivo::NoEsUnaUrlAbsoluta))?;
    let Some(Host::Domain(nombre)) = url.host() else {
        return Ok(Comprobacion::Admisible);
    };

    let nombre = normalizar_nombre(nombre);
    if es_nombre_local(&nombre) {
        // Se rechaza o se admite por su forma, pero no se resuelve.
        return Ok(Comprobacion::Admisible);
    }

    // El esquema ya está validado, así que el puerto por omisión siempre existe (443/80).
    let puerto = url.port_or_known_default().unwrap_or(443);
    Ok(Comprobacion::Resolver { nombre, puerto })
}

/// Comprueba las direcciones a las que resuelve un nombre.
///
/// # Errors
///
/// Devuelve [`ErrorDeEndpoint`] nombrando el motivo cuando alguna dirección no se admite.
pub fn comprobar_direcciones(
    direcciones: &[IpAddr],
    permitir_inseguro: bool,
) -> Result<(), ErrorDeEndpoint> {
    for &direccion in direcciones {
        if let Some(clase) = clase_de_rechazo(direccion, permitir_inseguro) {
            return Err(rechazo(Motivo::NombreResuelveA(clase)));
        }
    }
    Ok(())
}

/// Comprueba la forma de un `endpoint` y, si es un nombre, sus direcciones resueltas.
///
/// # Errors
///
/// Devuelve [`ErrorDeEndpoint`] nombrando el motivo cuando el valor o sus direcciones no se
/// admiten.
pub async fn validar_resuelto<R: Resolutor + ?Sized>(
    valor: &str,
    permitir_inseguro: bool,
    resolutor: &R,
) -> Result<(), ErrorDeEndpoint> {
    match comprobar(valor, permitir_inseguro)? {
        Comprobacion::Admisible => Ok(()),
        Comprobacion::Resolver { nombre, puerto } => {
            match resolutor.resolver(&nombre, puerto).await {
                None => Ok(()),
                Some(direcciones) if direcciones.is_empty() => Ok(()),
                Some(direcciones) => comprobar_direcciones(&direcciones, permitir_inseguro),
            }
        }
    }
}

/// Construye el rechazo de un motivo.
fn rechazo(motivo: Motivo) -> ErrorDeEndpoint {
    ErrorDeEndpoint { motivo }
}

/// Desmapea la IPv4 embebida en una IPv6, si la lleva.
///
/// Una IPv6 puede **contener** una IPv4, y en Linux esa dirección conecta a la IPv4 real: sin
/// desmapearla, `is_loopback()`, `is_unspecified()` y la comprobación de enlace local miran la
/// IPv6 —donde las tres dan `false`— y `https://[::ffff:127.0.0.1]:9000/` se saltaría justo la
/// regla que este módulo existe para hacer cumplir. Se juzga, por tanto, la dirección que de
/// verdad se va a alcanzar.
///
/// Cubre las dos formas que enrutan a una IPv4: la **IPv4-mapeada** `::ffff:a.b.c.d` (RFC 4291),
/// que es la que usa el doble pila, y el prefijo **NAT64** bien conocido `64:ff9b::/96` (RFC
/// 6052), donde el traductor vuelve a poner esa IPv4 en el destino. La forma **IPv4-compatible**
/// `::a.b.c.d` (RFC 4291, obsoleta y sin ruta en Linux) se deja sin desmapear a propósito: no
/// conecta a ninguna IPv4 y tratarla como tal confundiría `::1` con `0.0.0.1`.
fn ip_sin_envolver(ip: IpAddr) -> IpAddr {
    let IpAddr::V6(direccion) = ip else {
        return ip;
    };

    if let Some(mapeada) = direccion.to_ipv4_mapped() {
        return IpAddr::V4(mapeada);
    }

    // `64:ff9b::/96`: los seis primeros segmentos son el prefijo; los dos últimos, la IPv4.
    let segmentos = direccion.segments();
    if segmentos[..6] == [0x0064, 0xff9b, 0, 0, 0, 0] {
        let embebida = u32::from(segmentos[6]) << 16 | u32::from(segmentos[7]);
        return IpAddr::V4(Ipv4Addr::from(embebida));
    }

    ip
}

/// La clase por la que se rechaza una dirección, si se rechaza.
///
/// El orden importa y es el que ya tenía [`validar_direccion`]: la dirección de metadatos
/// `169.254.169.254` vive dentro del enlace local y tiene que nombrarse antes que él.
fn clase_de_rechazo(ip: IpAddr, permitir_inseguro: bool) -> Option<DireccionRechazada> {
    let ip = ip_sin_envolver(ip);

    if es_de_metadatos(ip) {
        return Some(DireccionRechazada::Metadatos);
    }

    if es_de_enlace_local(ip) {
        return Some(DireccionRechazada::EnlaceLocal);
    }

    if ip.is_unspecified() {
        return Some(DireccionRechazada::NoEspecificada);
    }

    if ip.is_loopback() && !permitir_inseguro {
        return Some(DireccionRechazada::Loopback);
    }

    None
}

/// Comprueba una dirección literal.
///
/// El orden de las comprobaciones es el de [`clase_de_rechazo`]: primero lo que no se rebaja
/// nunca, después lo que sí.
fn validar_direccion(ip: IpAddr, permitir_inseguro: bool) -> Result<(), ErrorDeEndpoint> {
    let Some(clase) = clase_de_rechazo(ip, permitir_inseguro) else {
        return Ok(());
    };

    // La clase se traduce al motivo de siempre, que es el que nombran los `400` del borde.
    let motivo = match clase {
        DireccionRechazada::Metadatos => Motivo::Metadatos,
        DireccionRechazada::EnlaceLocal => Motivo::EnlaceLocal,
        DireccionRechazada::NoEspecificada => Motivo::NoEspecificada,
        // El loopback es lo que el permiso rebaja: apuntar al propio Kesto —su API, su base, el
        // socket del daemon— es lo que un despliegue no puede permitirse y lo que un laboratorio
        // local hace a diario.
        DireccionRechazada::Loopback => Motivo::Loopback,
    };

    Err(rechazo(motivo))
}

/// Comprueba un nombre de host.
///
/// Aquí **no** se resuelve: se juzga la forma, y un `localhost` se rechaza sin consultar al
/// resolvedor. La resolución y el juicio de sus direcciones viven en [`validar_resuelto`], que es
/// la entrada con red del módulo; esta función es la mitad sin red que comparten las dos.
fn validar_nombre(nombre: &str, permitir_inseguro: bool) -> Result<(), ErrorDeEndpoint> {
    let nombre = normalizar_nombre(nombre);

    if es_nombre_local(&nombre) && !permitir_inseguro {
        return Err(rechazo(Motivo::NombreLocal));
    }

    Ok(())
}

/// El nombre como se compara: sin el punto final de la raíz y en minúsculas.
fn normalizar_nombre(nombre: &str) -> String {
    nombre.trim_end_matches('.').to_ascii_lowercase()
}

/// ¿Es un nombre local, que se juzga por su forma y nunca se resuelve?
fn es_nombre_local(nombre: &str) -> bool {
    nombre == "localhost" || nombre.ends_with(".localhost")
}

/// ¿Es una dirección de enlace local (`169.254.0.0/16`, `fe80::/10`)?
fn es_de_enlace_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(direccion) => direccion.is_link_local(),
        // `fe80::/10`: los diez bits de más peso del primer segmento.
        IpAddr::V6(direccion) => (direccion.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// ¿Es una dirección de metadatos de la instancia?
///
/// La de IPv4 vive dentro del enlace local, pero se nombra aparte para que el motivo diga lo
/// que es: es la dirección donde el proveedor de la máquina deja sus credenciales.
fn es_de_metadatos(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(direccion) => direccion == Ipv4Addr::new(169, 254, 169, 254),
        // `fd00:ec2::254`, la dirección de metadatos IPv6 de AWS.
        IpAddr::V6(direccion) => direccion == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::{
        Comprobacion, DireccionRechazada, Motivo, Resolutor, comprobar, comprobar_direcciones,
        validar, validar_resuelto,
    };

    /// Un resolvedor que contesta siempre lo mismo, sin consultar la red.
    struct ResolvedorFijo(Option<Vec<IpAddr>>);

    impl Resolutor for ResolvedorFijo {
        fn resolver(
            &self,
            _n: &str,
            _p: u16,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<IpAddr>>> + Send + '_>>
        {
            let valor = self.0.clone();
            Box::pin(async move { valor })
        }
    }

    /// Un resolvedor que revienta si se le consulta.
    struct ResolvedorQueNoSeLlama;

    impl Resolutor for ResolvedorQueNoSeLlama {
        fn resolver(
            &self,
            _n: &str,
            _p: u16,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<IpAddr>>> + Send + '_>>
        {
            Box::pin(async move { panic!("no se debe resolver un nombre local") })
        }
    }

    /// Un `endpoint` público por `https`: el caso bueno.
    const PUBLICO: &str = "https://minio.example.com/";

    /// El motivo con el que se rechaza un valor, o un fallo de la prueba si se aceptó.
    fn motivo(valor: &str, permitir_inseguro: bool) -> Motivo {
        validar(valor, permitir_inseguro)
            .expect_err(&format!("`{valor}` tenía que rechazarse"))
            .motivo
    }

    #[test]
    fn un_endpoint_por_https_se_acepta() {
        assert!(
            validar(PUBLICO, false).is_ok(),
            "un host público por https se admite"
        );
        assert!(
            validar("https://10.0.0.5:9000/", false).is_ok(),
            "el rango privado se admite: es el caso del S3 autoalojado, el uso principal"
        );
        assert!(
            validar("https://192.168.1.10:9000/", false).is_ok(),
            "el rango privado se admite"
        );
        assert!(
            validar("https://[fc00::1]:9000/", false).is_ok(),
            "el rango privado IPv6 también se admite"
        );
    }

    #[test]
    fn el_esquema_http_se_rechaza_salvo_con_permiso() {
        assert_eq!(
            motivo("http://minio.example.com/", false),
            Motivo::EsquemaNoAdmitido,
            "sin permiso, el esquema tiene que ser https"
        );
        assert!(
            validar("http://minio.example.com/", true).is_ok(),
            "con el permiso declarado, el esquema http se admite"
        );
    }

    #[test]
    fn el_loopback_se_rechaza_salvo_con_permiso() {
        assert_eq!(
            motivo("https://127.0.0.1:9000/", false),
            Motivo::Loopback,
            "el loopback IPv4 se rechaza sin permiso"
        );
        assert_eq!(
            motivo("https://[::1]:9000/", false),
            Motivo::Loopback,
            "el loopback IPv6 se rechaza sin permiso"
        );
        assert_eq!(
            motivo("https://localhost:9000/", false),
            Motivo::NombreLocal,
            "el nombre localhost se rechaza sin permiso"
        );
        assert_eq!(
            motivo("https://algo.localhost/", false),
            Motivo::NombreLocal,
            "cualquier nombre bajo localhost se rechaza sin permiso"
        );

        for valor in [
            "https://127.0.0.1:9000/",
            "https://[::1]:9000/",
            "https://localhost:9000/",
            "https://algo.localhost/",
        ] {
            assert!(
                validar(valor, true).is_ok(),
                "`{valor}` tiene que admitirse con el permiso declarado"
            );
        }
    }

    #[test]
    fn lo_que_nunca_se_admite_se_rechaza_tambien_con_permiso() {
        // El permiso rebaja el esquema y el loopback; la dirección de enlace local, la de
        // metadatos y la no especificada no se rebajan nunca: no hay laboratorio que
        // necesite alcanzar el servicio de metadatos.
        for valor in [
            "https://169.254.169.254/latest/meta-data/",
            "https://[fe80::1]/",
            "https://[fd00:ec2::254]/",
            "https://0.0.0.0/",
            "https://[::]/",
        ] {
            assert!(
                validar(valor, true).is_err(),
                "`{valor}` no puede admitirse ni con el permiso declarado"
            );
        }

        assert_eq!(
            motivo("https://169.254.169.254/", true),
            Motivo::Metadatos,
            "la dirección de metadatos de la nube se nombra por lo que es"
        );
        assert_eq!(
            motivo("https://[fe80::1]/", true),
            Motivo::EnlaceLocal,
            "el enlace local IPv6 se rechaza siempre"
        );
        assert_eq!(
            motivo("https://[fd00:ec2::254]/", true),
            Motivo::Metadatos,
            "la dirección de metadatos IPv6 de AWS se rechaza siempre"
        );
        assert_eq!(
            motivo("https://0.0.0.0/", true),
            Motivo::NoEspecificada,
            "la dirección no especificada IPv4 se rechaza siempre"
        );
        assert_eq!(
            motivo("https://[::]/", true),
            Motivo::NoEspecificada,
            "la dirección no especificada IPv6 se rechaza siempre"
        );
    }

    #[test]
    fn una_ipv4_embebida_en_una_ipv6_se_juzga_por_la_ipv4() {
        // El agujero que cierra esta prueba: una IPv6 con una IPv4 dentro conecta a esa IPv4 en
        // Linux, así que `[::ffff:127.0.0.1]` tiene que caer en la misma regla que `127.0.0.1`.
        assert_eq!(
            motivo("https://[::ffff:127.0.0.1]:9000/", false),
            Motivo::Loopback,
            "la IPv4-mapeada del loopback se rechaza sin permiso"
        );
        assert_eq!(
            motivo("https://[0:0:0:0:0:ffff:7f00:1]:9000/", false),
            Motivo::Loopback,
            "la forma larga de la IPv4-mapeada del loopback se rechaza igual"
        );
        assert_eq!(
            motivo("https://[::ffff:169.254.169.254]/", true),
            Motivo::Metadatos,
            "la dirección de metadatos embebida no se rebaja ni con permiso"
        );
        assert_eq!(
            motivo("https://[::ffff:0.0.0.0]/", true),
            Motivo::NoEspecificada,
            "la no especificada embebida no se rebaja ni con permiso"
        );

        // NAT64: `64:ff9b::/96` con la IPv4 en los dos últimos segmentos.
        assert_eq!(
            motivo("https://[64:ff9b::7f00:1]:9000/", false),
            Motivo::Loopback,
            "el loopback tras NAT64 se rechaza sin permiso"
        );
        assert_eq!(
            motivo("https://[64:ff9b::a9fe:a9fe]/", true),
            Motivo::Metadatos,
            "la de metadatos tras NAT64 no se rebaja ni con permiso"
        );

        // Y el permiso sigue rebajando la IPv4-mapeada del loopback, como rebaja `127.0.0.1`.
        assert!(
            validar("https://[::ffff:127.0.0.1]:9000/", true).is_ok(),
            "con el permiso declarado, el loopback embebido se admite como el directo"
        );
    }

    #[test]
    fn lo_que_no_es_una_url_absoluta_o_lleva_credenciales_se_rechaza() {
        assert_eq!(
            motivo("/var/lib/minio", false),
            Motivo::NoEsUnaUrlAbsoluta,
            "una ruta del sistema de ficheros no es una URL"
        );
        assert_eq!(
            motivo("minio.example.com", false),
            Motivo::NoEsUnaUrlAbsoluta,
            "un host suelto no es una URL absoluta"
        );
        assert_eq!(
            motivo("", false),
            Motivo::NoEsUnaUrlAbsoluta,
            "el valor vacío no es una URL"
        );
        assert_eq!(
            motivo("ftp://minio.example.com/", false),
            Motivo::EsquemaNoAdmitido,
            "un esquema que no es http ni https se rechaza"
        );
        assert_eq!(
            motivo("file:///var/lib/minio", false),
            Motivo::EsquemaNoAdmitido,
            "el esquema file se rechaza"
        );
        assert_eq!(
            motivo("https://usuario:clave@minio.example.com/", false),
            Motivo::CredencialesEmbebidas,
            "las credenciales embebidas acabarían en la fila y en los registros"
        );
        assert_eq!(
            motivo("https://usuario:clave@minio.example.com/", true),
            Motivo::CredencialesEmbebidas,
            "el permiso no rebaja las credenciales embebidas"
        );
    }

    #[test]
    fn el_mensaje_nombra_el_campo_y_no_repite_la_url() {
        let error = validar("http://minio.example.com/", false)
            .expect_err("el esquema http sin permiso tiene que rechazarse");
        let mensaje = error.to_string();

        assert!(
            mensaje.contains("endpoint"),
            "el mensaje tiene que nombrar el campo: {mensaje}"
        );
        assert!(
            !mensaje.contains("minio.example.com"),
            "el mensaje no puede repetir la URL recibida: {mensaje}"
        );
    }

    #[test]
    fn comprobar_devuelve_el_nombre_y_el_puerto_del_endpoint() {
        assert_eq!(
            comprobar("https://almacen.example.test:9000", false)
                .expect("un nombre por https con el puerto explícito se admite"),
            Comprobacion::Resolver {
                nombre: "almacen.example.test".to_owned(),
                puerto: 9000,
            },
            "comprobar tiene que devolver el nombre y el puerto que hay que resolver"
        );
    }

    #[test]
    fn comprobar_usa_el_puerto_del_esquema_si_no_se_declara() {
        assert_eq!(
            comprobar("https://almacen.example.test", false)
                .expect("un nombre por https se admite"),
            Comprobacion::Resolver {
                nombre: "almacen.example.test".to_owned(),
                puerto: 443,
            },
            "sin puerto, https resuelve al 443"
        );
        assert_eq!(
            comprobar("http://almacen.example.test", true)
                .expect("un nombre por http se admite con el permiso"),
            Comprobacion::Resolver {
                nombre: "almacen.example.test".to_owned(),
                puerto: 80,
            },
            "sin puerto, http resuelve al 80"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_loopback_se_rechaza_sin_permiso() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            false,
            &ResolvedorFijo(Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])),
        )
        .await
        .expect_err("un nombre que resuelve al loopback no se admite sin permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Loopback),
            "el motivo tiene que nombrar la clase de la dirección resuelta"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_loopback_se_admite_con_permiso() {
        assert!(
            validar_resuelto(
                "https://almacen.example.test",
                true,
                &ResolvedorFijo(Some(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)])),
            )
            .await
            .is_ok(),
            "con permiso, el loopback resuelto se admite como el literal"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_metadatos_se_rechaza_tambien_con_permiso() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            true,
            &ResolvedorFijo(Some(vec![IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))])),
        )
        .await
        .expect_err("la dirección de metadatos no se rebaja nunca");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Metadatos),
            "el motivo tiene que nombrar la dirección de metadatos"
        );
    }

    #[tokio::test]
    async fn basta_una_direccion_rechazada_entre_las_resueltas() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            false,
            &ResolvedorFijo(Some(vec![
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
                IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
            ])),
        )
        .await
        .expect_err("una dirección de metadatos entre las resueltas rechaza el nombre");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Metadatos),
            "el motivo nombra la dirección que hace caer el nombre"
        );

        let error = validar_resuelto(
            "https://almacen.example.test",
            false,
            &ResolvedorFijo(Some(vec![
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
            ])),
        )
        .await
        .expect_err("un loopback entre las resueltas rechaza el nombre sin permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Loopback),
            "el motivo nombra el loopback"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_una_direccion_privada_se_admite() {
        assert!(
            validar_resuelto(
                "https://almacen.example.test",
                false,
                &ResolvedorFijo(Some(vec![IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))])),
            )
            .await
            .is_ok(),
            "una dirección privada es el caso del S3 autoalojado y se admite"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_no_resuelve_no_se_rechaza() {
        assert!(
            validar_resuelto("https://almacen.example.test", false, &ResolvedorFijo(None))
                .await
                .is_ok(),
            "un nombre que no resuelve no se rechaza por ello"
        );
    }

    #[tokio::test]
    async fn una_lista_vacia_de_direcciones_no_se_rechaza() {
        assert!(
            validar_resuelto(
                "https://almacen.example.test",
                false,
                &ResolvedorFijo(Some(vec![])),
            )
            .await
            .is_ok(),
            "una lista vacía de direcciones no se rechaza"
        );
    }

    #[tokio::test]
    async fn localhost_se_rechaza_por_su_forma_sin_consultar_al_resolvedor() {
        let error = validar_resuelto("https://localhost:9000", false, &ResolvedorQueNoSeLlama)
            .await
            .expect_err("localhost se rechaza por su forma, sin resolverlo");

        assert_eq!(
            error.motivo,
            Motivo::NombreLocal,
            "el motivo es la forma del nombre, no una dirección resuelta"
        );

        assert!(
            validar_resuelto("https://localhost:9000", true, &ResolvedorQueNoSeLlama)
                .await
                .is_ok(),
            "con permiso, localhost se admite sin consultar al resolvedor"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_una_ipv4_mapeada_en_ipv6_se_rechaza_por_loopback() {
        let mapeada = IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001));

        let error = validar_resuelto(
            "https://almacen.example.test",
            false,
            &ResolvedorFijo(Some(vec![mapeada])),
        )
        .await
        .expect_err("la IPv4-mapeada del loopback se juzga por la IPv4");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Loopback),
            "la IPv4-mapeada del loopback se rechaza como loopback"
        );
    }

    #[tokio::test]
    async fn un_nombre_que_resuelve_a_la_direccion_no_especificada_se_rechaza_siempre() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            true,
            &ResolvedorFijo(Some(vec![IpAddr::V4(Ipv4Addr::UNSPECIFIED)])),
        )
        .await
        .expect_err("la dirección no especificada no se rebaja ni con permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::NoEspecificada),
            "el motivo nombra la dirección no especificada"
        );
    }

    #[test]
    fn comprobar_direcciones_rechaza_la_de_metadatos_incluso_con_permiso() {
        let error = comprobar_direcciones(&[IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))], true)
            .expect_err("la dirección de metadatos no se admite ni con permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Metadatos),
            "comprobar_direcciones nombra la dirección de metadatos"
        );
    }

    /// La ruta **resuelta** rechaza la misma clase que la literal para el enlace local IPv6.
    ///
    /// Hoy el caso existe como literal en `lo_que_nunca_se_admite_se_rechaza_tambien_con_permiso`;
    /// aquí se recorre por [`validar_resuelto`], que es el camino de las direcciones de un nombre.
    #[tokio::test]
    async fn un_nombre_que_resuelve_al_enlace_local_ipv6_se_rechaza_siempre() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            true,
            &ResolvedorFijo(Some(vec![IpAddr::V6(Ipv6Addr::new(
                0xfe80, 0, 0, 0, 0, 0, 0, 1,
            ))])),
        )
        .await
        .expect_err("el enlace local IPv6 no se rebaja ni con permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::EnlaceLocal),
            "el motivo tiene que nombrar el enlace local resuelto"
        );
    }

    /// La ruta **resuelta** rechaza la dirección de metadatos IPv6 de AWS aunque venga de un nombre.
    #[tokio::test]
    async fn un_nombre_que_resuelve_a_los_metadatos_ipv6_se_rechaza_siempre() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            true,
            &ResolvedorFijo(Some(vec![IpAddr::V6(Ipv6Addr::new(
                0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254,
            ))])),
        )
        .await
        .expect_err("la dirección de metadatos IPv6 no se rebaja ni con permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Metadatos),
            "el motivo tiene que nombrar la dirección de metadatos resuelta"
        );
    }

    /// La ruta **resuelta** rechaza la dirección no especificada IPv6, igual que la literal.
    #[tokio::test]
    async fn un_nombre_que_resuelve_a_la_no_especificada_ipv6_se_rechaza_siempre() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            true,
            &ResolvedorFijo(Some(vec![IpAddr::V6(Ipv6Addr::UNSPECIFIED)])),
        )
        .await
        .expect_err("la dirección no especificada no se rebaja ni con permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::NoEspecificada),
            "el motivo tiene que nombrar la dirección no especificada resuelta"
        );
    }

    /// La ruta **resuelta** juzga por la IPv4 embebida tras NAT64, como la literal.
    #[tokio::test]
    async fn un_nombre_que_resuelve_al_loopback_tras_nat64_se_rechaza_sin_permiso() {
        let error = validar_resuelto(
            "https://almacen.example.test",
            false,
            &ResolvedorFijo(Some(vec![IpAddr::V6(Ipv6Addr::new(
                0x0064, 0xff9b, 0, 0, 0, 0, 0x7f00, 0x0001,
            ))])),
        )
        .await
        .expect_err("el loopback tras NAT64 se juzga por la IPv4 y se rechaza sin permiso");

        assert_eq!(
            error.motivo,
            Motivo::NombreResuelveA(DireccionRechazada::Loopback),
            "el motivo tiene que nombrar el loopback resuelto"
        );
    }
}
