# ui Specification (delta)

## MODIFIED Requirements

### Requirement: Ajustes describe el despliegue y gestiona las fuentes y los destinos

La pantalla de Ajustes SHALL mostrar la versión del backend —la que publica `GET /api/v1/auth/session` en `data.version`, canal autenticado— y el modo de autenticación derivado de la sesión, sin pedir ni mostrar ningún secreto. La versión NO SHALL tomarse de `GET /api/v1/health`, que NO SHALL publicar `version` ni `auth_mode` (SEC-21). SHALL permitir gestionar los targets y los repositorios con las rutas existentes —listar, crear, editar y borrar—, y en esos formularios `db_password`, `secret_access_key` y `passphrase` SHALL escribirse con `Input.Password`, NO SHALL prerrellenarse y, al editar, dejarlas vacías SHALL conservar la credencial. La pantalla SHALL mostrar para cada fila si la credencial está configurada, a partir de los booleanos `has_*`, y NO SHALL publicar el valor.

#### Scenario: La salud describe el despliegue sin secretos

- **GIVEN** un panel conectado
- **WHEN** se abre Ajustes
- **THEN** la respuesta de `GET /api/v1/health` NO SHALL contener `version` ni `auth_mode` (SEC-21)
- **AND** el cuerpo de la respuesta NO SHALL contener ningún secreto

#### Scenario: La versión llega por la sesión autenticada

- **GIVEN** un panel conectado con sesión válida
- **WHEN** se abre Ajustes
- **THEN** SHALL mostrarse la `version` que trae la respuesta de `GET /api/v1/auth/session`
- **AND** NO SHALL pedirse la versión a `GET /api/v1/health`

#### Scenario: Una credencial configurada se anuncia sin revelarse

- **GIVEN** un repositorio con `has_passphrase: true`
- **WHEN** se pinta su fila
- **THEN** SHALL indicarse que la passphrase está configurada
- **AND** NO SHALL mostrarse su valor

#### Scenario: Editar sin escribir la credencial la conserva

- **GIVEN** un repositorio con passphrase guardada
- **WHEN** se edita el repositorio dejando el campo vacío
- **THEN** el cuerpo enviado NO SHALL incluir `passphrase`
- **AND** la credencial guardada SHALL seguir configurada
