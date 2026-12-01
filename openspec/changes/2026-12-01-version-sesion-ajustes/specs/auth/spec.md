# auth Specification (delta)

## MODIFIED Requirements

### Requirement: `GET /api/v1/auth/session` contesta quién es el usuario

`GET /api/v1/auth/session` SHALL exigir sesión y SHALL contestar la envoltura con la identidad de la sesión —su `sub` y su `email`—, sin devolver el JWT. La envoltura SHALL incluir además la **versión del backend** en `data.version` —el literal de `CARGO_PKG_VERSION`—: es el canal autenticado por el que el panel conoce la versión del despliegue desde que SEC-21 la retiró de `GET /api/v1/health`, y NO SHALL existir ningún endpoint público que la publique.

Sin cookie válida, el `401` del *gate* **es** la respuesta a «¿hay sesión?»: NO SHALL añadirse un `200` con un booleano, ni un endpoint aparte que diga si la autenticación está encendida —el modo NO se publica como metadato; se comprueba por comportamiento: `401` en OIDC frente a `404` en `Disabled`—.

#### Scenario: Con sesión se contesta la identidad

- **GIVEN** una cookie de sesión válida
- **WHEN** se pide `GET /api/v1/auth/session`
- **THEN** SHALL contestar `200` con la envoltura
- **AND** el cuerpo SHALL traer el `sub` y el `email` de la sesión
- **AND** el cuerpo SHALL traer en `data.version` la versión del binario (`CARGO_PKG_VERSION`)

#### Scenario: Sin sesión, el 401 es la respuesta

- **WHEN** se pide `GET /api/v1/auth/session` sin cookie
- **THEN** SHALL contestar `401` con la envoltura
- **AND** `data` NO SHALL contener `version`
