# api Specification

## Purpose
TBD - created by archiving change dedup-manifest. Update Purpose after archive.

## Requirements

### Requirement: El listado de snapshots publica el manifest de cambios

`GET /api/v1/snapshots` DEBE incluir en cada elemento un campo
`change_manifest: Option<String>` con el hash del manifest de cambios de esa snapshot,
sin el prefijo `kesto.change_manifest=`. El valor DEBE extraerse del tag
`kesto.change_manifest=<hash>` de la snapshot y DEBE ser `null` cuando la snapshot no
lo lleve —incluidas las anteriores a esta feature y las escritas por otras herramientas—.

El campo existente `label` NO DEBE cambiar de significado: sigue siendo el identificador
de la tarea. Por tanto el manifest DEBE almacenarse en `SnapshotFile.tags` y NO en
`SnapshotFile.label`.

#### Scenario: Snapshot con manifest

- **GIVEN** una snapshot con el tag `kesto.change_manifest=abc123def456`
- **WHEN** un cliente consulta `GET /api/v1/snapshots`
- **THEN** el elemento correspondiente devuelve `change_manifest: "abc123def456"`
- **AND** `label` sigue siendo el identificador de la tarea, sin cambios

#### Scenario: Snapshot sin manifest

- **GIVEN** una snapshot sin el tag `kesto.change_manifest`
- **WHEN** un cliente consulta `GET /api/v1/snapshots`
- **THEN** `change_manifest` es `null`
- **AND** el panel puede mostrar «—» sin inventar un valor

### Requirement: Los listados de recursos devuelven una envoltura paginada común

`GET /api/v1/targets`, `GET /api/v1/repositories`, `GET /api/v1/jobs` y `GET /api/v1/tokens` SHALL devolver, dentro de la envoltura, un objeto paginado común con `items`, `total`, `limit`, `offset` y `next_page`.

`limit` SHALL tener `50` por defecto y un tope de `200`, y `offset` SHALL tener `0` por defecto. Un `limit` fuera de `1..=200` —cero, negativo, por encima del tope o no numérico— y un `offset` negativo o no numérico SHALL contestar `400` con la envoltura de error, nombrando el campo, sin recortar el valor en silencio. Los parámetros de consulta desconocidos SHALL ignorarse sin error.

`total` SHALL contar todas las filas reales de la colección, no solo las de la página, y NO SHALL verse afectado por `limit` ni por `offset`. `limit` y `offset` SHALL reflejar los valores efectivos aplicados, después del saneo y de los defectos. Una página más allá del total SHALL contestar `200` con `items` vacío, no `404`. `next_page` SHALL ser la página siguiente mientras queden filas y `null` en la última.

La estructura SHALL ser idéntica en los cuatro endpoints —mismas claves, mismo orden y mismos tipos—, y los secretos de `repositories` y `tokens` SHALL seguir cifrados o ausentes como antes: la paginación no cambia el esquema de cada elemento. `executions` y `restorations`, ya paginados, conservan su envoltura propia.

#### Scenario: Primera página sin parámetros
- **GIVEN** una colección con `N ≥ 1` filas
- **WHEN** se pide el listado sin consulta
- **THEN** SHALL contestar `200` con la envoltura paginada
- **AND** `limit` SHALL ser `50` y `offset` SHALL ser `0`
- **AND** `items` SHALL traer `min(50, N)` elementos
- **AND** `total` SHALL ser `N`

#### Scenario: Página explícita válida
- **GIVEN** una colección con `137` filas
- **WHEN** se pide `?limit=20&offset=40`
- **THEN** `limit` SHALL ser `20` y `offset` SHALL ser `40`
- **AND** `items` SHALL traer las filas 41 a 60
- **AND** `total` SHALL ser `137`

#### Scenario: Última página parcial
- **GIVEN** una colección con `137` filas
- **WHEN** se pide `?limit=50&offset=100`
- **THEN** `items` SHALL traer `37` elementos, las filas 101 a 137
- **AND** `next_page` SHALL ser `null`

#### Scenario: Offset más allá del total
- **GIVEN** una colección con `137` filas
- **WHEN** se pide `?offset=200`
- **THEN** SHALL contestar `200` con `items` vacío
- **AND** `total` SHALL ser `137`
- **AND** `limit` y `offset` SHALL reflejar los valores pedidos

#### Scenario: Colección vacía
- **GIVEN** una colección sin filas
- **WHEN** se pide cualquier página válida
- **THEN** SHALL contestar `200` con `items` vacío y `total` `0`

#### Scenario: Un limit fuera de rango o no numérico contesta 400
- **GIVEN** cualquier colección
- **WHEN** se pide con `limit=500`, `limit=0`, `limit=-10` y `limit=abc`
- **THEN** cada llamada SHALL contestar `400` con la envoltura
- **AND** el mensaje SHALL nombrar el campo `limit` y, cuando proceda, su rango `1..=200`

#### Scenario: Un offset negativo o no numérico contesta 400
- **GIVEN** cualquier colección
- **WHEN** se pide con `offset=-5` y con `offset=xyz`
- **THEN** cada llamada SHALL contestar `400` con la envoltura
- **AND** el mensaje SHALL nombrar el campo `offset`

#### Scenario: Los parámetros de consulta extra se ignoran
- **GIVEN** cualquier colección
- **WHEN** se pide `GET /api/v1/targets?limit=10&foo=bar`
- **THEN** SHALL contestar `200` con la paginación correcta
- **AND** `foo` NO SHALL producir un error

#### Scenario: Los cuatro listados comparten la misma estructura
- **GIVEN** los cuatro endpoints paginados
- **WHEN** se piden con los mismos `limit` y `offset`
- **THEN** la estructura de la envoltura SHALL ser idéntica en los cuatro
- **AND** NO SHALL diferir en claves, orden ni tipos
