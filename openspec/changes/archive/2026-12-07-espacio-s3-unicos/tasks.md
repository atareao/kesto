# Tasks

## 1. Métrica de bytes únicos en `src/rustic`

- [x] 1.1 RED: escribir en `src/rustic/repositorio.rs` la prueba de la lectura de bytes únicos: sembrar instantáneas con el arnés (`test_support`), pedir la cifra y comprobar que es el contenido deduplicado referenciado —menor que la suma del tamaño lógico de las instantáneas—. Verificar: `cargo test` la falla por no existir la operación y el resto de la suite sigue verde.
- [x] 1.2 RED: escribir la prueba de que un destino **sin repositorio** contesta «sin repositorio» con el destino intacto —sin inicializarlo—, siguiendo la estructura de `LoQueContestaElDestino` de la comprobación de salud. Verificar: `cargo test` la falla.
- [x] 1.3 RED: escribir la prueba de que calcular la métrica **no escribe** en el destino, con el destino en solo lectura y el control de permisos que ya usa `el_plan_de_purga_se_calcula_sin_escribir_en_el_destino`. Verificar: `cargo test` la falla.
- [x] 1.4 GREEN: implementar la lectura —`prune_plan(&PruneOptions::default())`, leer `stats.size_sum().used`, soltar el plan sin ejecutarlo, desenlace «sin repositorio» intacto— y volver a ejecutar `cargo test` hasta verde. Verificar: las tres pruebas nuevas en verde y ninguna regresión.

## 2. Fachada del motor

- [x] 2.1 RED: escribir en `src/engine/mod.rs` la prueba del método de fachada nuevo: con el abridor inyectado de prueba, la métrica sale **fuera del runtime de Tokio**, corre bajo `con_tope` con `TOPE_DEL_DESTINO` y el desenlace «sin repositorio» se traduce a cero, no a error. Verificar: `cargo test` la falla.
- [x] 2.2 GREEN: implementar la fachada con el molde de `Motor::listar_snapshots` —`fuera_del_runtime`, `con_tope`, traducción de errores al vocabulario del borde—. Verificar: `cargo test` y `cargo clippy --workspace --all-targets -- -D warnings` sin avisos nuevos.

## 3. Endpoint `GET /api/v1/repositories/{id}/space`

- [x] 3.1 RED: escribir en `src/api/repositories.rs` las pruebas de la ruta sobre el arnés HTTP: `200` con `unique_bytes` en la envoltura del §5 para un repositorio sembrado; `400` nombrando el campo si falta o no es un UUID, sin repetir el valor; `404` de fila inexistente **sin abrir el destino**; `502` con destino mudo dentro del plazo del tope; `200` con `unique_bytes: 0` y destino sin repositorio sin inicializarlo; dos repositorios con destinos distintos aislados (uno mudo no altera la cifra del sano). Verificar: `cargo test` las falla.
- [x] 3.2 GREEN: declarar la ruta en el `router()` del módulo y escribir el manejador —UUID y fila antes de tocar el almacenamiento, fachada del motor, envoltura del §5, colgada de la mitad protegida sin tocar la partición—. Verificar: `cargo test` en verde.
- [x] 3.3 Verificar el ciclo del backend completo: `just check` (fmt, clippy y tests del workspace) sin errores ni avisos. Verificar: receta en verde.

## 4. Panel: cliente y hook

- [x] 4.1 RED: escribir en `ui/src/api/repositorios.test.ts` la prueba del cliente del endpoint nuevo —consume la envoltura, manda la señal de aborto, devuelve el dato—. Verificar: `npx vitest run` la falla.
- [x] 4.2 RED: reescribir las pruebas de `ui/src/hooks/useEspacioEnS3.test.tsx` para el contrato nuevo: una consulta por repositorio con clave propia **por `repositorio.id`** en su espacio de nombres (no la clave de snapshots), `retry` acotado (`REINTENTOS_DE_S3`), `esMinimo` solo cuando un repositorio falla, `repositoriosCaidos` nombra en el orden del listado, `reintentar` invalida por prefijo de repositorio y una prueba de que NO se pide el listado de instantáneas para el espacio. Verificar: `npx vitest run` las falla.
- [x] 4.3 GREEN: añadir la clave a `ui/src/hooks/claves.ts`, el cliente a `ui/src/api/repositorios.ts` y reescribir `useEspacioEnS3` sobre el endpoint nuevo conservando la máquina (`esMinimo`/`repositoriosCaidos`/`cargando`/`reintentar`) y el comentario del *deadline* del backend. Verificar: `npx vitest run` en verde y `npx tsc --noEmit` limpio.

## 5. Panel: tarjeta «Espacio en S3»

- [x] 5.1 RED: ajustar las pruebas de `ui/src/components/TarjetasDeResumen/TarjetasDeResumen.test.tsx`: la tarjeta muestra los bytes únicos formateados con el rótulo «Espacio en S3»; con un repo caído, rótulo «al menos» y aviso que lo nombra con reintentar; con todos sanos, cifra sin «al menos» y sin aviso; accesibilidad intacta en carga (`role="status"`, texto `sr-only`, `aria-busy`). Verificar: `npx vitest run` las falla.
- [x] 5.2 GREEN: adaptar la tarjeta al dato nuevo —cifra y rótulos, sin tocar el aviso ni los estados de carga—. Verificar: `npx vitest run` en verde.
- [x] 5.3 Verificar el ciclo del frontend completo: `pnpm run lint`, `npx tsc --noEmit` y `pnpm test`. Verificar: los tres en verde (`just ui-check` los repite).

## 6. Documentación e integración

- [x] 6.1 Crear el documento de la feature en `docs/` con número correlativo emparejado a su plan: qué es la métrica, ficheros implicados, el campo nuevo del cable (`unique_bytes`), la decisión lógico/físico y su porqué. Verificar: el documento nombra el campo tal y como lo sirve el endpoint y enlaza el issue #270.
- [x] 6.2 Verificación de extremo a extremo: `just check-all` —checks del workspace, puerta de dependencias, pruebas de `scripts/` y los cuatro pasos del panel—. Verificar: receta en verde; con el panel levantado, la tarjeta muestra la cifra física de un repositorio real y el aviso de caídos cuando el destino no responde.
