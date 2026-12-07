# FEATURE-068 — Espacio en S3: bytes únicos por repositorio

- **Issue:** #270 — la tarjeta «Espacio en S3» sobrestimaba el uso real (~12×: 1,9 GiB mostrados frente a 164 MB en el bucket).
- **Plan:** el change la sigue con su lista de tareas: `openspec/changes/espacio-s3-unicos/tasks.md` (sin `plans/PLAN-NNN` propio).
- **Change OpenSpec:** `openspec/changes/espacio-s3-unicos/`.

## Qué es

La métrica que alimenta la tarjeta «Espacio en S3» del Dashboard: los **bytes únicos** del repositorio, el tamaño **empaquetado** —ya comprimido y cifrado— del contenido deduplicado que las instantáneas del propio repositorio tienen referenciado. Antes la tarjeta sumaba el `bytes` **lógico** de cada instantánea del listado (`total_bytes_processed`): los blobs que la deduplicación guarda una sola vez se contaban enteros en cada copia, y la cifra leía lo contrario de lo que el operador entiende por «cuánto S3 estoy gastando».

La deduplicación de la biblioteca es **per-repositorio** —cada repo empaqueta lo suyo con su passphrase—, así que la cifra es la del repositorio que abre la fila y no se cruza con la de ningún otro, aunque compartan bucket.

## Ficheros implicados

| Fichero | Qué aporta |
|---|---|
| `src/rustic/repositorio.rs` | `bytes_unicos_del_repositorio` (con tope) y `medir_los_bytes`: la lectura que calcula la cifra y sus cuatro desenlaces (`LosBytesUnicosDelDestino`). |
| `src/engine/mod.rs` | `Motor::medir_los_bytes_unicos`: fachada fuera del runtime de Tokio, con el medidor inyectable `MedidorDeEspacio`. |
| `src/api/repositories.rs` | Ruta `GET /api/v1/repositories/{id}/space`, manejador `espacio` y `EspacioDelCable` (el campo del cable). |
| `src/test_support.rs` | `medidor_local`, `sembrar_snapshots_con_contenido`, `estado_de_prueba_con_medidor` y `motor_de_pruebas_con_medidor`. |
| `ui/src/api/repositorios.ts` | `pedirEspacioEnS3`: cliente del endpoint, que consume la envoltura y manda la señal de aborto. |
| `ui/src/hooks/claves.ts` | Clave de consulta propia: `['espacio', repositoryId]`, en su espacio de nombres. |
| `ui/src/hooks/useEspacioEnS3.ts` | El hook cambia de fuente —ya no pide el listado de snapshots— y conserva su máquina (`esMinimo`, `repositoriosCaidos`, `cargando`, `reintentar`). |
| `ui/src/components/TarjetasDeResumen/TarjetasDeResumen.tsx` | La tarjeta pinta la cifra física con el rótulo «Espacio en S3». |

## Cómo funciona

1. **La lectura rustic** (`bytes_unicos_del_repositorio`) pregunta al destino por su configuración **sin inicializarlo** —preguntar por la configuración no crea nada, al contrario que el listado de snapshots—. Sin configuración, el desenlace es `SinRepositorio` y el destino queda intacto.
2. Con configuración, abre con la passphrase de la fila: un fallo que la biblioteca señala como contraseña incorrecta (`is_incorrect_password`, código C002) es `PassphraseNoAbre`; cualquier otro fallo de apertura o de conexión, `DestinoNoAlcanzable`. La lectura corre bajo `con_tope` con `TOPE_DEL_DESTINO`: un destino que acepta y no contesta se abandona en el plazo declarado, no nunca.
3. **La cifra sale del plan de purga calculado sin ejecutar**: `prune_plan(&PruneOptions::default())` y de su `stats.size_sum()` el campo `used` —el contenido **en uso**, no el `remove` que la purga reclamaría—. Es la misma estadística que ya lee la retención, así que no hay lógica duplicada de «qué está en uso»; calcular el plan es una lectura y `aplicar_retención` es quien lo ejecuta, con su propia copia.
4. **La fachada** (`Motor::medir_los_bytes_unicos`) saca el trabajo del runtime de Tokio —la biblioteca construye el suyo y entra en pánico dentro de uno— y traduce: `SinRepositorio → 0`, `BytesUnicos → u64`, y cualquier fallo de la lectura a `ErrorDelMotor::Repositorio`, que el borde contesta `502`. Una passphrase que no abre o un destino mudo son fallos, **no ceros**.
5. **El endpoint** resuelve el UUID y la fila **antes** de tocar el almacenamiento —un identificador sin forma de UUID es un `400` que nombra el campo sin repetir el valor, y una fila que no está es un `404` que no abre destino alguno— y devuelve la envoltura del §5. Cuelga de la mitad protegida como el resto del recurso.

## El campo del cable

`GET /api/v1/repositories/{id}/space` contesta la envoltura del §5 con un único campo en `data`:

```json
{ "status": 200, "message": "espacio del repositorio medido", "data": { "unique_bytes": 171704320 } }
```

`unique_bytes` son los bytes únicos del repositorio, y no acompaña la cifra lógica: la respuesta lleva solo la física (ver la decisión de abajo). Los fallos viajan por la envoltura de error: `400` nombrando `id`, `404` de fila ausente, `502` de destino que no responde, no abre o no se deja leer.

## La decisión lógico/físico, y su porqué

El issue dejaba abierta la pregunta de si el Dashboard debía conservar la cifra lógica junto a la física. **Decisión: solo la física.** No es barato de servir —la suma lógica exigiría además un listado entero por repositorio en cada petición, re-introduciendo servidor adentro el coste que el change retira del panel—; no es gratis de explicar —es el número que causó el incidente, y dos cifras que discrepan ~12× con etiquetas es una segunda unidad que mantener y probar—; ya está servido donde pertenece —el tamaño lógico por instantánea lo publica el explorador—; y es reversible por el camino barato: añadir `logical_bytes` después sería un cambio aditivo en la misma respuesta.

## Comportamiento de la tarjeta

- **Cero para un repo sin copias**: un repositorio recién dado de alta, con destino sin repositorio todavía, muestra `0` —la lectura contesta `200` con `unique_bytes: 0` sin inicializar el bucket— en vez de convertirse en «repositorio caído» por arte de una petición de lectura.
- **`esMinimo` solo con repositorio caído**: la métrica no pagina y no hay recorte que declarar, así que el rótulo «al menos» aparece únicamente cuando algún repositorio no respondió; el aviso lo nombra y `reintentar` invalida por prefijo de repositorio. Con todos sanos, cifra sin «al menos» y sin aviso.

## Configuración y despliegue

No hay variables nuevas: el tope es el `TOPE_DEL_DESTINO` que ya acota el resto de lecturas del destino. El despliegue es el orden habitual —backend primero con la ruta nueva (compatible: nada la consume hasta que el panel la pide), panel después— y el retroceso es revertir el change: la tarjeta vuelve a la suma del listado, que no se ha tocado.

## Verificación

- `just check` en verde: binario principal **998 pruebas**, 0 fallos, 48 ignoradas.
- `rustic::repositorio` llega a **55** pruebas —siete propias de la métrica, dos de ellas del cierre de auditoría (passphrase que no abre; mismo bucket sin deduplicación entre filas)—; `api::repositories` a **53** (seis de la ruta); dos de fachada en `engine`.
- Panel: `pnpm run lint`, `npx tsc --noEmit` y `pnpm test` en verde (`just check-all` los repite).
