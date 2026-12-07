# Spec Delta

## ADDED Requirements

### Requirement: El espacio en S3 de un repositorio se sirve por repositorio como bytes únicos

La API SHALL ofrecer `GET /api/v1/repositories/{id}/space`, que SHALL devolver en la envoltura del §5 el campo `unique_bytes`: los bytes únicos del repositorio pedido, medidos por la capacidad `repository`. La cifra SHALL ser **del repositorio pedido y solo de él** —la métrica es per-repositorio y vale igual con uno o con N endpoints S3—, y NO SHALL acompañarse de la cifra lógica del repositorio: el tamaño lógico por instantánea ya se publica en el listado de snapshots, y la suma lógica es la cifra que esta ruta viene a retirar del panel.

La ruta SHALL colgar de la mitad protegida como el resto de superficie de negocio. Sus rechazos SHALL ser los del resto de rutas que resuelven un repositorio por identificador: `400` con el motivo que **nombra el campo** si el identificador falta o no es un UUID, y `404` si la fila no existe, contestado **antes** de tocar el almacenamiento —un repositorio inventado no cuesta una apertura—. Si el destino no responde, SHALL contestar `502`, como el listado de snapshots.

La lectura SHALL acotar su espera con el mismo tope que el resto de lecturas del destino, de modo que un destino mudo se convierta en `502` en un plazo declarado y no en una petición sin fin. Un destino sin repositorio SHALL contestar `200` con `unique_bytes` en `0`, y la petición NO SHALL inicializar el destino: un `GET` de métrica no crea repositorios por donde pasa.

#### Scenario: El espacio de un repositorio se sirve como bytes únicos

- **GIVEN** un repositorio dado de alta cuyo destino tiene contenido deduplicado
- **WHEN** se pide `GET /api/v1/repositories/{id}/space`
- **THEN** la respuesta SHALL traer `unique_bytes` con los bytes únicos del repositorio en la envoltura del §5
- **AND** la cifra NO SHALL ser la suma del tamaño lógico de sus instantáneas

#### Scenario: Un identificador que no es un UUID contesta 400 nombrando el campo

- **GIVEN** una petición cuyo identificador de repositorio no tiene la forma de un UUID
- **WHEN** se pide la métrica
- **THEN** la respuesta SHALL ser `400` con un motivo que nombra el campo
- **AND** el motivo NO SHALL repetir el valor recibido

#### Scenario: Un repositorio que no existe contesta 404 antes de tocar el almacenamiento

- **GIVEN** un identificador con forma de UUID que no corresponde a ninguna fila
- **WHEN** se pide la métrica
- **THEN** la respuesta SHALL ser `404`
- **AND** NO SHALL abrirse ningún destino

#### Scenario: Un destino que no responde contesta 502 en un plazo acotado

- **GIVEN** un repositorio cuyo destino no contesta
- **WHEN** se pide la métrica
- **THEN** la respuesta SHALL ser `502` dentro del plazo que da el tope del destino
- **AND** NO SHALL quedarse la petición esperando sin fin

#### Scenario: Un destino sin repositorio contesta cero y queda intacto

- **GIVEN** una fila de repositorio cuyo destino no tiene ningún repositorio
- **WHEN** se pide la métrica
- **THEN** la respuesta SHALL ser `200` con `unique_bytes` en `0`
- **AND** el destino NO SHALL inicializarse

#### Scenario: La métrica de cada repositorio no se mezcla con la de los demás

- **GIVEN** dos repositorios, uno con destino que no responde y otro sano
- **WHEN** se pide la métrica de cada uno
- **THEN** el sano SHALL contestar su cifra con `200`
- **AND** el mudo SHALL contestar `502`, sin que el fallo de uno altere la cifra del otro
