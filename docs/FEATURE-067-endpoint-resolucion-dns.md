# FEATURE-067 — Resolver el nombre del `endpoint` en el borde

- **Issue:** #182 (cabo abierto de SEC-07 / #163; último remanente de la auditoría #156).
- **Seguimiento:** #263 — fijar la IP resuelta y cerrar la ventana de DNS rebinding.
- **Plan:** `plans/PLAN-068-COMPLETED.md`.
- **Change OpenSpec:** `openspec/changes/2026-12-05-endpoint-resolucion-dns/`.

## Qué es

El `endpoint` de un repositorio se validaba por su **forma**: se rechazaban la dirección de enlace local, la de metadatos, la no especificada, el loopback sin permiso, las credenciales embebidas y la IPv4 embebida en una IPv6, pero un **nombre** se aceptaba sin resolverlo. Así, `https://localhost.attacker.example:9000` que resolviera a `127.0.0.1` —o cualquier nombre que resolviera a `169.254.169.254`— pasaba la puerta, y el alta además hablaba con ese destino.

Ahora el borde resuelve el nombre en el alta y en la edición y juzga **todas** sus direcciones con las mismas reglas que aplica a una dirección literal.

## Ficheros implicados

| Fichero | Qué aporta |
|---|---|
| `src/rustic/endpoint.rs` | `Comprobacion`, `DireccionRechazada`, `Motivo::NombreResuelveA`, el trait `Resolutor`, `ResolutorDelSistema`, `comprobar`, `comprobar_direcciones` y `validar_resuelto`. |
| `src/api/repositories.rs` | `endpoint_admisible` es `async`, recibe el resolvedor y se llama desde el alta y la edición. |
| `src/state.rs` | `AppState::resolutor: Arc<dyn Resolutor>`, con `AppState::new` (sistema) y `AppState::con_resolutor` (inyectado). |
| `src/test_support.rs` | `ResolvedorDePrueba` y `estado_de_prueba_con_resolutor`; todos los estados de prueba inyectan un resolvedor que **no** resuelve. |

## Cómo funciona

1. **`validar(valor, permitir_inseguro)`** — la forma, sin red: URL absoluta con esquema y host, credenciales, esquema, dirección literal y nombre local. Sin cambios de comportamiento.
2. **`comprobar(valor, permitir_inseguro)`** — corre `validar` y decide qué falta: `Comprobacion::Admisible` (dirección literal o nombre local) o `Comprobacion::Resolver { nombre, puerto }`. El nombre se normaliza (sin punto final, en minúsculas) y el puerto es el del `endpoint` o el del esquema (443/80).
3. **`comprobar_direcciones(&[IpAddr], permitir_inseguro)`** — juzga cada dirección con `clase_de_rechazo`, la **misma** tabla que usa una dirección literal: metadatos → enlace local → no especificada → loopback (con permiso). Antes desmapea la IPv4 embebida en IPv6, así que la IPv4-mapeada y el NAT64 se juzgan por la IPv4 que de verdad se alcanza.
4. **`validar_resuelto(valor, permitir_inseguro, &resolutor)`** — compone las tres: si hay que resolver, llama al resolvedor y juzga la lista completa. Un fallo de resolución, una lista vacía o el plazo agotado **no** se rechazan: no hay dirección que juzgar.
5. **`ResolutorDelSistema`** — `tokio::net::lookup_host` envuelto en `tokio::time::timeout(ESPERA_MAXIMA_DE_RESOLUCION, …)` (3 s). Agotado el plazo se trata como un fallo de resolución.
6. **El borde** — `endpoint_admisible(endpoint, permitir_inseguro, state.resolutor.as_ref()).await` en `POST` y en `PUT`. Un `400` nombra el campo, dice la clase (loopback, enlace local, metadatos, no especificada) y **no** repite ni la URL ni la dirección resuelta.

## Configuración

No hay variable nueva. `KESTO_ALLOW_INSECURE_ENDPOINT=1` sigue rebajando el esquema `http` y el loopback —también cuando el loopback llega por resolución—; nunca rebaja enlace local, metadatos ni no especificada.

## Cómo habilitar y desplegar

Nada que habilitar: la validación se aplica desde el arranque. El alta y la edición ganan hasta 3 s de latencia cuando el nombre no resuelve; cuando resuelve, la latencia es la de la consulta.

## Decisiones

1. **En el borde, no en el motor**: la edición no conecta con el destino y una comprobación en el motor no la alcanzaría.
2. **Todas las direcciones**: basta una rechazada para rechazar el nombre; no se acepta un nombre por tener alguna dirección buena.
3. **Un nombre que no resuelve no se rechaza**: no hay dirección que juzgar, y un corte de DNS no debe convertir una edición en un `400`; el alta ya contesta `502` si el destino no responde.
4. **El permiso rebaja el loopback también resuelto**: es el mismo caso —el destino está en mi propia máquina— y el mismo permiso.
5. **Resolvedor inyectable** (`trait Resolutor`): producción `ResolutorDelSistema`, pruebas `ResolvedorDePrueba`. Ninguna prueba consulta el DNS del sistema.
6. **La IP de la conexión no se fija**: ver la limitación.

## Limitación declarada y seguimiento

La validación resuelve el nombre en el borde, pero el cliente S3 vuelve a resolver al conectar: entre las dos consultas cabe un cambio de DNS (*DNS rebinding*). Fijar la dirección exige sustituir el transporte HTTP del cliente, y `rustic_backend` 0.8.0 construye su propio `reqwest::Client` desde un mapa de opciones, sin clave de resolución, sin constructor desde un `Operator` propio y con el transporte por omisión de `opendal` instalado antes de `main`. Se sigue en **#263**.

Dos consecuencias más, también escritas en la spec: la validación **no** revalida las filas guardadas antes del cambio (la puerta está en el alta y la edición), y la resolución es una consulta DNS del proceso, así que un operador autenticado puede provocar consultas a nombres que él elige; eso **no** es una defensa.

## Verificación

- `just check` en verde: **1047 pruebas**, 0 fallos.
- `rustic::endpoint` pasa de 15 a **24** pruebas; `api::repositories` de 33 a **35**.
- Casos cubiertos en la ruta resuelta: loopback IPv4 e IPv6, `::ffff:127.0.0.1`, NAT64 `64:ff9b::7f00:1`, enlace local (`fe80::1`), metadatos IPv4 e IPv6 (`fd00:ec2::254`) y no especificada (`0.0.0.0`, `::`).
- Pruebas de handler: el alta y la edición con un nombre que resuelve a loopback contestan `400` y no escriben ni modifican fila.
