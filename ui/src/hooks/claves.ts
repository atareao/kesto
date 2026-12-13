import type { FiltrosDeEjecuciones } from '../api/ejecuciones'
import type { FiltrosDeRestauraciones } from '../api/restauraciones'
import type { FiltrosDeSnapshots } from '../api/snapshots'

/**
 * Claves de caché de React Query. Viven en un solo sitio para que invalidar sea
 * una operación deliberada y no una cadena escrita a mano en cada mutación.
 *
 * Las colecciones empiezan por una raíz (`['tareas']`) y la invalidación usa esa
 * raíz: así caen también las variantes con filtros.
 */
export const claves = {
  clavesApi: ['claves'] as const,
  repositorios: ['repositorios'] as const,
  targets: ['targets'] as const,
  tareas: ['tareas'] as const,
  contenedores: ['contenedores'] as const,
  ejecuciones: (filtros: FiltrosDeEjecuciones = {}) => ['ejecuciones', filtros] as const,
  snapshots: (repositoryId: string, filtros: FiltrosDeSnapshots = {}) =>
    ['snapshots', repositoryId, filtros] as const,
  restauraciones: (filtros: FiltrosDeRestauraciones = {}) => ['restauraciones', filtros] as const,
  /**
   * Espacio en S3 de **un** repositorio (`GET /api/v1/repositories/{id}/space`).
   * Vive en su propio espacio de nombres a propósito: la entrada de caché ya no
   * es un listado de instantáneas, y reutilizar `snapshots` mentiría sobre lo
   * que hay guardado. La raíz `['espacio', id]` es también el prefijo por el
   * que se invalida al reintentar.
   */
  espacio: (repositoryId: string) => ['espacio', repositoryId] as const,
}
