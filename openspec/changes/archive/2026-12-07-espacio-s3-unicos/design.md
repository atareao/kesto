# Design

## Context

La tarjeta «Espacio en S3» vive en `ui/src/hooks/useEspacioEnS3.ts` + `ui/src/components/TarjetasDeResumen/TarjetasDeResumen.tsx` y hoy se alimenta del **listado de snapshots** (`GET /api/v1/snapshots?repository_id=…&limit=200`): el hook pide una página por repositorio con `useQueries`, suma los `bytes` de cada instantánea y declara `esMinimo` cuando un listado viene recortado (`truncated`) o cuando un repositorio no responde. Ese `bytes` es el tamaño **lógico** de la copia (`total_bytes_processed` del resumen), no el espacio físico: la deduplicación guarda los blobs compartidos una vez y la suma los cuenta enteros en cada snapshot (#270).

La estadística que sí mide contenido deduplicado ya está en la casa: el plan de purga que la retención calcula antes de ejecutar (`src/rustic/retencion.rs`) lee `plan.stats.size_sum()`, la suma por tipo de blob de `PruneStats`. El cálculo del plan está medido como una lectura que **no escribe** en el destino (prueba `el_plan_de_purga_se_calcula_sin_escribir_en_el_destino`) y funciona sobre el repositorio en el estado que Kesto mantiene —`Repository<IndexedIdsStatus>`—, que es el mismo que la biblioteca acepta para purgar.

Las lecturas del destino no se llaman desde la capa HTTP: la biblioteca construye su propio runtime y llamarla desde dentro del de Tokio entra en pánico (medido). Todo pasa por la fachada del motor, que saca el trabajo del runtime y lo acota con `TOPE_DEL_DESTINO` (10 s) — así lo hacen `Motor::listar_snapshots` y `Motor::tiene_la_instantanea`. Para «no inicializar el destino» ya existe la otra regla: la comprobación de salud usa la primitiva de solo lectura (`LoQueContestaElDestino`, con el desenlace `SinRepositorio`) y no crea nada.

## Goals / Non-Goals

**Goals:**

- Que la tarjeta muestre los bytes únicos **del repositorio**, con la estadística del plan de purga, en un `GET` per-repositorio de la envoltura del §5.
- Conservar intacta la máquina del hook: `esMinimo`, `repositoriosCaidos` (nombrando), `cargando`, `reintentar`, clave de caché por `repositorio.id` y `retry` acotado.
- Responder la decisión que el issue deja abierta: conservar o retirar la cifra lógica del Dashboard.
- No tocar el esquema de la base, ni rutas existentes, ni eventos SSE.

**Non-Goals:**

- Métrica global entre repositorios ni cualquier forma de deduplicación cruzada: cada repo tiene su passphrase y su packing, y la cifra no se comparte.
- Medir el bucket «con `du`» (paquetes, cabeceras, ficheros de índice): la métrica viene de la biblioteca, no del sistema de ficheros del destino.
- Cambiar el listado de snapshots ni lo que el explorador publica (su `bytes` por instantánea sigue siendo el tamaño lógico, que allí es el dato útil).
- Cuotas, alertas por consumo o histórico de la métrica.

## Decisions

### 1. La cifra sale del plan de purga: `stats.size_sum().used`, y el plan no se ejecuta

La nueva lectura en `src/rustic` calcula `repositorio.prune_plan(&PruneOptions::default())` y devuelve la suma por tipo de blob del campo **`used`** de `SizeStats`: el tamaño empaquetado —ya comprimido y cifrado— del contenido referenciado por las instantáneas del repositorio. Es exactamente la estadística que la retención ya lee (`size_sum().remove` en su caso), de modo que no se duplica ninguna lógica de «qué está en uso».

Alternativas descartadas:

- **Recorrer el índice a mano**: para saber qué blobs están en uso hay que marcarlos caminando los árboles de todas las instantáneas — es reescribir `find_used_blobs` de la biblioteca dentro de Kesto, con su propio mantenimiento y sus propios errores.
- **`repoinfo` / `RepoFileInfos`**: devuelve información por paquete; es más superficie y más coste que la única cifra que se necesita.
- **Sumar `data_added_packed` de las instantáneas** (visible en el listado que el hook ya pedía): no es el espacio actual —cuenta los bytes que cada copia añadió *entonces*, incluidos los que purgas posteriores ya reclamaron—, así que hereda la sobreestimación en cuanto hay purgas.

Se lee `used` y no `remove`: con las opciones por defecto, `remove` es lo que la purga *reclamaría* (los huérfanos), no lo protegido. La cifra de la tarjeta es el contenido en uso, y el desfase con el cubo real queda tratado en Riesgos.

### 2. La lectura no inicializa el destino, y «sin repositorio» vale cero

El listado de snapshots hoy **puede crear el repositorio** en el destino (está documentado como efecto deliberado de esa ruta). Para una métrica de lectura ese efecto no se hereda: la nueva lectura usa la estructura de la comprobación de salud —abrir sin inicializar y distinguir los desenlaces del destino—, de modo que un destino sin repositorio contesta «no hay repositorio» sin dejar nada creado, y la capa HTTP lo traduce a `200` con `unique_bytes: 0`. Un repo recién dado de alta, sin copias todavía, muestra `0` en el Dashboard en vez de convertirse en «repositorio caído» por arte de una petición de lectura; y una passphrase que no abre o un destino mudo siguen siendo fallos (`502`), no ceros.

### 3. Un `GET` por repositorio, no un endpoint global

`GET /api/v1/repositories/{id}/space` mantiene el modelo del hook: una consulta por repositorio, cada una con su clave, su reintento y su error propio. Un endpoint global que sumara los N destinos tendría que elegir qué contestar cuando uno de ellos falla —el problema de la suma parcial lo resolvería dos veces— y acoplaría la tarjeta a la lista completa de repositorios en una sola petición. La coexistencia con `/api/v1/repositories/health` no añade conflicto: es un subsegmento bajo `{id}`, y el caso del segmento fijo ya está resuelto en el router.

### 4. La cifra lógica se retira del Dashboard; la respuesta lleva solo `unique_bytes`

El issue pide decidirlo y razonar el coste/beneficio. **Decisión: solo la física.**

- **No es barato de servir.** El plan de purga lee las instantáneas por dentro, pero sus resúmenes no salen de la biblioteca; computar la suma lógica en el mismo endpoint exigiría además un listado entero por repositorio (hasta la guarda de 1 000 instantáneas resueltas por petición). Servir las dos cifras re-introduce, servidor adentro, el coste que este change retira del panel.
- **No es gratis de explicar.** La suma lógica es el número que causó el incidente: reencarnarlo como cifra secundaria con etiqueta vuelve a poner delante del operador dos números que discrepan ~12×, y la etiqueta «lógico» no es una aclaración sino una segunda unidad que mantener, probar y documentar.
- **Ya está servido donde pertenece.** El tamaño lógico por instantánea lo publica el explorador (`bytes` por snapshot), que es donde la pregunta «cuánto dato protejo» tiene contexto.
- **Es reversible por el camino barato.** Añadir `logical_bytes` más adelante es un cambio aditivo en la misma respuesta; quitarlo después no lo sería.

En la UI, `esMinimo` queda en un solo significado —algún repositorio no respondió—, porque la métrica no pagina y no hay recorte que declarar.

### 5. Fachada del motor: abrir sin inicializar y calcular bajo `con_tope`

Nueva operación de fachada en `src/engine` con el mismo molde que `Motor::listar_snapshots`: inyectada el abridor, trabajo sacado del runtime de Tokio (`fuera_del_runtime`), cálculo de la métrica bajo `con_tope(&destino, TOPE_DEL_DESTINO, …)` y errores traducidos por el camino que ya usa el borde (`del_motor` → `502`). La capa HTTP no ve la biblioteca ni el runtime, como manda la regla del pánico.

### 6. El hook cambia la fuente, no el contrato

- La consulta pasa a llamar al cliente nuevo (`ui/src/api/repositorios.ts`) y se cachea bajo una clave **propia del espacio**, en su propio espacio de nombres de `claves.ts` —p. ej. `['espacio', repositorio.id]`—: reutilizar `['snapshots', id]` mentiría sobre lo que hay en la entrada, que ya no es un listado. El `reintentar` sigue invalidando por **prefijo** de repositorio, así que alcanza la variante nueva aunque cambie la forma de la clave.
- El `retry: REINTENTOS_DE_S3` se conserva; el comentario del hook sobre el *deadline* del backend sigue siendo verdad: la métrica corre bajo el mismo `TOPE_DEL_DESTINO`, y el corte del backend sigue siendo lo que convierte la espera en error.
- El acoplamiento con la caché del explorador desaparece: hoy el Dashboard reutiliza el listado que la pantalla de Snapshots pudo pedir; con la métrica propia, cada pantalla paga la suya. Es el precio de que la cifra deje de ser un subproducto del listado, y compra que la tarjeta no dependa de un `limit` ni de una guarda que no le pertenecen.

## Risks / Trade-offs

- [El cálculo del plan es la lectura más cara del destino: recorre el índice, lee todas las instantáneas y camina sus árboles para marcar el contenido en uso] → Corre acotada por `TOPE_DEL_DESTINO` y solo la pide el Dashboard, por repositorio, al cargar o al reintentar. El coste que hoy paga el panel —resolver hasta 1 000 instantáneas por repo por visita— es comparable y desaparece; los árboles compartidos por deduplicación hacen que el pase crezca con el contenido nuevo, no con el número de copias.
- [`unique_bytes` puede quedarse corto respecto al cubo real: los blobs huérfanos pendientes de purga no cuentan en `used`] → El desfase es a la baja y transitorio: la retención de este motor siempre purga al aplicar la copia, así que los huérfanos vivos son los de la ventana de `keep_delete`. Es la misma convención del informe de retención —«lo protegido»— y se documenta en el rustdoc de la lectura.
- [La semántica de `SizeStats` es de la biblioteca y puede cambiar entre versiones] → La lectura pasa por un único punto en `src/rustic`, con la prueba que fija qué se lee (`used` de `size_sum`) y que el plan no se ejecuta, igual que la retención fija la suya con `remove`.
- [El número del Dashboard cambia de escala en el despliegue (1,9 GiB → ~164 MB en el caso medido)] → Es el arreglo pedido y no hay consumidor del valor anterior: la cifra no se guarda, no viaja por SSE y no entra en ningún contrato persistido.
- [Perder la reutilización de caché con el explorador puede añadir una petición por repo al volver al Dashboard] → La consulta nueva se cachea por `repositorio.id` con la misma caducidad que el resto; el efecto es una petición pequeña por visita, frente al listado completo que la fuente anterior arrastraba.

## Migration Plan

Sin migraciones de datos y sin variables nuevas. El despliegue es el orden habitual: backend con la ruta nueva (compatible hacia atrás: nada la consume hasta que el panel la pida), panel después. El retroceso es revertir el change: la tarjeta vuelve a la suma del listado, que no se ha tocado.

## Open Questions

Ninguna que diferir: la decisión lógico/físico que el issue dejaba abierta queda fijada en la Decisión 4, y el resto de las elecciones son del molde ya existente (fachada, tope, envoltura, claves de consulta).
