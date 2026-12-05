//! El cifrado en reposo de los tres secretos del §3.
//!
//! Un secreto se guarda como un sobre versionado,
//!
//! ```text
//! v2:<sal en base64>:<nonce en base64>:<texto cifrado en base64>
//! ```
//!
//! con AES-256-GCM y una clave derivada de `KESTO_MASTER_KEY` por Argon2id con sal
//! persistida. El prefijo de versión forma parte **del valor** y no de la configuración:
//! es lo que permite que un esquema de cifrado posterior conviva con las filas ya
//! escritas —la capa de descifrado elige por el prefijo— sin un `UPDATE` masivo que
//! exigiría la clave vieja a mano.
//!
//! El nonce es aleatorio **por valor**, nunca fijo ni derivado de la clave: repetirlo
//! con la misma clave rompe el AEAD —revela que dos secretos son iguales y abre la
//! puerta a ataques con texto claro conocido—, así que guardar dos veces el mismo
//! secreto produce dos sobres distintos.
//!
//! **Hay *associated data***: el AEAD autentica el dominio de separación. Para
//! sobres `v2:` el AAD es `kesto/secrets/v2`, que ata el sobre a su propósito e
//! impide que uno copiado a la columna de tokens valide. Lo que separa es el
//! **dominio de uso** —secretos frente a tokens—, **no** la columna: el AAD es una
//! constante y la sal viaja dentro del sobre, así que copiar `secret_access_key`
//! sobre `passphrase` en la misma fila descifra bien. Los sobres `v1:` (legacy) no
//! llevan AAD.
//!
//! La etiqueta es, además, el **dominio de separación**: si otro módulo llegara a
//! cifrar con esta misma clave, tiene que estrenar etiqueta propia.
//!
//! El descifrado **falla en alto**: un prefijo desconocido, una sal de longitud
//! equivocada, un nonce de longitud equivocada, un base64 ilegible, un texto cifrado
//! que el AEAD no autentica o un valor en claro son [`ErrorDeCifrado`], nunca un
//! [`SecretString`] vacío. Devolver la cadena vacía convertiría un fichero corrupto,
//! una clave rotada o una fila manipulada en un repositorio configurado **sin
//! credenciales**, que fallaría más tarde, en el motor, con un error que habla de S3
//! y no de la base.
//!
//! Ninguna variante del error publica el valor cifrado, el nonce, la sal ni el
//! claro: una **longitud** sí, porque no revela el secreto y ayuda al diagnóstico. El sobre lo
//! construye y lo parte **este** módulo: la capa de acceso no arma cadenas con
//! `format!` ni conoce la forma del valor almacenado.

use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::{Zeroize as _, Zeroizing};

use crate::secret::SecretString;

/// Longitud, en bytes, del nonce de AES-GCM.
const LONGITUD_DEL_NONCE: usize = 12;

/// Longitud, en bytes, de la sal de Argon2id.
const ARGON2ID_SALT_LEN: usize = 16;

/// Longitud, en bytes, de la salida de Argon2id (clave AES-256).
const ARGON2ID_OUTPUT_LEN: usize = 32;

/// Parámetros Argon2id (constantes en código, no configurables por env).
const ARGON2ID_MEM_COST: u32 = 19_456; // 19 MiB (en KiB)
const ARGON2ID_TIME_COST: u32 = 2; // 2 pasadas
const ARGON2ID_PARALLELISM: u32 = 1; // 1 hilo

/// Versión de Argon2id (0x13 = v1.3).
const ARGON2ID_VERSION: Version = Version::V0x13;

/// Prefijo de versión del sobre `v1:` (legacy, solo lectura).
pub const PREFIJO: &str = "v1";

/// Prefijo de versión del sobre `v2:` (actual, con Argon2id + AAD).
const PREFIJO_V2: &str = "v2";

/// Etiqueta `info` de la derivación HKDF-SHA256 para sobres `v1:` (legacy).
pub const ETIQUETA: &[u8] = b"kesto/secrets/v1";

/// Etiqueta para el hash de tokens API.
pub const API_TOKEN_ETIQUETA: &[u8] = b"kesto/api-tokens/v1";

/// AAD (Additional Authenticated Data) para sobres `v2:`.
/// Separa el **dominio de uso**: impide que un v2: copiado a la columna de tokens
/// (AAD `kesto/api-tokens/v1`) valide. No distingue columnas de la misma tabla:
/// el AAD es una constante y la sal viaja en el sobre, así que un secreto copiado
/// de `secret_access_key` a `passphrase` descifra bien.
pub(crate) const V2_AAD: &[u8] = b"kesto/secrets/v2";

/// Error del cifrado en reposo.
///
/// Ninguna variante publica el valor cifrado, el nonce ni el valor en claro: una
/// **longitud** sí, porque no revela el secreto y ayuda al diagnóstico.
#[derive(Debug, thiserror::Error)]
pub enum ErrorDeCifrado {
    /// El valor almacenado no tiene la forma `v1:<nonce>:<cifrado>` o `v2:<sal>:<nonce>:<cifrado>`.
    #[error("el valor almacenado no es un sobre cifrado: no tiene las partes esperadas")]
    SobreMalFormado,

    /// El prefijo de versión del sobre no es el que este módulo sabe leer.
    #[error("el sobre cifrado no lleva un prefijo de versión conocido")]
    PrefijoDesconocido,

    /// La sal del sobre `v2:` no decodifica a 16 bytes.
    #[error("la sal del sobre v2: no tiene la longitud esperada: {longitud} bytes")]
    SalDeLongitudEquivocada {
        /// Longitud, en bytes, de la sal leída.
        longitud: usize,
    },

    /// El nonce no decodifica a la longitud que exige el algoritmo.
    #[error("el nonce del sobre no tiene la longitud esperada: {longitud} bytes")]
    NonceDeLongitudEquivocada {
        /// Longitud, en bytes, del nonce leído. Es una longitud, no el nonce.
        longitud: usize,
    },

    /// Una de las partes del sobre no es base64 válido.
    #[error("una de las partes del sobre no es base64 válido: {causa}")]
    Base64Ilegible {
        /// Motivo, tal y como lo informa `base64`.
        #[source]
        causa: base64::DecodeError,
    },

    /// El texto cifrado no autentica con esta clave.
    #[error(
        "el texto cifrado no autentica: la clave no es la que se usó, el dato se manipuló o está \
         truncado"
    )]
    NoAutentica,

    /// El AEAD no pudo cifrar el secreto, o no hubo entropía para el nonce/sal.
    #[error("no se pudo cifrar el secreto")]
    CifradoFallido,

    /// El texto autenticado no era UTF-8 válido.
    #[error("el valor descifrado no es texto válido")]
    ClaroNoEsTexto,
}

/// La clave de cifrado, derivada de `KESTO_MASTER_KEY`.
///
/// No publica su material: su [`Debug`] dice que está redactada y no hay ningún
/// camino que lo exponga. La clave no acompaña al dato —no se guarda en la base ni
/// en una variable global— y se construye una vez por proceso: [`Self::desde_maestra`]
/// deriva aquí las dos claves HKDF-SHA256 (`cifrado` y `api_token`). La clave de cada
/// sobre `v2:` es otra cosa: se deriva con Argon2id y **la sal del propio sobre**, en
/// cada [`Self::cifrar`] y cada [`Self::descifrar`] —una derivación por valor y por
/// operación, no una por proceso—. El material vive en un [`Zeroizing`], así que se
/// borra al caer, como el de [`SecretString`]: es la misma política del crate para
/// todo lo que es secreto.
pub struct Clave {
    /// Clave HKDF-SHA256 para sobres `v1:` (legacy).
    cifrado: Zeroizing<[u8; 32]>,
    /// Clave HMAC-SHA256 para hashear tokens API.
    api_token: Zeroizing<[u8; 32]>,
    /// Clave maestra original, solo para derivar Argon2id en `v2:`.
    /// Se guarda en Zeroizing para borrarla al caer.
    maestra: Zeroizing<SecretString>,
}

