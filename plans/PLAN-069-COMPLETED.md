# PLAN-069 — Interfaz de claves API en Ajustes y publicación de `kesto-mcp` en crates.io

**Issue:** #278 · **Rama:** `feature/claves-api-y-publicar-mcp` (desde `development`) · **Spec:** `openspec/changes/claves-api-ui-y-publicar-mcp/` · **Feature doc:** `docs/FEATURE-069-claves-api-ui-y-mcp.md`

## 1. Contexto verificado en el repo (2026-12-13)

- **Backend de tokens: completo y probado, no se toca.** `src/api/tokens.rs` monta `GET /api/v1/tokens` (listado paginado, sin valor en claro ni hash), `POST /api/v1/tokens` (alta, `201`, valor en claro **una sola vez** en `TokenEmitidoDelCable.token`, prefijo `kesto_`, 256 bits) y `DELETE /api/v1/tokens/{id}` (revocación idempotente, `200` con `data: null`). Vista del listado (`TokenDelCable`): `id`, `name`, `scopes` (texto `read`/`run`), `created_at`, `expires_at` (nullable), `revoked_at` (nullable), `last_used_at` (nullable). Alta (`AltaDeTokenDelCable`, `deny_unknown_fields`): `name` (no vacío tras trim), `scopes` (≥1, vocabulario cerrado `read`/`run`, duplicados colapsados), `expires_at` (RFC 3339 opcional). Gestión solo con **sesión** (OIDC): un token no puede emitir/listar/revocar tokens (gate en `src/auth/middleware.rs`; tests en `src/api/tokens.rs`). En modo `disabled` las rutas **no se montan** (404 con envoltura) — ver `src/api/mod.rs`.
- **UI: no existe nada de tokens.** Ni tipos (`ui/src/services/api/types.ts`: `Target`, `Repository`, `Job`… sin `Token`/`ClaveApi`), ni módulo API (`ui/src/api/` no tiene `tokens.ts`), ni página. La pantalla `ui/src/pages/ajustes.tsx` (export `Ajustes`, ~374 líneas) organiza dos secciones —Targets y Repositorios— con tablas Antd, modales de alta/edición (`ModalDeTarget`, `ModalDeRepositorio`), `Popconfirm` para borrado, hooks `useTargets`/`useRepositorios` y un `Aviso` local `{tipo, texto}` para mensajes. Tests en `ui/src/pages/ajustes.test.tsx`.
- **Cliente API del panel:** `peticion<T>(ruta, {method, cuerpo, signal})` desde `ui/src/services/api/client.ts` (`RUTA_BASE = '/api/v1'`); listados con `listaDe<T>(respuesta, nombre)` desde `ui/src/services/api/envelope.ts` (acepta array plano o envoltura paginada `{items,total,limit,offset,next_page}`). Ejemplo a seguir: `ui/src/api/repositorios.ts` + `ui/src/hooks/useRepositorios.ts` (TanStack Query).
- **MCP existe pero no se publica:** crate `kesto-mcp` (workspace, `members = ["kesto-mcp"]`), versión `0.1.0`, **`publish = false`**, **sin `kesto-mcp/README.md`**; metadatos actuales: `description`, `license = "MIT"`. Transporte stdio (defecto) y Streamable HTTP (`--transport http`, `--bind`), binario descrito en `kesto-mcp/src/main.rs`; env: `KESTO_URL` (obligatoria), `KESTO_API_TOKEN`, `KESTO_MCP_BIND_ADDRESS`, `KESTO_MCP_ALLOWED_HOSTS`. Documentado en `docs/FEATURE-030-mcp.md` y `docs/ENTORNO.md`.
- **Pipeline de release:** un merge a `main` es una release. `release-prepare.yml` usa **vampus** (`.vampus.yml`: `current_version: 0.25.0`, `replaces` solo cubre `Cargo.toml` raíz con el patrón `^version\s*=\s*"{{current_version}}"$`), sincroniza `Cargo.lock` (`cargo update --workspace` tras leer la entrada `name = "kesto"`), genera `CHANGELOG.md` con git-cliff y hace commit+tag con `git add CHANGELOG.md .vampus.yml Cargo.toml Cargo.lock`. `release.yml` (al tag `v*`): preflight detecta `publish = false` en `Cargo.toml` raíz (hoy **no** está: el crate `kesto` sí se publica) y el job `publish` hace `cargo publish` con chequeo idempotente contra la API de crates.io. **Nadie publica `kesto-mcp`.**
- `README.md` raíz (línea 27) dice que `kesto-mcp` lleva `publish = false` «a propósito, para no dejar un placeholder permanente en crates.io»: esa frase hay que actualizarla al publicar.

