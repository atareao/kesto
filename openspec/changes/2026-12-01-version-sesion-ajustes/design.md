# Design — Versión del backend en la sesión

## Decisiones

1. **Canal: la sesión, no un endpoint nuevo.** `GET /api/v1/auth/session` ya es el canal autenticado que el panel consulta al montar, y de donde ya deriva el modo de autenticación (`openspec/specs/auth/spec.md:464`). Añadir ahí `version` evita una segunda petición y un segundo endpoint por un solo campo.
2. **Fuente: `env!("CARGO_PKG_VERSION")`.** Es la versión del binario que sirve la petición —la misma imagen que lleva el panel— y no depende de configuración del operador.
3. **Forma: `data.version` (string)** dentro de la envoltura estándar `{status, message, data}`; obligatorio en el tipo TypeScript de la sesión.
4. **`/health` NO se toca**: el test `la_salud_no_debe_incluir_version_auth_mode` permanece como guardia; el contrato público no cambia.
5. **Modo Disabled incluido**: la sesión existe en ambos routers (desarrollo y OIDC); en Disabled el panel completo está abierto por diseño —modo no publicable, solo loopback con `KESTO_ALLOW_INSECURE=1`—, así que ahí la versión tampoco es exposición nueva.

## Alternativas descartadas

- **`GET /api/v1/version` autenticado**: endpoint nuevo para un campo; más superficie de capa de sesión y más código para lo mismo.
- **Inyectar la versión en la build de la UI (`VITE_*`)**: describiría el front, no el backend; la fuente de verdad es el binario que responde.
- **Cabecera HTTP `X-Kesto-Version`**: fuera de la envoltura, sin tipado en el cliente y invisible para los tests de contrato.