impl Clave {
    /// Deriva las claves de la maestra con [`ETIQUETA`] y [`API_TOKEN_ETIQUETA`].
    pub fn desde_maestra(maestra: &SecretString) -> Self {
        Clave {
            cifrado: derivar(maestra, ETIQUETA),
            api_token: derivar(maestra, API_TOKEN_ETIQUETA),
            maestra: Zeroizing::new(maestra.clone()),
        }
    }

    /// La clave HMAC-SHA256 para tokens API.
    pub fn api_token_key(&self) -> &[u8; 32] {
        &self.api_token
    }

    /// Cifra un secreto en el sobre `v2:<sal>:<nonce>:<cifrado>` con Argon2id + AAD.
    ///
    /// Escribe **siempre** `v2:`. La migración de los `v1:` ya guardados es
    /// **perezosa, por escritura**: no hay volcado masivo al arranque, y una fila
    /// `v1:` que nunca se actualiza sigue legible para siempre porque [`Self::descifrar`]
    /// despacha por prefijo. Cuando la capa de acceso actualiza un secreto, `descifrar`
    /// lee el `v1:` viejo y este `cifrar` lo reescribe como `v2:`.
    pub fn cifrar(&self, claro: &SecretString) -> Result<String, ErrorDeCifrado> {
        // La sal es aleatoria por valor: es lo que hace que dos cifrados del mismo
        // secreto no compartan clave derivada.
        let mut sal = [0u8; ARGON2ID_SALT_LEN];
        OsRng
            .try_fill_bytes(&mut sal)
            .map_err(|_| ErrorDeCifrado::CifradoFallido)?;

        let key_material = derivar_argon2id(&self.maestra, &sal);
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_material[..]));

        // El nonce es aleatorio por valor: repetirlo con la misma clave rompe el AEAD.
        let mut nonce = [0u8; LONGITUD_DEL_NONCE];
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| ErrorDeCifrado::CifradoFallido)?;

        // El AAD ata el sobre a su dominio: un `v2:` copiado a la columna de tokens no valida.
        let cifrado = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: claro.expose().as_bytes(),
                    aad: V2_AAD,
                },
            )
            .map_err(|_| ErrorDeCifrado::CifradoFallido)?;

        Ok(format!(
            "{}:{}:{}:{}",
            PREFIJO_V2,
            STANDARD.encode(sal),
            STANDARD.encode(nonce),
            STANDARD.encode(cifrado)
        ))
    }

    /// Descifra un sobre `v1:` (legacy HKDF, sin AAD).
    fn descifrar_v1(&self, almacenado: &str) -> Result<SecretString, ErrorDeCifrado> {
        let mut partes = almacenado.split(':');
        let (Some(prefijo), Some(nonce_en_base64), Some(cifrado_en_base64), None) =
            (partes.next(), partes.next(), partes.next(), partes.next())
        else {
            return Err(ErrorDeCifrado::SobreMalFormado);
        };

        if prefijo != PREFIJO {
            return Err(ErrorDeCifrado::PrefijoDesconocido);
        }

        let nonce = STANDARD
            .decode(nonce_en_base64)
            .map_err(|causa| ErrorDeCifrado::Base64Ilegible { causa })?;

        let nonce: [u8; LONGITUD_DEL_NONCE] =
            nonce
                .as_slice()
                .try_into()
                .map_err(|_| ErrorDeCifrado::NonceDeLongitudEquivocada {
                    longitud: nonce.len(),
                })?;

        let cifrado = STANDARD
            .decode(cifrado_en_base64)
            .map_err(|causa| ErrorDeCifrado::Base64Ilegible { causa })?;

        let claro = self
            .cifrador()
            .decrypt(Nonce::from_slice(&nonce), cifrado.as_ref())
            .map_err(|_| ErrorDeCifrado::NoAutentica)?;

        // El `Vec` que no es UTF-8 lleva el **claro** dentro: se borra antes de
        // soltarlo, o el secreto se quedaría en memoria sin dueño.
        match String::from_utf8(claro) {
            Ok(texto) => Ok(SecretString::new(texto)),
            Err(error) => {
                let mut bytes = error.into_bytes();
                bytes.zeroize();
                Err(ErrorDeCifrado::ClaroNoEsTexto)
            }
        }
    }

    /// Descifra un sobre `v2:` (Argon2id + AAD).
    fn descifrar_v2(&self, almacenado: &str) -> Result<SecretString, ErrorDeCifrado> {
        let mut partes = almacenado.split(':');
        let (Some(prefijo), Some(sal_b64), Some(nonce_b64), Some(cifrado_b64), None) = (
            partes.next(),
            partes.next(),
            partes.next(),
            partes.next(),
            partes.next(),
        ) else {
            return Err(ErrorDeCifrado::SobreMalFormado);
        };

        if prefijo != "v2" {
            return Err(ErrorDeCifrado::PrefijoDesconocido);
        }

        let sal = STANDARD
            .decode(sal_b64)
            .map_err(|causa| ErrorDeCifrado::Base64Ilegible { causa })?;
        let sal: [u8; ARGON2ID_SALT_LEN] =
            sal.as_slice()
                .try_into()
                .map_err(|_| ErrorDeCifrado::SalDeLongitudEquivocada {
                    longitud: sal.len(),
                })?;

        let nonce = STANDARD
            .decode(nonce_b64)
            .map_err(|causa| ErrorDeCifrado::Base64Ilegible { causa })?;
        let nonce: [u8; LONGITUD_DEL_NONCE] =
            nonce
                .as_slice()
                .try_into()
                .map_err(|_| ErrorDeCifrado::NonceDeLongitudEquivocada {
                    longitud: nonce.len(),
                })?;

        let cifrado = STANDARD
            .decode(cifrado_b64)
            .map_err(|causa| ErrorDeCifrado::Base64Ilegible { causa })?;

        let key_material = derivar_argon2id(&self.maestra, &sal);
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_material[..]));

        let claro = cipher
            .decrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: cifrado.as_ref(),
                    aad: V2_AAD,
                },
            )
            .map_err(|_| ErrorDeCifrado::NoAutentica)?;

        // Igual que en `descifrar_v1`: el claro no se queda en un `Vec` que se
        // suelta sin borrar cuando no es texto.
        match String::from_utf8(claro) {
            Ok(texto) => Ok(SecretString::new(texto)),
            Err(error) => {
                let mut bytes = error.into_bytes();
                bytes.zeroize();
                Err(ErrorDeCifrado::ClaroNoEsTexto)
            }
        }
    }

    /// Descifra un sobre `v1:` (legacy) o `v2:` (nuevo), despachando por prefijo.
    pub fn descifrar(&self, almacenado: &str) -> Result<SecretString, ErrorDeCifrado> {
        if almacenado.starts_with("v1:") {
            self.descifrar_v1(almacenado)
        } else if almacenado.starts_with("v2:") {
            self.descifrar_v2(almacenado)
        } else {
            // Verificar si tiene forma de sobre (3 o 4 partes) para error específico
            let partes: Vec<&str> = almacenado.split(':').collect();
            if partes.len() == 3 || partes.len() == 4 {
                Err(ErrorDeCifrado::PrefijoDesconocido)
            } else {
                Err(ErrorDeCifrado::SobreMalFormado)
            }
        }
    }

    /// El cifrador AES-256-GCM con la clave HKDF (para `v1:` legacy).
    fn cifrador(&self) -> Aes256Gcm {
        Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.cifrado[..]))
    }
}

