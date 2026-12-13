# TDD Tasks Checklist
# Tareas sin marcar: pendientes de implementación y verificación.

## Fase A — Frontend de claves API (TDD, @frontend-dev)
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

## Fase B — Publicar `kesto-mcp` en crates.io (@backend-dev)
- [x] **`kesto-mcp/Cargo.toml`**: quitar `publish = false`; `version` sincronizada con la raíz (hoy `0.25.0` según `.vampus.yml`): dejarla en `0.25.0` para que la próxima release publique `kesto-mcp 0.25.0` (o el bump que toque). Añadir `repository = "https://github.com/atareao/kesto"` y `readme = "README.md"`; mantener `description` y `license`. Verificar con `cargo publish --dry-run -p kesto-mcp` que no faltan ficheros del paquete.
- [x] **`kesto-mcp/README.md`** (nuevo): qué es, instalación (`cargo install kesto-mcp`), configuración para clientes MCP (ejemplo opencode con `command: ["kesto-mcp"]` y `environment` con `KESTO_URL`/`KESTO_API_TOKEN`), transporte HTTP (`--transport http`, `--bind`, `KESTO_MCP_ALLOWED_HOSTS`), y enlace a `docs/FEATURE-030-mcp.md`.
- [x] **`.vampus.yml`**: añadir entrada en `replaces` para `kesto-mcp/Cargo.toml` con el mismo patrón `^version\s*=\s*"{{current_version}}"$`.
- [x] **`release-prepare.yml`**: incluir `kesto-mcp/Cargo.toml` en el `git add` del commit de release.
- [x] **`release.yml`, job publish**: tras publicar `kesto`, publicar también `kesto-mcp` con el mismo patrón idempotente (chequeo API crates.io). Usar `cargo publish -p kesto-mcp`.

## Fase C — Docs y cierre
- [x] `docs/FEATURE-069-claves-api-ui-y-mcp.md`: qué es, ficheros implicados, cómo funciona (flujo alta → copiar token/snippet → conectar MCP; revocación; modo disabled), variables/config (`KESTO_URL`, `KESTO_API_TOKEN`), publicación en crates.io (vampus + release.yml), decisiones y follow-ups.
- [x] Auditoría: `@react-reviewer` sobre el frontend; verificación de dry-run y de que `just check-all` sigue en verde.