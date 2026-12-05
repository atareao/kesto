# Tasks

## 1. Marco SDD

- [x] 1.1 Escribir `proposal.md`, el delta de `api-resources`, `tasks.md` y `plans/PLAN-068.md`, y verificar con `openspec validate 2026-12-05-endpoint-resolucion-dns` que el change es válido.
- [x] 1.2 Verificar con `just check` que el punto de partida está en verde antes de tocar código.

## 2. Red (TDD)

- [x] 2.1 Escribir en `src/rustic/endpoint.rs` las pruebas de `comprobar_direcciones`: loopback sin permiso se rechaza; loopback con permiso se admite; metadatos se rechaza siempre, con permiso o sin él; una lista con una dirección privada y otra de metadatos se rechaza. Ejecutar `cargo test --workspace` y verificar que **fallan** por símbolo inexistente mientras el resto sigue en verde.
- [x] 2.2 Escribir las pruebas de `validar_resuelto` con un `Resolutor` falso: resuelve a loopback sin permiso (rechazo); resuelve a metadatos con permiso (rechazo); resuelve a privada (admite); el resolvedor falla (admite); lista vacía (admite); `localhost` (rechazo por forma **sin** llamar al resolvedor); un nombre que resuelve a `::ffff:127.0.0.1` (rechazo por loopback). Verificar el rojo.
- [x] 2.3 Escribir en `src/api/repositories.rs` la prueba de borde con resolvedor falso: alta y edición de un `endpoint` que resuelve a loopback contestan `400` nombrando `endpoint` y no escriben ni modifican fila. Verificar el rojo.

## 3. Verde (implementación mínima)

- [x] 3.1 Añadir a `src/rustic/endpoint.rs`: `DireccionRechazada` (`Loopback`, `EnlaceLocal`, `Metadatos`, `NoEspecificada`), `Motivo::NombreResuelveA(DireccionRechazada)` con su `Display`, `Comprobacion` (`Admisible`, `Resolver { nombre: String, puerto: u16 }`), el trait `Resolutor` con `fn resolver(&self, nombre: &str, puerto: u16) -> impl Future<Output = Option<Vec<IpAddr>>> + Send`, `ResolutorDelSistema` (`tokio::net::lookup_host`), `comprobar`, `comprobar_direcciones` y `validar_resuelto`. Una sola función decide la clase de rechazo, compartida por dirección literal y resuelta; reutilizar `ip_sin_envolver`. Verificar `cargo test --workspace`.
- [x] 3.2 Hacer `endpoint_admisible` `async` con una variante inyectable `endpoint_admisible_con` y pasar `ResolutorDelSistema` en el alta y en la edición. Verificar `cargo test --workspace`.
- [x] 3.3 Verificar el verde completo con `just check`.

## 4. Refactor y documentación

- [x] 4.1 Confirmar que la tabla de clases no está duplicada y que `cargo clippy --workspace --all-targets -- -D warnings` no da avisos.
- [x] 4.2 Reescribir el párrafo de la limitación en `docs/ARQUITECTURA.md`, escribir `docs/FEATURE-067-endpoint-resolucion-dns.md`, anotar la entrega en `docs/ESTADO.md` y abrir el issue de seguimiento del pinning de IP con la evidencia del registry.
- [x] 4.3 `just check-all` en verde.

## 5. Cierre

- [x] 5.1 Ejecutar `openspec archive 2026-12-05-endpoint-resolucion-dns` y verificar que `openspec/specs/api-resources/spec.md` ya no contiene «NO SHALL resolver el nombre».
- [x] 5.2 Abrir el PR `feature/endpoint-resolucion-dns` → `development` y comentar en #182 el resultado con la limitación declarada y el issue de seguimiento. — PR #264.
