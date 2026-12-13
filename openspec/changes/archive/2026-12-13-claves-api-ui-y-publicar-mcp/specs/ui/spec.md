## ADDED Requirements
### Requirement: Ajustes gestiona las claves API
La sección "Claves API" SHALL implementarse en Ajustes (ui/src/pages/ajustes.tsx) sin requerir una nueva ruta. El listado de claves SHALL obtenerse mediante GET /api/v1/tokens, mostrando nombre, scopes, fecha de creación, caducidad, último uso y estado (vigente, revocada, caducada), pero NUNCA el valor en claro. La alta de claves SHALL realizarse mediante POST, requiriendo nombre obligatorio y scopes $\ge 1$ (read/run), con caducidad opcional en formato RFC 3339. La revocación SHALL gestionarse con DELETE /{id} y requiere confirmación. El valor en claro SOLO se mostrará en el modal de éxito, junto al snippet MCP (KESTO_URL+KESTO_API_TOKEN), sin persistir en localStorage ni caché y descartándose al cerrar. En modo disabled (sin sesión OIDC), SHALL mostrarse un aviso informativo en lugar de un error crudo.

#### Scenario: Gestión visible y segura con sesión OIDC
GIVEN una sesión OIDC activa
WHEN se accede a la sección Claves API
THEN el listado muestra todos los detalles excepto el valor en claro

#### Scenario: Alta feliz muestra token+snippet una vez
GIVEN se está en la página de alta de claves
WHEN se envía un formulario con datos válidos
THEN el modal de éxito muestra el token y el snippet MCP una única vez y no persiste en localStorage ni caché

#### Scenario: Alta sin nombre o sin scopes
GIVEN se está en la página de alta de claves
WHEN se intenta enviar el formulario sin nombre o con scopes menores a 1
THEN la petición POST no se envía y se muestra un error de formulario

#### Scenario: Revocación con confirmación
GIVEN una clave está en estado vigente
WHEN se solicita la revocación de la clave con confirmación
THEN la clave es retirada del listado de claves vigentes

#### Scenario: Modo disabled informa sin romper la página
GIVEN no hay sesión OIDC activa (modo disabled)
WHEN se accede a la sección Claves API
THEN se muestra un aviso informativo sin generar un error crudo