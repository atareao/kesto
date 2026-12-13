import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import type { ClaveApi } from '../../services/api/types'
import { SeccionClavesApi } from './SeccionClavesApi'

function montar() {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={cliente}>
      <SeccionClavesApi />
    </QueryClientProvider>,
  )
}

const VIGENTE: ClaveApi = {
  id: 'k1',
  name: 'agente-opencode',
  scopes: ['read', 'run'],
  created_at: '2026-01-02T03:04:05Z',
  expires_at: null,
  revoked_at: null,
  last_used_at: null,
}

const REVOCADA: ClaveApi = {
  ...VIGENTE,
  id: 'k2',
  name: 'clave-vieja',
  scopes: ['read'],
  revoked_at: '2026-02-01T00:00:00Z',
}

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('SeccionClavesApi', () => {
  it('lista las claves sin exponer el token y muestra su estado', async () => {
    instalarFetchFalso((llamada) => {
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'GET') {
        return {
          status: 200,
          data: { items: [VIGENTE, REVOCADA], total: 2, limit: 50, offset: 0, next_page: null },
        }
      }
      throw new Error(`ruta inesperada: ${llamada.method} ${llamada.ruta}`)
    })

    const { container, unmount } = montar()

    const tabla = await screen.findByRole('table', { name: 'Claves API' })
    expect(within(tabla).getByText('agente-opencode')).toBeInTheDocument()
    expect(within(tabla).getByText('clave-vieja')).toBeInTheDocument()
    expect(within(tabla).getByText('Vigente')).toBeInTheDocument()
    expect(within(tabla).getByText('Revocada')).toBeInTheDocument()
    // El listado nunca pinta el valor en claro de un token.
    expect(container.textContent).not.toContain('kesto-token')
    unmount()
  })

  it('revoca una clave vigente tras confirmar y refresca la lista', async () => {
    const usuario = userEvent.setup()
    let listado = [VIGENTE]
    const fetch = instalarFetchFalso((llamada) => {
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'GET') {
        return { status: 200, data: { items: listado, total: listado.length, limit: 50, offset: 0, next_page: null } }
      }
      if (llamada.ruta === '/api/v1/tokens/k1' && llamada.method === 'DELETE') {
        listado = [{ ...VIGENTE, revoked_at: '2026-02-01T00:00:00Z' }]
        return { status: 200, data: null }
      }
      throw new Error(`ruta inesperada: ${llamada.method} ${llamada.ruta}`)
    })

    const { unmount } = montar()

    const tabla = await screen.findByRole('table', { name: 'Claves API' })
    const fila = within(tabla).getByText('agente-opencode').closest('tr') as HTMLElement
    await usuario.click(within(fila).getByRole('button', { name: 'Revocar' }))

    // El Popconfirm pide confirmación antes de llamar al DELETE.
    const confirmar = await screen.findByRole('button', { name: 'Revocar clave' })
    await usuario.click(confirmar)

    await waitFor(() => {
      expect(fetch.a('/api/v1/tokens/k1')).toHaveLength(1)
    })
    expect(fetch.a('/api/v1/tokens/k1')[0]?.method).toBe('DELETE')
    expect(await within(tabla).findByText('Revocada')).toBeInTheDocument()
    unmount()
  })

  it('una clave ya revocada no ofrece revocarla de nuevo', async () => {
    instalarFetchFalso((llamada) => {
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'GET') {
        return { status: 200, data: { items: [REVOCADA], total: 1, limit: 50, offset: 0, next_page: null } }
      }
      throw new Error(`ruta inesperada: ${llamada.method} ${llamada.ruta}`)
    })

    const { unmount } = montar()

    const tabla = await screen.findByRole('table', { name: 'Claves API' })
    const fila = within(tabla).getByText('clave-vieja').closest('tr') as HTMLElement
    expect(within(fila).getByRole('button', { name: 'Revocar' })).toBeDisabled()
    unmount()
  })

  it('sin claves muestra el estado vacío', async () => {
    instalarFetchFalso((llamada) => {
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'GET') {
        return { status: 200, data: { items: [], total: 0, limit: 50, offset: 0, next_page: null } }
      }
      throw new Error(`ruta inesperada: ${llamada.method} ${llamada.ruta}`)
    })

    const { unmount } = montar()

    expect(await screen.findByText('No hay claves API')).toBeInTheDocument()
    unmount()
  })

  it('tras crear una clave desde el modal muestra el aviso con su nombre', async () => {
    const usuario = userEvent.setup()
    let listado: unknown[] = []
    const fetch = instalarFetchFalso((llamada) => {
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'GET') {
        return {
          status: 200,
          data: { items: listado, total: listado.length, limit: 50, offset: 0, next_page: null },
        }
      }
      if (llamada.ruta === '/api/v1/tokens' && llamada.method === 'POST') {
        listado = [VIGENTE]
        return {
          status: 201,
          data: {
            id: 'k1',
            name: 'agente-opencode',
            scopes: ['read'],
            token: 'kesto-token-secreto-una-vez',
            created_at: '2026-01-02T03:04:05Z',
            expires_at: null,
          },
        }
      }
      throw new Error(`ruta inesperada: ${llamada.method} ${llamada.ruta}`)
    })

    const { unmount } = montar()

    expect(await screen.findByText('No hay claves API')).toBeInTheDocument()
    await usuario.click(screen.getByRole('button', { name: 'Nueva clave API' }))

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-opencode')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(await screen.findByDisplayValue('kesto-token-secreto-una-vez')).toBeInTheDocument()
    expect(fetch.a('/api/v1/tokens').filter((llamada) => llamada.method === 'POST')).toHaveLength(1)

    await usuario.click(screen.getByRole('button', { name: 'Cerrar' }))

    // El aviso confirma la creación y nombra la clave (el token ya no sale).
    expect(await screen.findByText('Clave «agente-opencode» creada.')).toBeInTheDocument()
    unmount()
  })
})