impl std::fmt::Debug for Clave {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clave(<redactada>)")
    }
}

/// Deriva una clave de 32 bytes de la maestra con la etiqueta dada (HKDF-SHA256).
///
/// El material se escribe directamente en el [`Zeroizing`] que se devuelve: así no
/// hay una copia intermedia en la pila que nadie borre.
fn derivar(maestra: &SecretString, etiqueta: &[u8]) -> Zeroizing<[u8; 32]> {
    let hkdf = Hkdf::<Sha256>::new(None, maestra.expose().as_bytes());

    let mut material = Zeroizing::new([0u8; 32]);

    // Con salida de 32 bytes y HKDF-SHA256 (`L = 32 <= 255 * 32`), `expand` no
    // puede fallar: el único error que declara es `InvalidLength`, y la longitud es
    // una constante de esta función. Se descarta el `Result` a sabiendas.
    let _ = hkdf.expand(etiqueta, &mut material[..]);

    material
}

/// Los parámetros Argon2id del módulo: m=19456 KiB, t=2, p=1, out=32.
///
/// Son constantes en código, así que se construyen **una sola vez** y el `expect` no
/// puede dispararse: un fallo aquí sería un error de programación, no una condición
/// de ejecución.
fn parametros_argon2id() -> &'static Params {
    static PARAMETROS: std::sync::LazyLock<Params> = std::sync::LazyLock::new(|| {
        Params::new(
            ARGON2ID_MEM_COST,
            ARGON2ID_TIME_COST,
            ARGON2ID_PARALLELISM,
            Some(ARGON2ID_OUTPUT_LEN),
        )
        .expect("parámetros Argon2id válidos —son constantes en código—")
    });

    &PARAMETROS
}

/// Los parámetros que usa el binario de producción.
#[cfg(not(test))]
fn parametros_efectivos() -> &'static Params {
    parametros_argon2id()
}

/// Los parámetros que usan las pruebas: mismos algoritmo, versión, sal y salida,
/// con un coste mínimo.
///
/// Argon2id reserva 19 MiB y cuesta decenas de milisegundos por derivación, y el
/// arnés deriva cientos de veces: pagarlo convertía la suite en minutos, agotaba la
/// memoria del entorno y obligaba a un cerrojo global que serializaba todos los
/// módulos. El contrato de seguridad no se pierde con esto: [`parametros_argon2id`]
/// fija los parámetros reales, `los_parametros_de_produccion_son_los_documentados`
/// los comprueba uno a uno y el vector known-answer se deriva con **ellos**.
#[cfg(test)]
fn parametros_efectivos() -> &'static Params {
    static PRUEBA: std::sync::LazyLock<Params> = std::sync::LazyLock::new(|| {
        Params::new(64, 1, 1, Some(ARGON2ID_OUTPUT_LEN))
            .expect("parámetros Argon2id de prueba válidos —constantes en código—")
    });
    &PRUEBA
}

/// Deriva una clave de 32 bytes con Argon2id usando la sal dada.
///
/// Parámetros fijos en producción: m=19456 KiB, t=2, p=1, out=32, v=0x13,
/// Algorithm::Argon2id. El material vive en un [`Zeroizing`], así que se borra al
/// caer y no queda en la pila.
///
/// Usa [`parametros_efectivos`]: en el binario son los de producción, y en pruebas
/// unos baratos (mismo algoritmo, versión, sal de 16 bytes y salida de 32).
/// Los de producción no dependen de esto: los comprueba
/// `los_parametros_de_produccion_son_los_documentados` y los fija el vector
/// known-answer, que deriva con [`parametros_argon2id`]. Por eso no hay cerrojo:
/// con un coste mínimo no hay 19 MiB por derivación que serializar.
pub fn derivar_argon2id(maestra: &SecretString, sal: &[u8; 16]) -> Zeroizing<[u8; 32]> {
    derivar_argon2id_con(parametros_efectivos(), maestra, sal)
}

