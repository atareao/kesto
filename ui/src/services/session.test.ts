/**
 * Detección del modo de autenticación por comportamiento de `/auth/session`.
 *
 * `/health` ya no publica `auth_mode`: el panel tiene que consultar la sesión
 * igualmente y distinguir 200 / 401 / 404 / 500 por el código de respuesta.
 * Estos escenarios son los del requirement «Detección del modo de
 * autenticación en el panel» (openspec/changes/2026-11-28-panel-sesion-oidc).
 */

import type { ReactNode } from 'react'
import { createElement } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderHook, waitFor } from '@testing-library/react'
import { instalarFetchFalso } from '../../tests/fetchDePrueba'
import type { FetchFalso, RespuestaSimulada } from '../../tests/fetchDePrueba'
import { useSesion } from './session'

function envolver(cliente: QueryClient) {
  return function Envoltorio({ children }: { children: ReactNode }) {
    return createElement(QueryClientProvider, { client: cliente }, children)
  }
}

/** `/health` sin metadatos: exactamente lo que contesta el backend desde SEC-21. */
function instalar(respuestaDeSesion: RespuestaSimulada): FetchFalso {
  return instalarFetchFalso(({ ruta }) => {
    if (ruta === '/api/v1/health') return { status: 200, data: {} }
    if (ruta === '/api/v1/auth/session') return respuestaDeSesion
    throw new Error(`ruta inesperada: ${ruta}`)
  })
}

function montar() {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0, staleTime: 0 } },
  })
  return renderHook(() => useSesion(), { wrapper: envolver(cliente) })
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useSesion sin auth_mode en /health', () => {
  it('consulta igualmente /api/v1/auth/session', async () => {
    const fetchFalso = instalar({
      status: 200,
      data: { sub: 'ana', email: 'ana@example.org' },
    })

    montar()

    await waitFor(() => expect(fetchFalso.a('/api/v1/auth/session')).toHaveLength(1))
    expect(fetchFalso.a('/api/v1/health')).toHaveLength(0)
  })

  it('un 200 deja la sesión activa', async () => {
    instalar({ status: 200, data: { sub: 'ana', email: 'ana@example.org' } })

    const { result } = montar()

    await waitFor(() => expect(result.current.sesion?.sub).toBe('ana'))
    expect(result.current.sinSesion).toBe(false)
    expect(result.current.error).toBeNull()
  })

  it('un 401 es ausencia de sesión en modo oidc', async () => {
    instalar({ status: 401, message: 'no hay sesión' })

    const { result } = montar()

    await waitFor(() => expect(result.current.sinSesion).toBe(true))
    expect(result.current.modo).toBe('oidc')
    expect(result.current.sesion).toBeNull()
    expect(result.current.error).toBeNull()
  })

  it('un 404 es modo disabled y no exige inicio de sesión', async () => {
    instalar({ status: 404, message: 'ruta no encontrada' })

    const { result } = montar()

    await waitFor(() => expect(result.current.modo).toBe('disabled'))
    expect(result.current.sinSesion).toBe(false)
    expect(result.current.sesion).toBeNull()
  })

  it('un 500 expone el error y no se toma por sesión ni por modo disabled', async () => {
    instalar({ status: 500, message: 'falló el servidor' })

    const { result } = montar()

    await waitFor(() => expect(result.current.error).not.toBeNull())
    expect(result.current.sesion).toBeNull()
    expect(result.current.modo).not.toBe('disabled')
    expect(result.current.sinSesion).toBe(false)
  })
})
