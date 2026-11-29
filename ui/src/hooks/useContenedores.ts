import { useQuery } from '@tanstack/react-query'
import { listarContenedores } from '../api/contenedores'
import { claves } from './claves'

/** Catálogo de contenedores del motor, que alimenta el selector de las tareas. */
export function useContenedores(enabled = true) {
  return useQuery({
    queryKey: claves.contenedores,
    queryFn: ({ signal }) => listarContenedores(signal),
    enabled,
  })
}