/// Deriva con los parámetros dados. Es la puerta del vector known-answer, que fija
/// los de producción; el resto de la aplicación usa [`derivar_argon2id`].
fn derivar_argon2id_con(
    parametros: &Params,
    maestra: &SecretString,
    sal: &[u8; 16],
) -> Zeroizing<[u8; 32]> {
    let mut output = Zeroizing::new([0u8; ARGON2ID_OUTPUT_LEN]);
    Argon2::new(Algorithm::Argon2id, ARGON2ID_VERSION, parametros.clone())
        .hash_password_into(maestra.expose().as_bytes(), sal, &mut output[..])
        .expect("Argon2id no falla con parámetros válidos y sal de 16 bytes");

    output
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{API_TOKEN_ETIQUETA, Clave, ETIQUETA, ErrorDeCifrado};
    use crate::secret::SecretString;
    use crate::test_support::capturar_log;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    /// Clave maestra de las pruebas: larga y distinguible, para que un `contains`
    /// sobre el registro no dé un falso positivo.
    const MAESTRA: &str = "clave-maestra-crypto-distinguible-000000000000000000000000";
    /// Otra clave maestra, distinguible de [`MAESTRA`]: es la del límite aceptado
    /// de la rotación (test 1.46).
    const OTRA_MAESTRA: &str = "otra-clave-maestra-crypto-distinguible-11111111111111111111";

    /// Un `SecretString` con el valor dado.
    fn secreto(valor: &str) -> SecretString {
        SecretString::new(valor.to_owned())
    }

    /// La clave de cifrado derivada de la maestra dada.
    fn clave_de(maestra: &str) -> Clave {
        Clave::desde_maestra(&secreto(maestra))
    }

    /// Fabrica un sobre `v1:` (HKDF-SHA256 + AES-256-GCM **sin** AAD) tal y como lo
    /// escribía la versión anterior al cambio.
    ///
    /// Hace falta porque `cifrar` ya escribe siempre `v2:` y no puede producir un
    /// `v1:`: es la única forma de ejercer la **lectura dual** —una base con filas
    /// `v1:` previas al cambio tiene que seguir leyéndose— y la migración perezosa.
    fn sobre_v1_legado(maestra: &SecretString, claro: &str) -> String {
        use aes_gcm::aead::Aead;
        use aes_gcm::aead::OsRng;
        use aes_gcm::aead::rand_core::RngCore;
        use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce};

        let clave = super::derivar(maestra, ETIQUETA);
        let cifrador = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&clave[..]));

        let mut nonce = [0u8; super::LONGITUD_DEL_NONCE];
        OsRng.fill_bytes(&mut nonce);

        let cifrado = cifrador
            .encrypt(Nonce::from_slice(&nonce), claro.as_bytes())
            .expect("cifrar un sobre v1: de prueba no puede fallar");

        format!(
            "{}:{}:{}",
            super::PREFIJO,
            STANDARD.encode(nonce),
            STANDARD.encode(cifrado)
        )
    }

    /// Cambia un carácter del **texto cifrado** del sobre, dejando prefijo, sal y nonce
    /// intactos.
    fn cambiar_un_byte_del_cifrado(sobre: &str) -> String {
        let partes: Vec<&str> = sobre.split(':').collect();
        let mut cifrado: Vec<char> = partes[3].chars().collect();

        cifrado[0] = if cifrado[0] == 'A' { 'B' } else { 'A' };

        format!(
            "{}:{}:{}:{}",
            partes[0],
            partes[1],
            partes[2],
            cifrado.into_iter().collect::<String>()
        )
    }

    /// 1.37 — El valor guardado empieza por `v2:` y tiene cuatro partes.
    #[test]
    fn el_valor_guardado_lleva_prefijo_y_cuatro_partes() {
        let clave = clave_de(MAESTRA);

        let almacenado = clave
            .cifrar(&secreto("AKIAIOSFODNN7EXAMPLE-1-37"))
            .expect("cifrar un secreto no puede fallar");

        assert!(
            almacenado.starts_with("v2:"),
            "el sobre no empieza por `v2:`"
        );

        let partes: Vec<&str> = almacenado.split(':').collect();
        assert_eq!(
            partes.len(),
            4,
            "el sobre debe tener cuatro partes separadas por ':'"
        );
    }

    /// 1.38 — Dos cifrados del mismo secreto son distintos: el nonce y la sal son aleatorios
    /// **por valor**.
    #[test]
    fn dos_cifrados_del_mismo_secreto_son_distintos() {
        let clave = clave_de(MAESTRA);
        let valor = secreto("el-mismo-secreto-para-los-dos-cifrados");

        let primero = clave
            .cifrar(&valor)
            .expect("el primer cifrado no puede fallar");
        let segundo = clave
            .cifrar(&valor)
            .expect("el segundo cifrado no puede fallar");

        assert_ne!(
            primero, segundo,
            "los dos sobres del mismo secreto son iguales: el nonce/sal no es aleatorio"
        );

        let parte_de = |sobre: &str, indice: usize| -> String {
            sobre
                .split(':')
                .nth(indice)
                .expect("el sobre tiene el prefijo, la sal, el nonce y el cifrado")
                .to_owned()
        };

        assert_ne!(
            parte_de(&primero, 1),
            parte_de(&segundo, 1),
            "las dos sales son iguales: la sal no es aleatoria por valor"
        );
        assert_ne!(
            parte_de(&primero, 2),
            parte_de(&segundo, 2),
            "los dos nonces son iguales: repetir un nonce con la misma clave rompe el AEAD"
        );
        assert_ne!(
            parte_de(&primero, 3),
            parte_de(&segundo, 3),
            "los dos textos cifrados son iguales"
        );

        // Una pareja no distingue un generador bueno de uno de entropía baja: varias
        // tiradas del mismo secreto tienen que dar nonces distintos. Son 16 y no más
        // porque desde el cambio cada `cifrar` deriva con Argon2id (~19 MiB de memoria
        // por llamada): 16 nonces de 96 bits bastan para cazar un generador roto
        // —fijo, por contador o por reloj de baja resolución— sin inflar la memoria del
        // proceso de pruebas, que corre cientos de tests en el mismo binario.
        let nonces: HashSet<String> = (0..16)
            .map(|_| {
                let sobre = clave
                    .cifrar(&valor)
                    .expect("cifrar no puede fallar con una clave derivada en pie");

                parte_de(&sobre, 2)
            })
            .collect();

        assert_eq!(
            nonces.len(),
            16,
            "16 cifrados del mismo secreto no dieron 16 nonces distintos: \
             el nonce no es aleatorio por valor"
        );
    }

    /// 1.39 — `descifrar(cifrar(x))` devuelve el original **sin** el prefijo.
    #[test]
    fn la_ida_y_vuelta_devuelve_el_valor_original_sin_prefijo() {
        let clave = clave_de(MAESTRA);
        let original = "AKIAIOSFODNN7EXAMPLE-ida-y-vuelta";

        let almacenado = clave
            .cifrar(&secreto(original))
            .expect("cifrar no puede fallar");

        let recuperado = clave
            .descifrar(&almacenado)
            .expect("descifrar lo que se acaba de cifrar no puede fallar");

        assert_eq!(
            recuperado.expose(),
            original,
            "el valor devuelto no es el original"
        );
        assert!(
            !recuperado.expose().contains("v2:"),
            "el prefijo de versión no debe aparecer en el valor devuelto"
        );
    }

    /// 1.40 — Un prefijo desconocido devuelve error y **no** un secreto vacío.
    #[test]
    fn un_prefijo_desconocido_no_se_descifra() {
        let clave = clave_de(MAESTRA);

        for sobre in [
            "v3:AAAAAAAAAAAAAAAAAAAAAA==:BBBBBBBBBBBBBBBBBBBBBB",
            "x:AAAAAAAAAAAAAAAAAAAAAA==:BBBBBBBBBBBBBBBBBBBBBB",
            "v10:AAAAAAAAAAAAAAAAAAAAAA==:BBBBBBBBBBBBBBBBBBBBBB",
        ] {
            let error = clave
                .descifrar(sobre)
                .expect_err("un prefijo desconocido no puede dar un secreto");

            assert!(
                matches!(error, ErrorDeCifrado::PrefijoDesconocido),
                "el fallo debe ser el prefijo desconocido, no otro: {error}"
            );
        }
    }

    /// 1.41 — Un nonce de longitud equivocada devuelve error y no un secreto vacío.
    #[test]
    fn un_nonce_de_longitud_equivocada_no_se_descifra() {
        let clave = clave_de(MAESTRA);

        for (nonce, esperada) in [("AAAAAAAAAAA=", 8), ("AAAAAAAAAAAAAAAAAAAAAA==", 16)] {
            let sobre = format!("v2:AAAAAAAAAAAAAAAAAAAAAA==:{nonce}:{nonce}");

            let error = clave
                .descifrar(&sobre)
                .expect_err("un nonce de longitud equivocada no puede dar un secreto");

            assert!(
                matches!(
                    error,
                    ErrorDeCifrado::NonceDeLongitudEquivocada { longitud }
                        if longitud == esperada
                ),
                "el fallo debe ser el nonce de longitud equivocada y decir cuál ({esperada}): {error}"
            );
        }
    }

    /// 1.42 — Un texto cifrado con **un byte cambiado** no autentica —es el AEAD—
    /// y no devuelve un secreto parcial.
    #[test]
    fn un_texto_cifrado_manipulado_no_se_descifra() {
        let clave = clave_de(MAESTRA);

        let almacenado = clave
            .cifrar(&secreto("secreto-manipulable-1-42"))
            .expect("cifrar no puede fallar");
        let manipulado = cambiar_un_byte_del_cifrado(&almacenado);

        assert_ne!(
            manipulado, almacenado,
            "el aparato de la prueba no cambió nada del sobre"
        );

        let error = clave
            .descifrar(&manipulado)
            .expect_err("un texto cifrado manipulado no puede dar un secreto");

        assert!(
            matches!(error, ErrorDeCifrado::NoAutentica),
            "el fallo debe ser el AEAD que no autentica, no otro: {error}"
        );
    }

    /// 1.43 — Un valor **en claro**, sin sobre, devuelve error y **no** ese valor
    /// como si fuera un secreto legítimo.
    #[test]
    fn un_valor_en_claro_no_se_descifra() {
        let clave = clave_de(MAESTRA);
        let en_claro = "AKIAIOSFODNN7EXAMPLE-en-claro-sin-sobre";

        let error = clave
            .descifrar(en_claro)
            .expect_err("un valor en claro no puede darse por descifrado");

        assert!(
            matches!(
                error,
                ErrorDeCifrado::SobreMalFormado | ErrorDeCifrado::PrefijoDesconocido
            ),
            "el fallo debe ser un sobre que no lo es, no otro: {error}"
        );
    }

    /// 1.44 — El mensaje del error **no** contiene el valor cifrado, ni el nonce, ni
    /// la sal, ni el valor en claro: los cuatro se buscan literalmente.
    #[test]
    fn el_mensaje_del_error_no_publica_el_cifrado_ni_el_nonce_ni_la_sal_ni_el_claro() {
        let clave = clave_de(MAESTRA);
        let en_claro = "AKIAIOSFODNN7EXAMPLE-no-debe-salir-1-44";

        let almacenado = clave
            .cifrar(&secreto(en_claro))
            .expect("cifrar no puede fallar");

        let partes: Vec<&str> = almacenado.split(':').collect();
        let sal = partes[1].to_owned();
        let nonce = partes[2].to_owned();

        let manipulado = cambiar_un_byte_del_cifrado(&almacenado);
        let cifrado_de_la_entrada = manipulado.split(':').nth(3).unwrap_or_default().to_owned();

        let error = clave
            .descifrar(&manipulado)
            .expect_err("el cifrado manipulado no puede descifrarse");
        let mensaje = error.to_string();

        assert!(
            !mensaje.contains(&cifrado_de_la_entrada),
            "el mensaje publica el texto cifrado: {mensaje}"
        );
        assert!(
            !mensaje.contains(partes[3]),
            "el mensaje publica el texto cifrado original: {mensaje}"
        );
        assert!(
            !mensaje.contains(&nonce),
            "el mensaje publica el nonce: {mensaje}"
        );
        assert!(
            !mensaje.contains(&sal),
            "el mensaje publica la sal: {mensaje}"
        );
        assert!(
            !mensaje.contains(en_claro),
            "el mensaje publica el valor en claro: {mensaje}"
        );
    }

    /// Un sobre cuya parte no es base64 válido: la variante que conserva la causa y
    /// que hasta ahora no ejercía ningún test.
    #[test]
    fn la_parte_que_no_es_base64_no_se_descifra_ni_publica_la_parte() {
        let clave = clave_de(MAESTRA);
        let almacenado = "v2:no-es-base64:cualquiera:otra-cosa";

        let error = clave
            .descifrar(almacenado)
            .expect_err("una parte que no es base64 no puede dar un secreto");

        assert!(
            matches!(error, ErrorDeCifrado::Base64Ilegible { .. }),
            "el fallo debe ser la parte ilegible, no otro: {error}"
        );

        let mensaje = error.to_string();
        assert!(
            !mensaje.contains("no-es-base64"),
            "el mensaje publica la parte ilegible: {mensaje}"
        );
    }

    /// 1.45 — La derivación es determinista, **cambiar la etiqueta la cambia**, y
    /// `ETIQUETA` termina en `PREFIJO`.
    #[test]
    fn la_derivacion_es_determinista_y_la_etiqueta_la_cambia() {
        let maestra = secreto(MAESTRA);

        let primera = super::derivar(&maestra, ETIQUETA);
        let segunda = super::derivar(&maestra, ETIQUETA);

        assert_eq!(
            primera, segunda,
            "dos derivaciones con la misma maestra y la misma etiqueta difieren"
        );

        let con_otra_etiqueta = super::derivar(&maestra, API_TOKEN_ETIQUETA);

        assert_ne!(
            primera, con_otra_etiqueta,
            "cambiar la etiqueta no cambió la clave derivada"
        );

        // Las dos etiquetas del crate son **distintas**.
        assert_ne!(
            API_TOKEN_ETIQUETA, ETIQUETA,
            "la etiqueta de los tokens de API no puede ser la de los secretos en reposo"
        );

        // La etiqueta de los tokens es **literal**.
        assert_eq!(
            API_TOKEN_ETIQUETA, b"kesto/api-tokens/v1",
            "la etiqueta de los tokens de API cambió: los hashes guardados dejarían de validar"
        );

        // La etiqueta es **literal**.
        assert_eq!(
            ETIQUETA, b"kesto/secrets/v1",
            "la etiqueta de derivación cambió: los secretos ya guardados quedarían ilegibles"
        );
    }

    /// El material derivado, contra un valor conocido y calculado aparte (RFC 5869).
    #[test]
    fn el_material_derivado_es_el_de_hkdf_sha256_con_esta_sal() {
        let material = super::derivar(&secreto(MAESTRA), ETIQUETA);

        assert_eq!(
            &*material,
            &[
                0x74, 0xf0, 0x86, 0x11, 0x88, 0xf1, 0xb4, 0x23, 0xdd, 0x12, 0x7e, 0x34, 0x5d, 0xde,
                0x32, 0xac, 0xca, 0x70, 0x4f, 0x9d, 0xb0, 0x1e, 0x77, 0x10, 0x6e, 0x47, 0xa3, 0x56,
                0xf8, 0x1b, 0x47, 0x38,
            ],
            "el material derivado no es el de HKDF-SHA256 con sal por defecto y esta etiqueta"
        );
    }

    /// Spec «La derivación `v2:` (Argon2id) es determinista **dada la misma sal**» y
    /// «Cambiar la sal en `v2:` cambia la clave derivada».
    ///
    /// Complementa el known-answer test: aquel fija un vector, este fija las dos
    /// propiedades que hacen segura la sal persistida —reproducibilidad y unicidad—.
    #[test]
    fn la_derivacion_argon2id_es_determinista_y_la_sal_la_cambia() {
        let maestra = secreto(MAESTRA);
        let sal = [0x02u8; 16];

        let primera = super::derivar_argon2id(&maestra, &sal);
        let segunda = super::derivar_argon2id(&maestra, &sal);
        assert_eq!(
            primera, segunda,
            "dos derivaciones Argon2id con la misma sal y la misma maestra difieren"
        );

        let otra_sal = [0x03u8; 16];
        let con_otra_sal = super::derivar_argon2id(&maestra, &otra_sal);
        assert_ne!(
            primera, con_otra_sal,
            "cambiar la sal no cambió la clave Argon2id derivada"
        );
    }

    /// 1.46 — Con **otra** `KESTO_MASTER_KEY` el secreto no se descifra.
    #[test]
    fn otra_clave_maestra_deja_el_secreto_ilegible() {
        let en_claro = "secreto-que-no-sobrevive-a-la-rotacion-1-46";

        let almacenado = clave_de(MAESTRA)
            .cifrar(&secreto(en_claro))
            .expect("cifrar con la maestra original no puede fallar");

        let error = clave_de(OTRA_MAESTRA)
            .descifrar(&almacenado)
            .expect_err("con otra maestra el secreto no puede leerse");

        assert!(
            matches!(error, ErrorDeCifrado::NoAutentica),
            "el fallo debe ser el AEAD que no autentica con otra clave: {error}"
        );
    }

    /// Task 4.1 / spec «El valor guardado lleva el prefijo `v1:` (compatibilidad)»:
    /// un sobre `v1:` escrito antes del cambio se sigue leyendo con la misma clave.
    ///
    /// Es la garantía central de la **lectura dual**: si la capa de descifrado dejara
    /// de entender `v1:`, las filas ya guardadas quedarían ilegibles de golpe.
    #[test]
    fn un_sobre_v1_previo_al_cambio_se_sigue_leyendo() {
        let maestra = secreto(MAESTRA);
        let clave = Clave::desde_maestra(&maestra);
        let original = "AKIAIOSFODNN7EXAMPLE-v1-legado-4-1";

        let sobre = sobre_v1_legado(&maestra, original);
        assert!(
            sobre.starts_with("v1:"),
            "el sobre de prueba tiene que ser `v1:`, fue {sobre}"
        );

        let recuperado = clave
            .descifrar(&sobre)
            .expect("un sobre `v1:` previo al cambio tiene que poder leerse (lectura dual)");

        assert_eq!(
            recuperado.expose(),
            original,
            "el valor leído de un `v1:` no es el original"
        );
    }

    /// Task 5.1 / spec «Actualizar un secreto `v1:` lo re-cifra a `v2:`»: la migración
    /// es **perezosa por escritura** —leer `v1:`, descifrar, volver a `cifrar`— y el
    /// resultado es `v2:` sin tocar el valor.
    #[test]
    fn actualizar_un_secreto_v1_lo_recifra_a_v2() {
        let maestra = secreto(MAESTRA);
        let clave = Clave::desde_maestra(&maestra);
        let original = "secreto-v1-a-migrar-5-1";

        let sobre_v1 = sobre_v1_legado(&maestra, original);
        assert!(sobre_v1.starts_with("v1:"));

        // La capa de acceso, al actualizar, descifra el valor viejo y lo re-cifra.
        let recuperado = clave
            .descifrar(&sobre_v1)
            .expect("el `v1:` tiene que leerse para poder migrarlo");
        let re_cifrado = clave
            .cifrar(&recuperado)
            .expect("re-cifrar un secreto no puede fallar");

        assert!(
            re_cifrado.starts_with("v2:"),
            "tras actualizar, el sobre tiene que ser `v2:`, fue {re_cifrado}"
        );

        let final_ = clave
            .descifrar(&re_cifrado)
            .expect("el `v2:` re-cifrado tiene que leerse");
        assert_eq!(
            final_.expose(),
            original,
            "la migración no puede alterar el valor del secreto"
        );
    }

    /// Spec «Cambiar la clave maestra deja los secretos `v1:` y `v2:` ilegibles»: con
    /// **otra** maestra, los dos formatos fallan en alto (no devuelven un secreto vacío).
    #[test]
    fn otra_clave_maestra_deja_ilegibles_los_dos_formatos() {
        let maestra = secreto(MAESTRA);
        let en_claro = "secreto-que-no-sobrevive-a-la-rotacion-ambos-formatos";

        let sobre_v1 = sobre_v1_legado(&maestra, en_claro);
        let sobre_v2 = Clave::desde_maestra(&maestra)
            .cifrar(&secreto(en_claro))
            .expect("cifrar un `v2:` no puede fallar");

        let otra = clave_de(OTRA_MAESTRA);
        for (formato, sobre) in [("v1", sobre_v1), ("v2", sobre_v2)] {
            let error = otra
                .descifrar(&sobre)
                .expect_err("con otra maestra el secreto no puede leerse");
            assert!(
                matches!(error, ErrorDeCifrado::NoAutentica),
                "un sobre `{formato}:` con otra maestra tiene que dar `NoAutentica`: {error}"
            );
        }
    }

    /// 1.50 — Con `RUST_LOG=trace` no aparece ni el valor de `KESTO_MASTER_KEY` ni
    /// el de la clave derivada.
    #[test]
    fn el_registro_no_publica_la_maestra_ni_la_clave_derivada() {
        let (buffer, _guard) = capturar_log();

        let maestra = secreto(MAESTRA);
        let clave = Clave::desde_maestra(&maestra);
        let derivada = super::derivar(&maestra, ETIQUETA);

        let en_claro = "AKIAIOSFODNN7EXAMPLE-no-debe-salir-1-50";
        let sobre = clave
            .cifrar(&secreto(en_claro))
            .expect("cifrar no puede fallar");
        let leido = clave
            .descifrar(&sobre)
            .expect("descifrar lo que se acaba de cifrar no puede fallar");

        tracing::trace!(?clave, "clave de cifrado derivada de la maestra");
        tracing::trace!(?maestra, "clave maestra cargada");

        let log = buffer.texto();

        assert_eq!(
            leido.expose(),
            en_claro,
            "la ida y vuelta debe devolver el mismo valor"
        );

        assert!(
            log.contains("clave de cifrado derivada de la maestra"),
            "la captura por hilo no recibió el registro, así que no prueba nada: {log}"
        );

        assert!(
            log.contains("Clave(<redactada>)"),
            "el `Debug` de la clave no aparece redactado en el registro: {log}"
        );

        assert!(
            !log.contains(MAESTRA),
            "el registro publica el valor de la clave maestra: {log}"
        );

        assert!(
            !log.contains(en_claro),
            "el registro publica el valor en claro del secreto: {log}"
        );

        assert!(
            !log.contains(&sobre),
            "el registro publica el sobre cifrado: {log}"
        );

        let huella = format!("{derivada:?}");
        assert!(
            !log.contains(&huella),
            "el registro publica el material de la clave derivada: {log}"
        );
    }

    /// La clave se comparte entre tareas.
    #[test]
    fn la_clave_es_compartible_entre_hilos() {
        fn assert_send_sync<T: Send + Sync>() {}

        assert_send_sync::<Clave>();
    }

    // ========================================================================
    // Tests RED para Argon2id KDF (kdf-persisted-salt) — bloques 1-3
    // ========================================================================

    /// 1.1 — Known-answer test Argon2id con vector calculado aparte.
    ///
    /// Deriva con [`super::parametros_argon2id`], no con los efectivos: es el test
    /// que ata los parámetros de **producción**. Si cambiara m, t, p o la versión,
    /// el vector dejaría de cuadrar.
    #[test]
    fn known_answer_argon2id_con_vector_rfc() {
        let maestra = secreto(MAESTRA);
        let sal = [0x01u8; 16];
        let material = super::derivar_argon2id_con(super::parametros_argon2id(), &maestra, &sal);

        // Vector known-answer calculado con los parámetros arriba
        assert_eq!(
            *material,
            [
                0x30, 0x53, 0xc4, 0xdb, 0xe1, 0x05, 0x55, 0x2c, 0xb3, 0xa5, 0xd9, 0xa3, 0x08, 0xC4,
                0x80, 0x50, 0x68, 0x36, 0x27, 0x1f, 0x40, 0xe6, 0x71, 0x32, 0xCC, 0x7B, 0xED, 0x86,
                0x1C, 0x17, 0xF6, 0x87,
            ],
            "el material derivado no coincide con el vector known-answer de Argon2id"
        );
    }

    /// Los parámetros de producción son los documentados, uno a uno.
    ///
    /// Complementa al vector known-answer: aquel detecta un cambio de parámetros
    /// porque el hex deja de cuadrar, pero no dice **qué** cambió. Este nombra el
    /// parámetro y explica qué se rompe si se mueve.
    #[test]
    fn los_parametros_de_produccion_son_los_documentados() {
        let p = super::parametros_argon2id();
        assert_eq!(
            p.m_cost(),
            19456,
            "m cambió: la memoria por derivación ya no es la documentada"
        );
        assert_eq!(p.t_cost(), 2);
        assert_eq!(p.p_cost(), 1);
        assert_eq!(p.output_len(), Some(32));
        assert_eq!(
            super::ARGON2ID_VERSION as u32,
            0x13,
            "la versión de Argon2 no es la 1.3"
        );
    }

    /// Las pruebas derivan con parámetros baratos, pero con la misma salida.
    ///
    /// Esto es lo que hace innecesario el cerrojo global y lo que deja el coste
    /// de producción para el binario.
    #[test]
    fn las_pruebas_derivan_con_parametros_baratos() {
        let prueba = super::parametros_efectivos();
        let produccion = super::parametros_argon2id();
        assert!(
            prueba.m_cost() < produccion.m_cost(),
            "las pruebas están pagando el coste de producción: {} KiB por derivación",
            prueba.m_cost()
        );
        assert_eq!(
            prueba.output_len(),
            produccion.output_len(),
            "la salida tiene que seguir siendo de 32 bytes"
        );
        assert_eq!(prueba.p_cost(), 1);
    }

    /// 2.1 — `cifrar` escribe sobre `v2:` con sal, nonce y cifrado (4 partes).
    #[test]
    fn cifrar_escribe_sobre_v2_con_sal_nonce_cifrado() {
        let clave = clave_de(MAESTRA);

        let almacenado = clave
            .cifrar(&secreto("secreto-para-v2-2-1"))
            .expect("cifrar no puede fallar");

        assert!(
            almacenado.starts_with("v2:"),
            "el sobre v2: debe empezar por `v2:`: {almacenado}"
        );

        let partes: Vec<&str> = almacenado.split(':').collect();
        assert_eq!(
            partes.len(),
            4,
            "el sobre v2: debe tener 4 partes (prefijo, sal, nonce, cifrado), tiene {}: {almacenado}",
            partes.len()
        );

        // Parte 1: sal → 16 bytes decodificados
        let sal = STANDARD
            .decode(partes[1])
            .expect("la sal debe ser base64 válido");
        assert_eq!(
            sal.len(),
            16,
            "la sal debe decodificar a 16 bytes, decodificó a {}",
            sal.len()
        );

        // Parte 2: nonce → 12 bytes decodificados
        let nonce = STANDARD
            .decode(partes[2])
            .expect("el nonce debe ser base64 válido");
        assert_eq!(
            nonce.len(),
            12,
            "el nonce debe decodificar a 12 bytes, decodificó a {}",
            nonce.len()
        );

        // Parte 3: cifrado → ≥ 16 bytes (cifrado + tag de 16 bytes)
        let cifrado = STANDARD
            .decode(partes[3])
            .expect("el cifrado debe ser base64 válido");
        assert!(
            cifrado.len() >= 16,
            "el cifrado debe tener al menos 16 bytes (tag), tiene {}",
            cifrado.len()
        );
    }

    /// 2.2 — Dos cifrados del mismo secreto dan sal y nonce distintos.
    #[test]
    fn dos_cifrados_v2_del_mismo_secreto_dan_sal_y_nonce_distintos() {
        let clave = clave_de(MAESTRA);
        let valor = secreto("el-mismo-secreto-para-v2-2-2");

        let primero = clave
            .cifrar(&valor)
            .expect("el primer cifrado no puede fallar");
        let segundo = clave
            .cifrar(&valor)
            .expect("el segundo cifrado no puede fallar");

        assert_ne!(
            primero, segundo,
            "los dos sobres v2: del mismo secreto son iguales"
        );

        let parte_de = |sobre: &str, indice: usize| -> String {
            sobre
                .split(':')
                .nth(indice)
                .expect("el sobre v2: tiene 4 partes")
                .to_owned()
        };

        // Sal (índice 1) distinta
        assert_ne!(
            parte_de(&primero, 1),
            parte_de(&segundo, 1),
            "las dos sales son iguales: la sal no es aleatoria por valor"
        );

        // Nonce (índice 2) distinto
        assert_ne!(
            parte_de(&primero, 2),
            parte_de(&segundo, 2),
            "los dos nonces son iguales: repetir un nonce con la misma clave rompe el AEAD"
        );

        // Texto cifrado (índice 3) distinto
        assert_ne!(
            parte_de(&primero, 3),
            parte_de(&segundo, 3),
            "los dos textos cifrados son iguales"
        );
    }

    /// 3.1 — Descifrar `v2:` devuelve el original.
    #[test]
    fn descifrar_v2_devuelve_el_original() {
        let clave = clave_de(MAESTRA);
        let original = "secreto-original-para-v2-3-1";

        let almacenado = clave
            .cifrar(&secreto(original))
            .expect("cifrar no puede fallar");

        let recuperado = clave
            .descifrar(&almacenado)
            .expect("descifrar lo que se acaba de cifrar no puede fallar");

        assert_eq!(
            recuperado.expose(),
            original,
            "el valor devuelto no es el original"
        );
        assert!(
            !recuperado.expose().contains("v2:"),
            "el prefijo de versión no debe aparecer en el valor devuelto"
        );
    }

    /// 3.2 — El AAD de `v2:` no es el de los tokens: los dominios de uso son distintos.
    ///
    /// Esto solo compara constantes; que el AAD **se use** de verdad en las dos
    /// direcciones lo prueba [`un_sobre_v2_sin_aad_no_se_descifra`], que es el test que
    /// no pasaría con `aad: &[]`.
    #[test]
    fn v2_con_aad_equivocado_falla_cruce_de_dominio() {
        // El AAD de v2 (kesto/secrets/v2) debe ser distinto del de tokens
        assert_ne!(
            super::V2_AAD,
            API_TOKEN_ETIQUETA,
            "el AAD de v2 no puede ser el de tokens"
        );

        // Verificar que cifrar/descifrar funciona (el AAD correcto se usa internamente)
        let clave = clave_de(MAESTRA);
        let original = "secreto-para-aad-test";
        let almacenado = clave.cifrar(&secreto(original)).expect("cifrar");
        let recuperado = clave.descifrar(&almacenado).expect("descifrar");
        assert_eq!(recuperado.expose(), original);
    }

    /// 3.3 — Sal de longitud equivocada en `v2:` devuelve `SalDeLongitudEquivocada`.
    #[test]
    fn sal_longitud_equivocada_en_v2_devuelve_error_tipado() {
        let clave = clave_de(MAESTRA);
        let original = "secreto-para-sal-test";

        // Cifrar un valor legítimo para obtener nonce y cifrado válidos
        let legítimo = clave
            .cifrar(&secreto(original))
            .expect("cifrar no puede fallar");
        let partes_legitimas: Vec<&str> = legítimo.split(':').collect();

        // Caso 1: sal de 8 bytes
        let sal_8_bytes = "AAAAAAAAAAA=";
        let sobre_sal_8 = format!(
            "v2:{sal_8_bytes}:{}:{}",
            partes_legitimas[2], partes_legitimas[3]
        );

        let error = clave
            .descifrar(&sobre_sal_8)
            .expect_err("sal de 8 bytes no puede dar un secreto");

        assert!(
            matches!(
                error,
                ErrorDeCifrado::SalDeLongitudEquivocada { longitud } if longitud == 8
            ),
            "el fallo debe ser SalDeLongitudEquivocada con longitud 8: {error}"
        );

        // Caso 2: sal de 32 bytes
        let sal_32_bytes = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
        let sobre_sal_32 = format!(
            "v2:{sal_32_bytes}:{}:{}",
            partes_legitimas[2], partes_legitimas[3]
        );

        let error = clave
            .descifrar(&sobre_sal_32)
            .expect_err("sal de 32 bytes no puede dar un secreto");

        assert!(
            matches!(
                error,
                ErrorDeCifrado::SalDeLongitudEquivocada { longitud } if longitud == 32
            ),
            "el fallo debe ser SalDeLongitudEquivocada con longitud 32: {error}"
        );
    }

    /// 3.4 — Nonce de longitud equivocada en `v2:` devuelve `NonceDeLongitudEquivocada`.
    #[test]
    fn nonce_longitud_equivocada_en_v2_devuelve_error_tipado() {
        let clave = clave_de(MAESTRA);
        let original = "secreto-para-nonce-test";

        let legítimo = clave
            .cifrar(&secreto(original))
            .expect("cifrar no puede fallar");
        let partes_legitimas: Vec<&str> = legítimo.split(':').collect();

        // Nonce de 8 bytes
        let nonce_8_bytes = "AAAAAAAAAAA=";
        let sobre_nonce_8 = format!(
            "v2:{}:{nonce_8_bytes}:{}",
            partes_legitimas[1], partes_legitimas[3]
        );

        let error = clave
            .descifrar(&sobre_nonce_8)
            .expect_err("nonce de 8 bytes no puede dar un secreto");

        assert!(
            matches!(
                error,
                ErrorDeCifrado::NonceDeLongitudEquivocada { longitud } if longitud == 8
            ),
            "el fallo debe ser NonceDeLongitudEquivocada con longitud 8: {error}"
        );

        // Nonce de 16 bytes
        let nonce_16_bytes = "AAAAAAAAAAAAAAAAAAAAAA==";
        let sobre_nonce_16 = format!(
            "v2:{}:{nonce_16_bytes}:{}",
            partes_legitimas[1], partes_legitimas[3]
        );

        let error = clave
            .descifrar(&sobre_nonce_16)
            .expect_err("nonce de 16 bytes no puede dar un secreto");

        assert!(
            matches!(
                error,
                ErrorDeCifrado::NonceDeLongitudEquivocada { longitud } if longitud == 16
            ),
            "el fallo debe ser NonceDeLongitudEquivocada con longitud 16: {error}"
        );
    }

    /// 3.5 — Cifrado manipulado en `v2:` no autentica (AEAD).
    #[test]
    fn cifrado_manipulado_en_v2_no_autentica() {
        let clave = clave_de(MAESTRA);

        let almacenado = clave
            .cifrar(&secreto("secreto-manipulable-v2-3-5"))
            .expect("cifrar no puede fallar");

        let partes: Vec<&str> = almacenado.split(':').collect();
        let mut cifrado: Vec<char> = partes[3].chars().collect();

        cifrado[0] = if cifrado[0] == 'A' { 'B' } else { 'A' };

        let manipulado = format!(
            "{}:{}:{}:{}",
            partes[0],
            partes[1],
            partes[2],
            cifrado.into_iter().collect::<String>()
        );

        assert_ne!(
            manipulado, almacenado,
            "el aparato de la prueba no cambió nada del sobre"
        );

        let error = clave
            .descifrar(&manipulado)
            .expect_err("un texto cifrado manipulado no puede dar un secreto");

        assert!(
            matches!(error, ErrorDeCifrado::NoAutentica),
            "el fallo debe ser el AEAD que no autentica (incluye AAD), no otro: {error}"
        );
    }

    // ========================================================================
    // Tests de las dos propiedades que hacen segura la sal persistida y el AAD
    // ========================================================================

    /// `descifrar_v2` deriva con **la sal del sobre**, no con una fija.
    ///
    /// Se cifra un secreto, se sustituye la parte 1 del sobre —la sal— por otra sal
    /// válida de 16 bytes y se exige `NoAutentica`. Es lo único que distingue «derivo
    /// con la sal del sobre» de «derivo con una constante»: con una sal fija, todos los
    /// demás tests de este módulo seguirían verdes y este no.
    #[test]
    fn un_sobre_v2_con_otra_sal_no_se_descifra() {
        let clave = clave_de(MAESTRA);
        let original = "secreto-con-la-sal-sustituida";

        let almacenado = clave
            .cifrar(&secreto(original))
            .expect("cifrar no puede fallar");
        let partes: Vec<&str> = almacenado.split(':').collect();

        let sal_del_sobre = STANDARD
            .decode(partes[1])
            .expect("la sal del sobre es base64 válido");
        assert_eq!(
            sal_del_sobre.len(),
            super::ARGON2ID_SALT_LEN,
            "la sal del sobre no tiene 16 bytes"
        );

        // Control: el mismo sobre reescrito con **su** sal sigue descifrando, así que
        // lo único que cambia en el paso siguiente es la sal.
        let identico = format!("v2:{}:{}:{}", partes[1], partes[2], partes[3]);
        assert_eq!(
            clave
                .descifrar(&identico)
                .expect("el sobre con su propia sal tiene que descifrar")
                .expose(),
            original,
            "el sobre reescrito con su sal no devolvió el original"
        );

        // Otra sal válida de 16 bytes: mismo nonce y mismo cifrado, otra clave derivada.
        let otra_sal = [0x5au8; super::ARGON2ID_SALT_LEN];
        assert_ne!(
            otra_sal.as_slice(),
            sal_del_sobre.as_slice(),
            "la otra sal de la prueba coincide con la del sobre"
        );

        let con_otra_sal = format!(
            "v2:{}:{}:{}",
            STANDARD.encode(otra_sal),
            partes[2],
            partes[3]
        );

        let error = clave
            .descifrar(&con_otra_sal)
            .expect_err("con otra sal el AEAD no puede autenticar");

        assert!(
            matches!(error, ErrorDeCifrado::NoAutentica),
            "el fallo debe ser el AEAD que no autentica con la sal cambiada: {error}"
        );
    }

    /// El AAD se usa **de verdad** al descifrar: un sobre `v2:` cifrado sin AAD no vale.
    ///
    /// Se construye el sobre a mano con `Payload { aad: b"" }`, la forma que `cifrar`
    /// nunca escribe, y se exige `NoAutentica`. Sin este test, cambiar el AAD por `&[]`
    /// en `cifrar` y `descifrar_v2` dejaría la batería verde.
    #[test]
    fn un_sobre_v2_sin_aad_no_se_descifra() {
        use aes_gcm::aead::rand_core::RngCore as _;
        use aes_gcm::aead::{Aead as _, OsRng, Payload};
        use aes_gcm::{Aes256Gcm, Key, KeyInit as _, Nonce};

        let maestra = secreto(MAESTRA);
        let sal = [0x11u8; super::ARGON2ID_SALT_LEN];

        let material = super::derivar_argon2id(&maestra, &sal);
        let cifrador = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&material[..]));

        let mut nonce = [0u8; super::LONGITUD_DEL_NONCE];
        OsRng.fill_bytes(&mut nonce);

        let cifrado = cifrador
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: b"secreto-sin-aad",
                    aad: b"",
                },
            )
            .expect("cifrar un sobre de prueba sin AAD no puede fallar");

        let sobre = format!(
            "v2:{}:{}:{}",
            STANDARD.encode(sal),
            STANDARD.encode(nonce),
            STANDARD.encode(cifrado)
        );

        let error = Clave::desde_maestra(&maestra)
            .descifrar(&sobre)
            .expect_err("un sobre cifrado sin AAD no puede descifrarse");

        assert!(
            matches!(error, ErrorDeCifrado::NoAutentica),
            "el fallo debe ser el AEAD que no autentica sin el AAD esperado: {error}"
        );
    }

    /// Un sobre `v2:` con una parte de más no es un sobre: `SobreMalFormado`.
    #[test]
    fn un_sobre_v2_con_cinco_partes_no_se_descifra() {
        let clave = clave_de(MAESTRA);
        let sobre = "v2:AAAAAAAAAAAAAAAAAAAAAA==:AAAAAAAAAAAAAAAA:AAAAAAAAAAAAAAAAAAAAAA==:sobra";

        assert_eq!(
            sobre.split(':').count(),
            5,
            "el aparato de la prueba no construyó un sobre de cinco partes"
        );

        let error = clave
            .descifrar(sobre)
            .expect_err("cinco partes no pueden ser un sobre `v2:`");

        assert!(
            matches!(error, ErrorDeCifrado::SobreMalFormado),
            "el fallo debe ser el sobre mal formado, no otro: {error}"
        );
    }
}
