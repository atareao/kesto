import { peticion } from '../services/api/client'
import { listaDe } from '../services/api/envelope'
import type { Contenedor } from '../services/api/types'

/** `GET /api/v1/containers`: array plano o envoltura paginada de SEC-19. */
export async function listarContenedores(signal?: AbortSignal): Promise<Contenedor[]> {
  return listaDe<Contenedor>(await peticion<unknown>('/containers', { signal }), 'contenedores')
}