## 2. Decisiones tomadas con el usuario (2026-12-13)

1. **UI en Ajustes**, sección «Claves API» dentro de `ui/src/pages/ajustes.tsx` (sin ruta nueva ni entrada de menú nueva).
2. **`kesto-mcp` se publica en crates.io en cada release**, con versión **sincronizada** con el workspace (misma versión que `kesto` y `.vampus.yml`).
3. **Snippet de conexión tras crear**: mostrar el valor en claro una sola vez junto al snippet MCP listo para pegar (`KESTO_URL` + `KESTO_API_TOKEN`), con botón de copiar. El token vive solo en el estado del modal; al cerrar se descarta (ni `localStorage`, ni query de listado).

## 3. Objetivo

Que un operador con sesión pueda, desde Ajustes: crear una clave API con nombre/scopes/caducidad, copiar el valor y el snippet de conexión MCP, ver el inventario (estado, caducidad, último uso) y revocar claves; y que `kesto-mcp` se publique en crates.io automáticamente con cada release, instalable con `cargo install kesto-mcp`.

## 4. Tareas

### Fase A — Frontend de claves API (TDD, `@frontend-dev`)

- [x] **RED:** tests para el módulo API (`ui/src/api/claves.test.ts`): `listarClaves()` desenvuelve el paginado de `GET /tokens` vía `listaDe`; `crearClave({name, scopes, expires_at})` POSTea a `/tokens`; `revocarClave(id)` hace DELETE y espera `null`. Mocks con el patrón de `ui/src/api/repositorios.test.ts`. Confirmar RED con `pnpm test` (o `npx vitest run`) en `ui/`.
- [x] **Tipos** en `ui/src/services/api/types.ts`: `ClaveApi` (id, name, scopes, createdAt/expiresAt/revokedAt/lastUsedAt como string|null — seguir la convención de nombres del fichero), `AltaClaveApi { name; scopes: ('read'|'run')[]; expires_at?: string }`, `ClaveEmitida extends ClaveApi { token: string }`. Sin campos extra que el backend no devuelva.
- [x] **Módulo API** `ui/src/api/claves.ts` con `listarClaves`, `crearClave`, `revocarClave` (patrón de `repositorios.ts`).
- [x] **Hook** `ui/src/hooks/useClavesApi.ts` (TanStack Query, patrón de `useRepositorios`): listado con clave de query propia; mutaciones de alta (invalidan el listado) y revocación (invalidan el listado). La respuesta del alta con el token **no** se guarda en la caché de la query: el componente la transfiere a estado local del modal.
- [x] **Componente** `ui/src/components/SeccionClavesApi/SeccionClavesApi.tsx` (+ `.test.tsx`): tabla con nombre, scopes como `Tag` (`read`/`run`), creada, caducidad («Sin caducidad»), último uso («Nunca»), estado derivado (Vigente / Revocada / Caducada), acción Revocar con `Popconfirm` (deshabilitada si ya está revocada). Botón «Nueva clave API» que abre el modal. Manejo de error de carga con `EstadoDeError` y de vacío con `Empty`, como el resto del panel.
- [x] **Modal de alta** `ui/src/components/ModalDeClave/ModalDeClave.tsx` (+ test): nombre obligatorio; scopes con checkbox `read` (consultar) y `run` (consultar y lanzar copias), mínimo uno válido; caducidad opcional (`DatePicker` → ISO 8601/RFC 3339, o sin caducidad). Importante: el texto del scope `run` debe dejar claro que incluye lectura y que **ningún token restaura ni borra**.
- [x] **Modal de éxito con el valor una sola vez:** campo de solo lectura con el token, botón Copiar, y snippet MCP con botón Copiar:
      ```json
      { "$schema": "https://opencode.ai/config.json", "mcp": { "kesto": { "type": "local", "command": ["kesto-mcp"], "environment": { "KESTO_URL": "<origin>", "KESTO_API_TOKEN": "<token>" } } } }
      ```
      `KESTO_URL` = `window.location.origin` (la URL desde la que se sirve el panel). Al cerrar el modal, el componente descarta el token de su estado. Test: el token no aparece en `localStorage` ni persiste tras cerrar y reabrir la sección.
