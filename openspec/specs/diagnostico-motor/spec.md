# diagnostico-motor Specification

## Purpose
TBD - created by archiving change diagnostico-motor-e2e. Update Purpose after archive.

## Requirements

### Requirement: El motor recibe la imagen auxiliar SQLite del entorno del test
El arnés E2E SHALL reenviar `KESTO_SQLITE_IMAGE` al proceso `kesto-motor` que lanza, de modo que el proceso privilegiado pueda validar la imagen en tiempo de operación. Si la variable falta o viene vacía en el entorno del test, la batería SHALL fallar al arrancar con un motivo que nombra la variable.

#### Scenario: E2E SQLite con la variable presente
- **WHEN** la batería corre con `KESTO_SQLITE_IMAGE` definida en su entorno
- **THEN** el proceso `kesto-motor` la recibe y el escenario `copia_y_restauracion_de_sqlite_conserva_la_base` termina en `success`

#### Scenario: E2E SQLite con la variable ausente
- **WHEN** la batería corre sin `KESTO_SQLITE_IMAGE`
- **THEN** falla al arrancar con un mensaje que nombra `KESTO_SQLITE_IMAGE` y no lanza ningún contenedor

### Requirement: fallo_de_docker no enmascara causas conocidas
`fallo_de_docker` SHALL mapear `crate::docker::Error::ImagenSqliteNoConfigurada` a un fallo del contrato con un mensaje fijo que nombra la variable `KESTO_SQLITE_IMAGE`, sin interpolar la causa subyacente. El mensaje SHALL cumplir el contrato de no filtración: ni ruta de socket, ni credenciales, ni texto del error subyacente.

#### Scenario: Imagen no configurada
- **WHEN** una operación sqlite se ejecuta sin `KESTO_SQLITE_IMAGE` en el entorno del motor
- **THEN** la respuesta IPC informa que falta la variable `KESTO_SQLITE_IMAGE`
- **AND** el mensaje no contiene la ruta del socket ni credenciales

#### Scenario: Contrato de no filtración intacto
- **WHEN** `fallo_de_docker` traduce cualquier variante de `crate::docker::Error`
- **THEN** el mensaje publicado nunca reenvía la ruta del socket ni fragmentos de URL con credenciales

### Requirement: El catch-all registra la causa real
Cuando un error del transporte cae en la rama genérica de `fallo_de_docker`, el motor SHALL registrar con `tracing::error!` la variante y la causa del error en su propio registro. El registro SHALL happened solo dentro del proceso motor: el mensaje del canal IPC hacia la API no cambia.

#### Scenario: Causa visible en el registro del motor
- **WHEN** un error no mapeado atraviesa el catch-all de `fallo_de_docker`
- **THEN** el registro del motor (capturado por el arnés) contiene la variante y la causa
- **AND** la respuesta IPC sigue llevando el mensaje fijo genérico
