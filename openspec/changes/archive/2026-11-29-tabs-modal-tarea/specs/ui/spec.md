# Delta de ui — pestañas en el formulario de tarea

## ADDED Requirements

### Requirement: El formulario de tarea se organiza en tres pestañas

El formulario de alta y edición de tarea SHALL mostrar siempre `name` y `enabled` fuera de las pestañas, y SHALL agrupar el resto de campos en exactamente tres pestañas: «Información general» con `target_id`, `repository_id` y `stop_containers`; «Cron» con `cron_expression`; y «Persistencia» con `keep_daily`, `keep_weekly` y `keep_monthly`. Un único `Form` SHALL contener las tres pestañas, de modo que cambiar de pestaña NO SHALL descartar valores introducidos ni errores ya mostrados. La pestaña activa por defecto SHALL ser «Información general» y el pie del modal con Guardar y Cancelar SHALL permanecer visible.

#### Scenario: Los campos siguen accesibles y conservan su valor
- **GIVEN** el modal de alta de tarea con la pestaña «Información general» activa
- **WHEN** se rellena el nombre, se cambia a «Cron», se edita la expresión y se vuelve a «Información general»
- **THEN** todos los valores SHALL conservarse
- **AND** al guardar SHALL enviarse el mismo payload que con el formulario de una sola columna

#### Scenario: Un error de validación en una pestaña oculta se muestra al guardar
- **GIVEN** una tarea con `keep_daily=0`, `keep_weekly=0` y `keep_monthly=0` y la pestaña «Información general» activa
- **WHEN** se pulsa Guardar
- **THEN** la pestaña «Persistencia» SHALL activarse
- **AND** el error SHALL mostrarse asociado a `keep_daily`

#### Scenario: Un error del API en contenedores se muestra en su pestaña
- **GIVEN** una respuesta `400` o `503` del API que nombra `stop_containers`
- **WHEN** se guarda la tarea desde la pestaña «Cron»
- **THEN** la pestaña «Información general» SHALL activarse
- **AND** el error SHALL mostrarse asociado a `stop_containers` sin perder los demás cambios

#### Scenario: Las pestañas se pueden recorrer con el teclado
- **GIVEN** el modal abierto con el foco en la lista de pestañas
- **WHEN** se usan las teclas de flecha izquierda y derecha
- **THEN** el foco SHALL moverse entre las tres pestañas
- **AND** cada pestaña SHALL poder abrirse con Enter o Espacio