- [x] **Integrar en Ajustes** (`ui/src/pages/ajustes.tsx`): tercera sección «Claves API» bajo Repositorios, con el componente anterior. **Modo `disabled`:** si `useSesion()` indica modo sin sesión OIDC (o el listado responde 404), mostrar un aviso informativo («La gestión de claves API requiere sesión con OIDC; en modo de desarrollo sin autenticación las rutas de tokens no están montadas») en vez de un error crudo ni una tabla rota. Test para ambos modos.
- [x] Tests de componente: render del listado con dos claves (una vigente, una revocada), alta feliz (muestra token + snippet), alta con nombre vacío (validación), revocación con confirmación, degradación en modo `disabled`.
- [x] **GREEN:** `pnpm run lint` → `npx tsc --noEmit` → `pnpm test` en `ui/` en verde.

### Fase B — Publicar `kesto-mcp` en crates.io (`@backend-dev`)

- [x] **`kesto-mcp/Cargo.toml`**: quitar `publish = false`; `version` sincronizada con la raíz (hoy raíz = `0.25.0` según `.vampus.yml`): dejarla en `0.25.0` para que la próxima release publique `kesto-mcp 0.25.0` (o el bump que toque). Añadir `repository = "https://github.com/atareao/kesto"` y `readme = "README.md"`; mantener `description` y `license`. Verificar con `cargo publish --dry-run -p kesto-mcp` que no faltan ficheros del paquete (el crate no debe arrastrar `tests/` innecesarios ni fallar por el `readme` ausente — el README se crea en la tarea siguiente antes del dry-run final).
- [x] **`kesto-mcp/README.md`** (nuevo): qué es, instalación (`cargo install kesto-mcp`), configuración para clientes MCP (ejemplo opencode con `command: ["kesto-mcp"]` y `environment` con `KESTO_URL`/`KESTO_API_TOKEN`), transporte HTTP (`--transport http`, `--bind`, `KESTO_MCP_ALLOWED_HOSTS`), y enlace a `docs/FEATURE-030-mcp.md`. Copia breve, sin duplicar el FEATURE.
- [x] **`.vampus.yml`**: añadir entrada en `replaces` para `kesto-mcp/Cargo.toml` con el mismo patrón `^version\s*=\s*"{{current_version}}"$`, de modo que cada bump mueva las dos versiones a la vez. Verificar el invariante del workflow: antes de llamar a vampus, ambos ficheros deben estar en sintonía con `current_version` (0.25.0).
- [x] **`release-prepare.yml`**: incluir `kesto-mcp/Cargo.toml` en el `git add` del commit de release (junto a `CHANGELOG.md .vampus.yml Cargo.toml Cargo.lock`). La sincronización de `Cargo.lock` ya usa `--workspace`, que cubre a `kesto-mcp`.
- [x] **`release.yml`, job publish**: tras publicar `kesto`, publicar también `kesto-mcp` con el mismo patrón idempotente (comprobar antes la API de crates.io `crates/kesto-mcp/${VERSION}`; si ya existe, saltar). Orden: primero `kesto-mcp` o primero `kesto` da igual (no hay dependencia entre ellos: `kesto-mcp` no depende de `kesto` en Cargo); usar `cargo publish -p kesto-mcp`. Mantener el job condicionado a `publish_crate`.
- [x] **Dry-run de ambos crates** en verde (`cargo publish --dry-run` y `cargo publish --dry-run -p kesto-mcp`) y `just check` (fmt + clippy `--workspace` + test `--locked --workspace`) en verde. Ojo: quitar `publish = false` no cambia el código; si el dry-run pide algún fichero (`readme`), lo crea la tarea del README.
- [x] Actualizar la frase de `README.md` raíz (línea 27) que dice que `kesto-mcp` tiene `publish = false` a propósito.

