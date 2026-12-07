import { peticion } from '../services/api/client'
import { listaDe } from '../services/api/envelope'
import type {
  AltaRepository,
  EspacioEnS3DelRepositorio,
  Repository,
  SaludComprobada,
} from '../services/api/types'

/**
 * `GET /api/v1/repositories`: todos los repositorios, sin secretos. La API
 * publica una envoltura paginada; el panel recibe el array de sus `items`.
 */
export async function listarRepositorios(signal?: AbortSignal): Promise<Repository[]> {
  return listaDe<Repository>(
    await peticion<unknown>('/repositories', { signal }),
    'repositorios',
  )
}

/** `POST /api/v1/repositories` → `201` con el repositorio creado. */
export function crearRepositorio(cuerpo: AltaRepository): Promise<Repository> {
  return peticion<Repository>('/repositories', { method: 'POST', cuerpo })
}

/**
 * `PUT /api/v1/repositories/:id` → `200` con el repositorio actualizado. Un
 * `secret_access_key` o `passphrase` ausentes conservan el valor guardado.
 */
export function actualizarRepositorio(id: string, cuerpo: AltaRepository): Promise<Repository> {
  return peticion<Repository>(`/repositories/${id}`, { method: 'PUT', cuerpo })
}

/** `DELETE /api/v1/repositories/:id` → **`200` con `data: null`**. */
export function borrarRepositorio(id: string): Promise<null> {
  return peticion<null>(`/repositories/${id}`, { method: 'DELETE' })
}

/**
 * `GET /api/v1/repositories/:id/space` → los bytes únicos que ocupa **ese**
 * repositorio en S3. El backend la mide acotada por el mismo tope que el resto
 * de lecturas del destino (`TOPE_DEL_DESTINO`, 10 s): puede tardar, y un destino
 * mudo acaba en `502`, no en una espera sin fin. Un destino sin repositorio
 * **no** es un fallo: contesta `unique_bytes: 0`.
 */
export function pedirEspacioEnS3(
  id: string,
  signal?: AbortSignal,
): Promise<EspacioEnS3DelRepositorio> {
  return peticion<EspacioEnS3DelRepositorio>(`/repositories/${id}/space`, { signal })
}

/**
 * `POST /api/v1/repositories/:id/health` → el desenlace de comprobar **ese**
 * repositorio. El backend lo persiste antes de responder, así que una lectura
 * posterior del recurso enseña lo mismo.
 */
export function comprobarSaludDeRepositorio(
  id: string,
  signal?: AbortSignal,
): Promise<SaludComprobada> {
  return peticion<SaludComprobada>(`/repositories/${id}/health`, { method: 'POST', signal })
}

/**
 * `POST /api/v1/repositories/health` → comprueba **todos** los repositorios y
 * devuelve un elemento por cada uno, ya persistido en su fila.
 *
 * Cuesta N × el tope del destino (§D3, 10 s): es una acción que pide el
 * operador a propósito, nunca algo que dispare el panel al cargar.
 */
export function comprobarSaludDeTodos(signal?: AbortSignal): Promise<SaludComprobada[]> {
  return peticion<SaludComprobada[]>('/repositories/health', { method: 'POST', signal })
}
