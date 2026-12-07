import { useQueries, useQueryClient } from '@tanstack/react-query'
import { pedirEspacioEnS3 } from '../api/repositorios'
import type { Repository } from '../services/api/types'
import { claves } from './claves'
import { REINTENTOS_DE_S3 } from './useSnapshots'

/**
 * Lo que se puede afirmar del espacio ocupado en S3.
 *
 * El resultado se modela **por repositorio** —no como un único error—: un
 * repositorio que no responde no borra lo que sí se sabe de los demás. Quien
 * consuma esto puede seguir pintando las cifras que **no** dependen del S3 y
 * limitarse a **nombrar** el fallo, en vez de colapsar el resumen entero.
 */
export interface EspacioEnS3 {
  /**
   * Suma de los bytes **únicos** —el contenido deduplicado— de los repositorios
   * que **sí** se pudieron leer. Ya no es la suma lógica de las instantáneas:
   * esa la mide el explorador, no esta métrica.
   */
  bytes: number
  /**
   * ¿La cifra es un **mínimo**? Es `true` **solo** cuando algún repositorio no
   * se pudo leer: la métrica del backend no pagina, así que ya no hay recorte
   * que declarar —un destino que contesta vale su cifra exacta, `0` incluido—.
   * Es la **única** expresión de «mínimo»: el consumidor no vuelve a combinar
   * condiciones.
   */
  esMinimo: boolean
  /**
   * Nombres de los repositorios que no respondieron, en el orden del listado de
   * entrada. Vacío si todos respondieron. Es lo que permite **nombrar** el fallo
   * sin sustituir el resumen por un error global.
   */
  repositoriosCaidos: string[]
  /** ¿Queda todavía alguna métrica en vuelo? */
  cargando: boolean
  /**
   * Vuelve a pedir el espacio de **todos** los repositorios. Es la acción del
   * aviso de fallo: reintentar lo decide el operador, no un bucle del panel.
   */
  reintentar: () => void
}

/**
 * Suma el espacio en S3 de **todos** los repositorios, con la métrica propia
 * `GET /api/v1/repositories/{id}/space`.
 *
 * Se pide una consulta por repositorio con `useQueries` —no un bucle de hooks—
 * y cada una se cachea con su clave propia (`claves.espacio`, por
 * `repositorio.id`): volver al Dashboard no repite las peticiones que ya están
 * frescas, y la entrada de caché ya no es un listado de instantáneas que el
 * explorador pudiera compartir. Cada consulta acota su reintento
 * (`REINTENTOS_DE_S3`): un repositorio mudo tiene que acabar en error, no en un
 * «cargando» sin fin.
 *
 * Ojo con de dónde viene ese desenlace: el cliente HTTP **no** tiene deadline
 * propio (`services/api/client.ts` no impone un timeout y el `AbortSignal` que
 * recibe no lo trae), así que `retry: false` solo acota los **reintentos**, no
 * la **espera**. Que una petición que nunca resuelve deje de ser «cargando»
 * depende del **backend**: Kesto corta la métrica a los 10 s
 * (`TOPE_DEL_DESTINO` del motor de rustic) y ese corte es lo que hace rechazar
 * el `fetch` y llegar aquí el error. Si algún día el backend dejara de acotar
 * el destino, esta vista se quedaría en `cargando` para siempre: la garantía no
 * vive en este hook.
 */
export function useEspacioEnS3(repositorios: readonly Repository[]): EspacioEnS3 {
  const cliente = useQueryClient()
  const consultas = useQueries({
    queries: repositorios.map((repositorio) => ({
      queryKey: claves.espacio(repositorio.id),
      queryFn: ({ signal }: { signal: AbortSignal }) => pedirEspacioEnS3(repositorio.id, signal),
      retry: REINTENTOS_DE_S3,
    })),
  })

  let bytes = 0
  let cargando = false
  const repositoriosCaidos: string[] = []

  consultas.forEach((consulta, indice) => {
    if (consulta.isPending) cargando = true

    if (consulta.error !== null && consulta.error !== undefined) {
      // El nombre sale del repositorio que pidió la consulta: `useQueries`
      // conserva el orden del listado, así que el índice es el suyo y los caídos
      // quedan nombrados en el orden del listado, no en el del fallo.
      const repositorio = repositorios[indice]
      if (repositorio !== undefined) repositoriosCaidos.push(repositorio.name)
    }

    if (consulta.data === undefined) return

    // Un destino sin repositorio no es un fallo: el backend contesta la métrica
    // con `unique_bytes: 0` y aquí vale cero, como cualquier cifra leída.
    bytes += consulta.data.unique_bytes
  })

  return {
    bytes,
    // Una sola expresión de «mínimo»: un repositorio ilegible. La métrica no
    // pagina, así que no hay recorte que declarar; solo el fallo deja la suma
    // parcial, y la cifra de los que sí respondieron no se pierde.
    esMinimo: repositoriosCaidos.length > 0,
    repositoriosCaidos,
    cargando,
    reintentar: () => {
      for (const repositorio of repositorios) {
        // Prefijo de array, no una clave reconstruida: alcanza la clave de aquí
        // —`['espacio', id]`— y cualquier variante futura de ese repositorio,
        // aunque la clave cambie de forma.
        void cliente.invalidateQueries({ queryKey: ['espacio', repositorio.id] })
      }
    },
  }
}