### Fase C — Docs y cierre

- [x] `docs/FEATURE-069-claves-api-ui-y-mcp.md`: qué es, ficheros implicados, cómo funciona (flujo alta → copiar token/snippet → conectar MCP; revocación; modo disabled), variables/config (`KESTO_URL`, `KESTO_API_TOKEN`), publicación en crates.io (vampus + release.yml), decisiones y follow-ups. Actualizar `docs/FEATURE-030-mcp.md` solo si dice que no se publica (añadir nota con enlace al 069).
- [x] Auditoría: `@react-reviewer` sobre el frontend; `@rust-reviewer` NO aplica (sin cambios de código Rust salvo workflows/Cargo.toml) — en su lugar, verificación de los dry-run y de que `just check-all` sigue en verde.
- [x] Marcar tareas de `openspec/changes/claves-api-ui-y-publicar-mcp/tasks.md` completadas; archivar el change (`openspec archive`) al mergear. Renombrar este plan a `plans/PLAN-069-COMPLETED.md` (`git mv`, nunca borrar). Commit(s) gitmoji en `feature/claves-api-y-publicar-mcp`, PR a `development`, cerrar el issue #278.

## 5. Fuera de alcance

- Cambios en el contrato backend de tokens (fijado por la spec `api-tokens`): sin `PUT`, sin `GET /{id}`, sin editar scopes de un token vivo (revocar y emitir otro).
- Nuevas herramientas MCP: el catálogo cerrado de nueve (FEATURE-030) no se amplía en este plan.
- Binario `kesto-mcp` en la imagen Docker o en GitHub Release assets: la publicación es crates.io (`cargo install kesto-mcp`).
- Rotación de tokens ni caducidad por defecto automática: la caducidad es opcional por alta, como hoy.

## 6. Riesgos y notas

- **El token en claro es el único momento de exposición:** el modal de éxito es el único sitio donde vive; prohibido persistirlo (sin `localStorage`, sin caché de query query persistida, sin logs). Test explícito de no-persistencia.
- **vampus aborta en silencio (exit 0)** si un fichero `replaces` no casa: el workflow ya comprueba antes/después; al añadir `kesto-mcp/Cargo.toml` hay que asegurarse de que el patrón casa con el literal `version = "0.25.0"` en el momento del bump, o el bump fallará en alto (comportamiento deseado).
- **Primera publicación de `kesto-mcp`:** `cargo publish` exige que la versión no exista en crates.io; el chequeo idempotente del workflow evita reintentos rotos en releases posteriores.
- **`cargo publish --dry-run` puede necesitar red/metadatos de crates.io** para verificar ficheros; si en el entorno de dev falla por red, documentarlo en el PR y dejar el dry-run como paso del job (con `--dry-run` no publica nada).
- El panel no debe asumir que `/tokens` existe: en modo `disabled` responde 404 con envoltura; la sección degrada con aviso (tarea Fase A).

## 7. Criterios de aceptación

- [x] Desde Ajustes se puede crear una clave (nombre + scopes + caducidad opcional), copiar su valor y el snippet MCP, **una sola vez**.
- [x] El listado muestra nombre, scopes, creación, caducidad, último uso y estado; revocar pide confirmación y la clave deja de valer en la petición siguiente.
- [x] En modo `disabled`, la sección muestra el aviso y no rompe la página.
- [x] `cargo publish --dry-run -p kesto-mcp` y `cargo publish --dry-run` (raíz) en verde; `.vampus.yml` sincroniza ambas versiones; `release.yml` publica los dos crates de forma idempotente.
- [x] `just check` en verde (Rust) y lint + `tsc --noEmit` + tests del panel en verde.
- [x] `docs/FEATURE-069-claves-api-ui-y-mcp.md` creado; plan renombrado a `PLAN-069-COMPLETED.md`; change OpenSpec archivado.
