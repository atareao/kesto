# Intención
Habilitar el respaldo (backup) y la restauración de targets SQLite en cualquier imagen de aplicación destino, incluso si no contienen `sqlite3` o `readlink`, utilizando un contenedor auxiliar efímero creado desde la imagen propia de Kesto.

# Alcance
- Backup y restauración de targets SQLite vía contenedor auxiliar efímero.
- Resolución del montaje implicado: inspeccionar el contenedor destino y elegir el punto de montaje más largo que sea prefijo de `db_path` (el montaje "implicado").
- La comprobación de forma canónica (`readlink -f`) se realiza dentro del auxiliar sobre el mismo montaje.

# Fuera de Alcance
- Soporte para MariaDB/PostgreSQL (siguen por exec en destino).
- Copia de ficheros `.db` por bytes o `.backup` a fichero temporal (prohibido por el §4: streaming sin temporales).
- Cambios en el esquema SSE ni en los endpoints `/api/v1/*`.

# Impacto
- `src/docker/cliente.rs`: Implementación de inspección de mounts, creación/borrado del auxiliar.
- `src/engine/extraccion.rs`: Rama SQLite que usa el auxiliar (volcado `sqlite3 -readonly .dump` dentro del auxiliar).
- `src/engine/restauracion.rs`: Rama SQLite que usa el auxiliar (retirada + `sqlite3 -safe` dentro del auxiliar).
- `src/ipc/mensaje.rs`: Extensión del flujo `Ruta::PorContenedor` para transportar el descriptor del auxiliar (imagen, montaje, modo ro/rw).
- `docs/ENTORNO.md`: Adición de la variable `KESTO_SQLITE_IMAGE`.

# Riesgos (resueltos por el usuario, 2026-12-15 — ver `specs/sqlite-auxiliar/spec.md`)
1. Semántica de la comprobación canónica: Si el symlink está por encima del montaje implicado, se considera fuera de la frontera declarada por el operador. `readlink -f` se ejecuta **dentro del auxiliar** sobre el montaje implicado y la comparación es exacta como hoy.
2. Frontera de copia: el auxiliar **lleva** la etiqueta `ETIQUETA_DE_FUENTE_DE_COPIA=VALOR_DE_FUENTE_DE_COPIA` al crearlo (no se debilita la frontera; Kesto lo crea y controla), más la propia `kesto.auxiliar=sqlite`.
3. Nomenclatura de la env: `KESTO_SQLITE_IMAGE` se exige **solo al ejecutar** una operación `sqlite` (no al arranque); ausente o vacía ⇒ error que nombra la variable.

# Escenarios (Given / When / Then)
- **Backup (WAL activo):** GIVEN un target SQLite con WAL activo, WHEN se ejecuta el backup vía auxiliar, THEN se obtiene un volcado consistente (`sqlite3 -readonly .dump`) y el auxiliar se limpia.
- **Restauración:** GIVEN un target SQLite con volcado, WHEN se ejecuta la restauración vía auxiliar, THEN se realiza la retirada (`rm -f db,-wal,-shm`) y reimportación (`sqlite3 -safe`) y el auxiliar se limpia.
- **Frontera de montaje:** GIVEN un `db_path`, WHEN se resuelve el montaje implicado, THEN se usa el prefijo de montaje más largo que contenga `db_path`. Si no hay coincidencia, THEN se produce un error antes de ejecutar cualquier operación.
- **Canonicidad:** GIVEN un `db_path`, WHEN se comprueba la canonicidad (`readlink -f`) dentro del auxiliar, THEN si no es canónico, THEN se produce un error sin volcar (backup) ni borrar (restauración).
- **Limpieza:** GIVEN una operación de backup/restauración, WHEN esta termina (éxito o error), THEN el contenedor auxiliar es borrado.