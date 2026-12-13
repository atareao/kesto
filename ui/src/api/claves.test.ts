import { instalarFetchFalso } from '../../tests/fetchDePrueba'
import { crearClave, listarClaves, revocarClave } from './claves'

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

const CLAVE_LISTADA = {
  id: 'k1',
  name: 'agente-opencode',
  scopes: ['read', 'run'] as const,
  created_at: '2026-01-02T03:04:05Z',
  expires_at: null,
  revoked_at: null,
  last_used_at: null,
}

describe('cliente de claves API', () => {
  it('listarClaves va por el GET de /tokens y devuelve los items del paginado', async () => {
    const controlador = new AbortController()
    const fetch = instalarFetchFalso(() => ({
      status: 200,
      data: {
        items: [CLAVE_LISTADA],
        total: 1,
        limit: 50,
        offset: 0,
        next_page: null,
      },
    }))

    const claves = await listarClaves(controlador.signal)

    const llamada = fetch.a('/api/v1/tokens')[0]
    expect(llamada?.method).toBe('GET')
    // La señal va hasta el `fetch`: quien cancela la consulta de React Query
    // tiene que poder cortar esta petición.
    expect(llamada?.signal).toBe(controlador.signal)
    // El dato llega desenvuelto y reducido a sus `items`, ya sin la envoltura.
    expect(claves).toEqual([CLAVE_LISTADA])
    // El listado nunca trae el token en claro.
    expect(JSON.stringify(claves)).not.toContain('token')
  })

  it('crearClave POSTea el cuerpo correcto a /tokens y devuelve la clave emitida con el token', async () => {
    const emitida = {
      id: 'k1',
      name: 'agente-opencode',
      scopes: ['read', 'run'],
      token: 'kesto-token-en-claro',
      created_at: '2026-01-02T03:04:05Z',
      expires_at: '2027-01-02T03:04:05Z',
    }
    const fetch = instalarFetchFalso(() => ({ status: 201, data: emitida }))

    const clave = await crearClave({
      name: 'agente-opencode',
      scopes: ['read', 'run'],
      expires_at: '2027-01-02T03:04:05Z',
    })

    const llamada = fetch.a('/api/v1/tokens')[0]
    expect(llamada?.method).toBe('POST')
    expect(llamada?.cuerpo).toEqual({
      name: 'agente-opencode',
      scopes: ['read', 'run'],
      expires_at: '2027-01-02T03:04:05Z',
    })
    expect(clave).toEqual(emitida)
  })

  it('crearClave sin caducidad omite expires_at del cuerpo', async () => {
    const fetch = instalarFetchFalso(() => ({
      status: 201,
      data: {
        id: 'k2',
        name: 'solo-lectura',
        scopes: ['read'],
        token: 'kesto-token-2',
        created_at: '2026-01-02T03:04:05Z',
        expires_at: null,
      },
    }))

    await crearClave({ name: 'solo-lectura', scopes: ['read'] })

    const llamada = fetch.a('/api/v1/tokens')[0]
    expect(llamada?.cuerpo).toEqual({ name: 'solo-lectura', scopes: ['read'] })
    expect(llamada?.cuerpo).not.toHaveProperty('expires_at')
  })

  it('revocarClave va por el DELETE de /tokens/:id y devuelve null', async () => {
    const fetch = instalarFetchFalso(() => ({ status: 200, data: null }))

    const resultado = await revocarClave('k1')

    const llamada = fetch.a('/api/v1/tokens/k1')[0]
    expect(llamada?.method).toBe('DELETE')
    expect(resultado).toBeNull()
  })

  it('un error de la API se propaga como error legible, no como JSON crudo', async () => {
    instalarFetchFalso(() => ({ status: 400, message: 'scopes: hace falta al menos un permiso' }))

    await expect(crearClave({ name: 'x', scopes: [] })).rejects.toThrow(
      'scopes: hace falta al menos un permiso',
    )
  })
})
