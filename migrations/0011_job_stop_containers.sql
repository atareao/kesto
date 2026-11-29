-- Lista de contenedores que se paran alrededor de la copia de cada tarea.
--
-- El valor es un array JSON de nombres, no una cadena separada por comas: así la
-- columna admite la lista vacía como estado normal y `CHECK(json_valid(...))`
-- rechaza un valor que la capa de acceso no sabría descodificar. La columna va
-- al final, donde la deja `ALTER TABLE ... ADD COLUMN`, sin reconstruir la tabla.

ALTER TABLE backup_jobs
    ADD COLUMN stop_containers TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(stop_containers));
