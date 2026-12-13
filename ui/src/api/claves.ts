import { peticion } from '../services/api/client'
import { listaDe } from '../services/api/envelope'
import type { AltaClaveApi, ClaveApi, ClaveEmitida } from '../services/api/types'

/**
 * `GET /api/v1/tokens`: las claves API, sin token ni hash. La API publica una
 * envoltura paginada; el panel recibe el array de sus `items`.
 */
export async function listarClaves(signal?: AbortSignal): Promise<ClaveApi[]> {
  return listaDe<ClaveApi>(await peticion<unknown>('/tokens', { signal }), 'claves API')
}

/**
 * `POST /api/v1/tokens` → `201` con la clave emitida: el token en claro viaja
 * **una sola vez**, en esta respuesta.
 */
export function crearClave(cuerpo: AltaClaveApi): Promise<ClaveEmitida> {
  return peticion<ClaveEmitida>('/tokens', { method: 'POST', cuerpo })
}

/** `DELETE /api/v1/tokens/:id` → **`200` con `data: null`** (idempotente). */
export function revocarClave(id: string): Promise<null> {
  return peticion<null>(`/tokens/${id}`, { method: 'DELETE' })
}
