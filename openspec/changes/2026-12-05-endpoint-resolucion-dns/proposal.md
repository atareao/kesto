# Proposal

## Why

El endurecimiento del `endpoint` (SEC-07 / #163, PR #181) rechaza por **forma**: dirección de enlace local, de metadatos, no especificada, loopback, credenciales embebidas e IPv4 embebida en una IPv6. **No resuelve el nombre**, y lo declara como limitación conocida.

El hueco que eso deja es real: `https://localhost.attacker.example:9000` que resuelve a `127.0.0.1`, o cualquier nombre que resuelva a `169.254.169.254`, **pasa** la puerta. Con una sesión de operador eso permite apuntar el «almacén S3» al loopback del propio Kesto —su API, su base de datos— o a la dirección de metadatos de la instancia, donde el proveedor deja sus credenciales. El alta, además, habla con el destino, así que la credencial del repositorio viaja al lugar que eligió quien escribe el `endpoint`.

Issue #182: es el último cabo abierto de la auditoría read-only #156 (SEC-01..SEC-22).

## What Changes

- `src/rustic/endpoint.rs` separa la decisión pura de la resolución: `comprobar` devuelve `Admisible` o `Resolver { nombre, puerto }`, y `comprobar_direcciones` aplica a una lista de direcciones las **mismas** reglas que a una dirección literal. Una sola función decide la clase de rechazo; no se duplica la tabla.
- `validar_resuelto` compone las dos con un `Resolutor` inyectable. Producción usa `ResolutorDelSistema` (`tokio::net::lookup_host`); las pruebas usan un resolvedor falso, así que **ninguna prueba hace red**.
- `endpoint_admisible` (`src/api/repositories.rs`) pasa a `async` y usa `validar_resuelto` en el alta y en la edición. Los dos handlers ya son `async`: no cambia ningún contrato HTTP.
- Motivo nuevo `Motivo::NombreResuelveA(DireccionRechazada)` para que el `400` distinga «el nombre resuelve a…» de «el host es…», sin incluir la dirección concreta.
- Un nombre que **no resuelve** no se rechaza: no hay dirección que juzgar, un corte de DNS no debe bloquear una edición, y el alta ya contesta `502` si el destino no responde.
- La spec `api-resources` deja de decir «NO SHALL resolver el nombre» y pasa a resolverlo, declarando por escrito la ventana que queda abierta.

## Decisión: por qué NO se fija la IP en esta entrega

Verificado leyendo el código de las dependencias en el registry (`~/.cargo/registry/src/index.crates.io-*/`):

- `rustic_backend 0.8.0`, `src/opendal.rs`: construye el cliente HTTP por su cuenta — `let client = reqwest_client(&options)?; let http_transport = HttpTransporter::new(ReqwestTransport::new(client)); let operation_context = OperationContext::new().with_http_transport(http_transport);` — y después `opendal::Operator::via_iter(scheme, options)?.with_context(operation_context)`.
- `rustic_backend 0.8.0`, `src/reqwest.rs`: el mapa de opciones solo reconoce `timeout`, `http-read-timeout`, `http-connect-timeout`, `http-cacert`, `http-tls-client-cert`, `http-insecure-tls` y `http-referer`. No hay clave de resolución DNS ni forma de entregar un `reqwest::Client` propio.
- `rustic_backend 0.8.0`: `OpenDALBackend` solo se construye con `new(path, options)`; no hay constructor desde un `Operator` ni campo público.
- `opendal-service-s3-0.59.5/src/backend.rs`: el builder de S3 no expone `http_client` ni `http_transport`.
- `opendal_core-0.59.5/src/types/http_transport/mod.rs`: `HttpTransporter::install_default` es **first-installed-wins**, y la fachada `opendal` lo ocupa desde un `ctor` antes de `main` (`opendal-0.59.5/src/lib.rs`) mientras esté activa `auto-register-services`, que `rustic_backend` activa por defecto y que no se puede desactivar por unificación de features.

Conclusión: fijar la dirección exige un cambio **upstream** en `rustic_backend` (una opción de resolución) o un backend propio. No cabe en este cambio. Se abre un issue de seguimiento con esta evidencia y el requisito lo declara. Lo que sí se cierra es el caso estático: un nombre que hoy resuelve a loopback o a metadatos se rechaza.

## Capabilities

### New Capabilities

Ninguna.

### Modified Capabilities

- `api-resources`: el requisito «El alta y la edición de un repositorio validan el `endpoint`» se reescribe para resolver el nombre, juzgar **todas** las direcciones resueltas y declarar la limitación de DNS rebinding.

## Impact

- `src/rustic/endpoint.rs` — tipos, funciones y pruebas unitarias con resolvedor falso.
- `src/api/repositories.rs` — `endpoint_admisible` async, dos puntos de llamada (alta y edición) y sus pruebas.
- `openspec/specs/api-resources/spec.md` — requisito modificado al archivar.
- `docs/ARQUITECTURA.md`, `docs/ESTADO.md`, `docs/FEATURE-067-endpoint-resolucion-dns.md`.
- Sin cambios de esquema, de configuración ni de contrato HTTP: mismo `201`/`200`, mismo `502`, y el mismo `400` con un motivo más preciso.
