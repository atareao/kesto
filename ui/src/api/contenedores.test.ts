import { instalarFetchFalso } from '../../tests/fetchDePrueba'
import { listarContenedores } from './contenedores'

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('cliente de contenedores', () => {
  it('pide /api/v1/containers y desenvuelve los items de la envoltura paginada', async () => {
    const fetch = instalarFetchFalso(() => ({
      status: 200,
      data: {
        items: [{ name: 'gitea', state: 'running', labels: {} }],
        total: 1,
        limit: 50,
        offset: 0,
        next_page: null,
      },
    }))

    const contenedores = await listarContenedores()

    expect(fetch.a('/api/v1/containers')[0]?.url).toBe('/api/v1/containers')
    expect(fetch.a('/api/v1/containers')[0]?.method).toBe('GET')
    expect(contenedores).toEqual([{ name: 'gitea', state: 'running', labels: {} }])
  })

  it('también admite el array plano de una API anterior', async () => {
    instalarFetchFalso(() => ({
      status: 200,
      data: [{ name: 'gitea-db', state: 'running', labels: { 'io.kesto.backup-source': 'true' } }],
    }))

    await expect(listarContenedores()).resolves.toEqual([
      { name: 'gitea-db', state: 'running', labels: { 'io.kesto.backup-source': 'true' } },
    ])
  })

  it('propaga el AbortSignal a la petición', async () => {
    const fetch = instalarFetchFalso(() => ({ status: 200, data: [] }))
    const control = new AbortController()

    await listarContenedores(control.signal)

    expect(fetch.llamadas).toHaveLength(1)
    expect(fetch.llamadas[0]?.signal).toBe(control.signal)
  })
})
