# Proposal

## Why

La tarjeta «Espacio en S3» del Dashboard suma los `bytes` —tamaño **lógico**— de todas las instantáneas de todos los repositorios: los blobs deduplicados que comparten varias copias se guardan una vez en S3 pero se cuentan enteros en cada snapshot, y la cifra sobrestima el uso real (~12× medidos: 1,9 GiB mostrados frente a 164 MB reales en el bucket, #270). El operador lee esa tarjeta como «cuánto S3 estoy gastando», y la cifra actual le dice lo contrario de la verdad.

## What Changes

- Nueva métrica **per-repositorio** de **bytes únicos**: el tamaño del contenido deduplicado que las instantáneas del propio repositorio tienen referenciado, medida con la misma estadística del plan de purga que ya usa la retención (`size_sum`, en `src/rustic/retencion.rs`). El plan se calcula y se lee, pero NO se ejecuta: es una lectura.
- La lectura de la métrica **no inicializa** el destino: un repositorio todavía no creado en el bucket vale cero, y el `GET` no deja repositorios nuevos por donde pasa —la misma regla que la comprobación de salud, no la del listado de snapshots—.
- Nuevo endpoint `GET /api/v1/repositories/{id}/space` que publica la cifra en la envoltura del §5, con los rechazos del resto de rutas que resuelven un repositorio (`400` que nombra el campo, `404` antes de tocar el almacenamiento) y `502` si el destino no responde.
- El hook `useEspacioEnS3` cambia de fuente —deja de pedir el listado de instantáneas para sumarlo en el cliente y consume la métrica por repositorio— conservando todo su mecanismo: `esMinimo`, `repositoriosCaidos`, `cargando`, `reintentar`, la clave de caché por `repositorio.id` y el reintento acotado. Como la métrica no pagina, el «mínimo» pasa a declararse solo cuando un repositorio no responde.
- La tarjeta «Espacio en S3» muestra los **bytes únicos**. La cifra lógica se retira del Dashboard: el tamaño lógico por instantánea sigue visible en el explorador de snapshots, que es donde pertenece la pregunta «cuánto dato protejo».
- La deduplicación es **per-repositorio, nunca entre repositorios**: la métrica es correcta con uno o con N endpoints S3, y un destino caído no contamina la cifra de los demás.

## Capabilities

### New Capabilities

*(ninguna: la métrica y la ruta viven en capacidades que ya existen)*

### Modified Capabilities

- `repository`: nueva lectura sobre el repositorio de copias — los bytes únicos, con la estadística del plan de purga, sin inicializar el destino — junto a la comprobación de salud que ya exige ser una lectura sin crear nada.
- `api-resources`: nueva ruta de métrica en el recurso de repositorios (`GET /api/v1/repositories/{id}/space`), con su campo del cable (`unique_bytes`) y su contrato de rechazos.
- `ui`: el Dashboard cambia la fuente de la tarjeta «Espacio en S3» de la suma lógica de instantáneas a los bytes únicos por repositorio, conservando el mecanismo de mínimo, aviso de caídos y reintentar.

## Impact

- **Backend**: `src/rustic/repositorio.rs` (nueva lectura de métrica, junto a la de salud), `src/engine/mod.rs` (fachada del motor: abrir sin inicializar y calcular bajo `con_tope`, fuera del runtime de Tokio), `src/api/repositories.rs` (ruta y manejador con la envoltura del §5).
- **Frontend**: `ui/src/api/repositorios.ts` (cliente del endpoint nuevo), `ui/src/hooks/claves.ts` + `ui/src/hooks/useEspacioEnS3.ts` (nueva fuente, misma máquina de estados), `ui/src/components/TarjetasDeResumen/TarjetasDeResumen.tsx` (cifra y rótulos).
- **API**: un `GET` nuevo en la mitad protegida. Sin cambios en rutas existentes, sin migraciones de base y sin eventos SSE nuevos.
- **Coste**: la estadística del plan de purga es la lectura más cara del destino —recorre el índice, las instantáneas y sus árboles para marcar el contenido usado—; corre acotada por el mismo tope (`TOPE_DEL_DESTINO`) que el resto de lecturas y la pide solo el Dashboard, por repositorio, al cargar o al reintentar.
- **Compatibilidad**: el número del Dashboard cambia de significado (lógico → físico); no hay contrato público que dependa de la suma anterior y el punto de corte es el despliegue.
