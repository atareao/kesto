# Design — Versión del backend en la sesión

## Decisiones

1. **Canal: la sesión, no un endpoint nuevo.** `GET /api/v1/auth/session` ya es el canal autenticado que el panel consulta al montar, y de donde ya deriva el modo de autenticación (`openspec/specs/auth/spec.md:464`). Añadir ahí `version` evita una segunda petición y un segundo endpoint por un solo campo.
2. **Fuente: `env!("CARGO_PKG_VERSION")`.** Es la versión del binario que sirve la petición —la misma imagen que lleva el panel— y no depende de configuración del operador.
3. **Forma: `data.version` (string)** dentro de la envoltura estándar `{status, message, data}`; obligatorio en el tipo TypeScript de la sesión.
4. **`/health` NO se toca**: el test `la_salud_no_debe_incluir_version_auth_mode` permanece como guardia; el contrato público no cambia.
5. **Modo Disabled: sin sesión, sin versión.** La spec base (`openspec/specs/auth/spec.md:10`) declara que en `Disabled` NO SHALL declararse las rutas de `/api/v1/auth/*`, y el panel distingue el modo precisamente por ese `404` (test vivo `en_desarrollo_el_flujo_no_esta_montado_y_contesta_404`). Por eso la versión SO SHALL existir en la sesión de modo OIDC; en `Disabled` el panel NO SHALL pedirla y SHALL tolerar su ausencia (el item «Versión» se pinta vacío o con un marcador neutro). **Corrección sobre la v1 de este design**, que asumía erróneamente la sesión montada en ambos routers.

## Alternativas descartadas

- **`GET /api/v1/version` autenticado**: endpoint nuevo para un campo; más superficie de capa de sesión y más código para lo mismo.
- **Inyectar la versión en la build de la UI (`VITE_*`)**: describiría el front, no el backend; la fuente de verdad es el binario que responde.
- **Cabecera HTTP `X-Kesto-Version`**: fuera de la envoltura, sin tipado en el cliente y invisible para los tests de contrato.
- **Montar la sesión en modo `Disabled` para servir la versión**: violaría la spec base (rutas `/api/v1/auth/*` no declaradas en `Disabled`) y rompería la detección de modo del panel, que usa el `404` como señal.
