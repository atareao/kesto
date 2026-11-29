# FEATURE-057 — El panel no detecta la sesión OIDC tras pulsar «Entrar»

Issue #214

## Qué es

Corrección del panel que no entraba tras un callback OIDC válido. Después de autenticarse en el proveedor, el navegador volvía a la portada y el usuario tenía que pulsar de nuevo «Entrar»: el frontend condicionaba la consulta de sesión a `health.data.auth_mode`, un campo que el backend ya no devuelve. La sesión existía, pero el panel nunca la buscaba.

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `ui/src/services/session.ts` | Consulta de `/api/v1/auth/session` y derivación del modo de autenticación; punto principal del cambio. |
| `ui/src/pages/ajustes.tsx` | Segundo consumidor de `auth_mode`; decides qué interfaz mostrar a partir de la detección por comportamiento. |
| `ui/src/services/api/types.ts` | Tipos del cliente: `Health.version` y `Health.auth_mode` pasan a ser opcionales. |
| `ui/src/services/session.test.ts` | Tests nuevos con `fetch` simulado para `200`, `401`, `404` y `500`, y health con `data: {}`. |
| `ui/src/services/session.test.tsx` | Tests del servicio de sesión. |
| `ui/src/pages/portada.test.tsx` | Regresión de la portada. |
| `ui/src/pages/ajustes.test.tsx` | Regresión de la página de ajustes. |
| `ui/src/App.test.tsx` | Regresión del arranque de la aplicación. |
| `ui/src/components/Layout/Layout.test.tsx` | Regresión del layout con y sin sesión. |
| `ui/src/components/SoloConSesion/SoloConSesion.test.tsx` | Regresión de la barrera de sesión del panel. |

## Cómo funciona

Al montarse el panel se consulta siempre `GET /api/v1/auth/session`; la decisión ya no depende de lo que diga `/api/v1/health`:

| Respuesta | Resultado |
|---|---|
| `200` | Sesión activa y modo `oidc`. |
| `401` | Sin sesión en modo `oidc`: se ofrece la opción de entrar. |
| `404` | Modo `disabled`: no se exige login. |
| `500` (u otro error) | Error visible, sin falsos positivos de sesión activa. |

En ningún caso se lee `health.data.auth_mode` para decidir si se consulta la sesión ni qué modo está activo. El modo se detecta por el comportamiento del endpoint de sesión, tal como prevé el spec de autenticación.

## Variables/configuración

No se añade ninguna variable ni cambia ninguna configuración. El cliente sigue usando `RUTA_BASE=/api/v1` y `credentials: 'same-origin'`. `/api/v1/health` sigue devolviendo `data: {}`, sin `auth_mode` ni `version`.

## Cómo habilitar/desplegar

Es un cambio seguro en el frontend: no toca el backend, el esquema ni las variables de arranque. Se publica por la vía habitual de release gitflow —PR a `development`, merge a `main` que dispara el tag y el workflow de release— y se despliega mediante la imagen resultante. Para verificarlo en `co1`, tras completar el callback OIDC debe aparecer la llamada `GET /api/v1/auth/session` y el panel debe entrar con la sesión activa en lugar de volver a la portada.

## Decisiones

- SEC-21 (`957e5fa`, refs #168) eliminó `auth_mode` de `/health` para evitar fingerprinting, y sus tests exigen que no esté. **No restaurar `auth_mode`** (ni `version`) en health: la corrección tiene que vivir en el frontend.
- El modo se detecta por comportamiento según el spec de auth, tal como se hizo: `401` en OIDC, `404` en Disabled. Es el contrato ya previsto por el change de SEC-21, que el frontend no llegó a adoptar.

## Follow-ups

- Verificación manual en `co1` con una sesión válida, confirmando que tras el callback se consulta `/api/v1/auth/session` y se muestra la sesión activa.
- El bucle de logs `/tmp/opencode/verificar-co1.sh` debe dejar de dar `A=0` en un intento real con sesión válida.
- Los campos `Health.version` y `Health.auth_mode` ahora son opcionales en el tipo del frontend; en consecuencia, la columna Versión puede quedar vacía.
