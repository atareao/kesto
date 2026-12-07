# Spec Delta

## ADDED Requirements

### Requirement: Los bytes únicos del repositorio se miden con una lectura que no inicializa el destino

La capacidad `repository` SHALL ofrecer una lectura de los **bytes únicos** del repositorio: el tamaño, en bytes, del contenido deduplicado que las instantáneas **del propio repositorio** tienen referenciado. La cifra SHALL computarse con la misma estadística del plan de purga que ya usa la retención —la de tamaños por tipo de blob del plan calculado con las opciones por defecto— y el plan NO SHALL ejecutarse: calcularlo es una lectura, y calcularlo NO SHALL escribir nada en el destino.

La deduplicación es **per-repositorio** y la métrica NO SHALL cruzar repositorios: dos repositorios que compartan bucket —o incluso credenciales— NO SHALL repartirse ni compensarse blobs entre sí, porque cada uno tiene su propia passphrase y su propio packing. La métrica SHALL ser correcta con uno o con N endpoints S3.

La lectura SHALL seguir la misma regla que la comprobación de salud: NO SHALL crear ni inicializar el repositorio. Un destino sin repositorio SHALL contestar que no hay repositorio —el destino queda intacto—, y quien consuma la métrica SHALL tratar ese desenlace como **cero bytes únicos**, no como un fallo. Un destino que no responde o una passphrase que no abre SHALL seguir siendo fallos de la lectura, no ceros: sustituirlos por un cero sería enseñar una cifra inventada donde hay un problema.

#### Scenario: La métrica cuenta el contenido deduplicado del propio repositorio

- **GIVEN** un repositorio con varias instantáneas que comparten contenido deduplicado
- **WHEN** se mide sus bytes únicos
- **THEN** la cifra SHALL ser la del contenido referenciado por sus instantáneas —los blobs en uso, medidos como los mide el plan de purga—
- **AND** NO SHALL ser la suma del tamaño lógico de cada instantánea

#### Scenario: Calcular la métrica no escribe en el destino

- **GIVEN** un repositorio cuyo destino se pone en solo lectura
- **WHEN** se mide sus bytes únicos
- **THEN** la lectura SHALL terminar con una cifra y sin escribir nada en el destino

#### Scenario: Un destino sin repositorio no se inicializa y vale cero

- **GIVEN** una fila de repositorio cuyo destino no tiene ningún repositorio
- **WHEN** se mide sus bytes únicos
- **THEN** el destino NO SHALL inicializarse
- **AND** la lectura SHALL contestar que no hay repositorio, desenlace que el consumidor SHALL tratar como cero bytes únicos

#### Scenario: Un destino que no responde no se convierte en cero

- **GIVEN** un repositorio cuyo destino no contesta
- **WHEN** se mide sus bytes únicos
- **THEN** la lectura SHALL fallar con su error de destino inalcanzable
- **AND** NO SHALL contestarse una cifra

#### Scenario: Dos repositorios en el mismo bucket no se deduplican entre sí

- **GIVEN** dos repositorios que apuntan al mismo bucket, cada uno con su passphrase y su packing
- **WHEN** se mide los bytes únicos de cada uno
- **THEN** cada cifra SHALL cubrir solo el contenido referenciado por las instantáneas de su propio repositorio
- **AND** ninguna SHALL rebajar ni repartir su cifra por lo que guarda el otro
