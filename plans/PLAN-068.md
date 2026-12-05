# PLAN-068 — Resolver el nombre del `endpoint` (DNS) en el borde

- **Issue:** #182 — cabo abierto de SEC-07 / #163 (PR #181); último remanente de la auditoría #156. **Seguimiento del pinning de IP:** #263.
- **Change OpenSpec:** `openspec/changes/2026-12-05-endpoint-resolucion-dns/`.
- **Rama:** `feature/endpoint-resolucion-dns`, desde `development`.
- **Doc de entrega:** `docs/FEATURE-067-endpoint-resolucion-dns.md`.

## Objetivo

Que un `endpoint` cuyo **nombre** resuelve a loopback, enlace local, metadatos o dirección no especificada se rechace en el borde con `400`, igual que hoy se rechaza una dirección literal. Cerrar el caso estático de #182 y dejar escrito con precisión el hueco que no se cierra: la IP de la conexión no se fija.

## Decisiones

1. La resolución vive en el **borde** (alta y edición), no en el motor: la edición no conecta y una comprobación en el motor no la alcanzaría.
2. Se juzgan **todas** las direcciones resueltas; basta una rechazada para rechazar el nombre.
3. Un nombre que **no resuelve** no se rechaza: no hay dirección que juzgar, y un corte de DNS no debe impedir una edición; el alta ya contesta `502` si no conecta.
4. El permiso rebaja el loopback **también** cuando llega por resolución; nunca rebaja enlace local, metadatos ni no especificada.
5. El resolvedor se **inyecta** (`trait Resolutor`): `ResolutorDelSistema` en producción, falso en pruebas. Ninguna prueba hace red.
6. **No se fija la IP.** `rustic_backend` 0.8.0 construye su propio `reqwest::Client` desde el mapa de opciones —sin clave de resolución—, envuelve un `HttpTransporter` por operador, y `OpenDALBackend` no se construye desde un `Operator`; `opendal-service-s3-0.59.5` no expone `http_client`; y `HttpTransporter::install_default` es first-installed-wins y ya lo ocupa el `ctor` de la fachada. Issue de seguimiento.

## Fases

- **SDD:** proposal + delta de `api-resources` + este plan. **Parada para aprobación del usuario.**
- **Red:** pruebas de `comprobar_direcciones`, de `validar_resuelto` con resolvedor falso y de borde en alta/edición. `cargo test --workspace` en rojo por símbolo, resto verde.
- **Verde:** tipos y funciones en `endpoint.rs`; `endpoint_admisible` async en `repositories.rs`. `just check`.
- **Refactor:** una sola tabla de clases; `docs/ARQUITECTURA.md`, `docs/FEATURE-067-*`, `docs/ESTADO.md`; `just check-all`.
- **Cierre:** `openspec archive`, PR a `development`, comentario en #182.

## Riesgos

- **Falsa sensación de seguridad:** el `400` no detiene un rebinding. La spec lo declara y el issue de seguimiento lo persigue; el comentario de cierre de #182 NO debe decir «TOCTOU cerrado».
- **Disponibilidad:** resolver en la edición añade una consulta DNS a cada `PUT`. Se mitiga no rechazando cuando no resuelve.
- **Pruebas sin red:** cualquier prueba que dependa del resolvedor del sistema es frágil; toda la lógica se prueba con el resolvedor falso.

## Verificación final

- `just check-all` en verde.
- `rg -n 'NO SHALL resolver el nombre' openspec/specs/` sin resultados tras archivar.
- Un `endpoint` con nombre que resuelve a `127.0.0.1` contesta `400` en el alta y en la edición.
- El issue #263 queda abierto con la evidencia del registry y el criterio de cierre.
