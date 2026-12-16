# FEATURE-070 — sqlite-contenedor-auxiliar
## Qué es
Esta feature resuelve el issue #284, permitiendo que Kesto realice operaciones de backup y restauración de bases de datos SQLite en targets que no tienen el binario `sqlite3` ni el utilitario `readlink` en su imagen destino. Esto se logra mediante un **contenedor auxiliar efímero** ejecutado desde la imagen propia de Kesto (`KESTO_SQLITE_IMAGE`). El auxiliar monta únicamente el **montaje implicado** (el prefijo más largo que contiene la ruta de la base de datos, con frontera `/`), operando en modo `ro` para backup y `ro/rw` para restauración. Las operaciones (volcado y restauración) se realizan mediante `sqlite3` y `readlink` dentro del auxiliar, manteniendo el **streaming sin ficheros temporales** y garantizando la **limpieza** del auxiliar en todos los caminos.

## Variables/Config
- **`KESTO_SQLITE_IMAGE`**: Variable de entorno leída por el motor solo al operar SQLite. Su ausencia o valor vacío resulta en un **error de arranque** claro que nombra la variable. La imagen debe contener `sqlite3` y `readlink`; la imagen base de Kesto ya incluye estos binarios.

## Cómo habilitar/desplegar
1. Asegurar que la imagen de Kesto (`KESTO_SQLITE_IMAGE`) esté disponible y contenga `sqlite3` y `readlink`.
2. Configurar la variable `KESTO_SQLITE_IMAGE` en el entorno de Kesto.

## Decisiones clave
- **Montaje**: No hay fallback a una capa escribible sin un montaje explícito; la frontera de la ruta es estricta.
- **IPC**: La comunicación entre el motor y el auxiliar es derivada por el motor, sin configuración arbitraria externa.
- **Canonicidad**: La comprobación de la forma canónica de la ruta (`readlink -f`) se realiza **antes** de cualquier operación de volcado o borrado, garantizando que solo se operen sobre rutas válidas dentro del montaje implicado.

## Limitaciones y Follow-ups
- **WAL**: El happy-path E2E con WAL en Podman está pendiente de un smoke manual completo.
- **Targets**: Targets sin montajes implicados no son soportados por diseño; el sistema emite un error claro en lugar de intentar operar en la capa escribible.
- **Tests**: Los tests existentes han sido adaptados para pasar en Podman, pero esto es una adaptación de test, no una prueba de corrección de negocio.

## Related
[[PLAN-070]]
[[FEATURE-003 — db-schema]]