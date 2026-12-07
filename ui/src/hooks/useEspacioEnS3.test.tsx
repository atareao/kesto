import type { ReactNode } from 'react'
import { act, renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { instalarFetchFalso } from '../../tests/fetchDePrueba'
import { repositorio } from '../../tests/fixtures'
import { crearClienteDeConsultas } from '../services/clienteDeConsultas'
import { claves } from './claves'
import { REINTENTOS_DE_S3 } from './useSnapshots'
import { useEspacioEnS3 } from './useEspacioEnS3'

/**
 * Un cliente con la política **de fábrica** de React Query —`retry: 3` incluido—
 * para que la prueba demuestre que el tope vive en **cada consulta del S3** y no
 * en el cliente: con el cliente recortado, el recorte del hook quedaría tapado.
 */
function clienteDeFabrica(): QueryClient {
  return new QueryClient({ defaultOptions: { queries: { gcTime: 0, staleTime: 0 } } })
}

function envolver(cliente: QueryClient) {
  return function Envoltorio({ children }: { children: ReactNode }) {
    return <QueryClientProvider client={cliente}>{children}</QueryClientProvider>
  }
}

/** La métrica de espacio que el backend contesta para ese repositorio. */
function espacio(uniqueBytes: number) {
  return { status: 200, data: { unique_bytes: uniqueBytes } }
}

/** Ruta de la métrica de espacio de un repositorio, en el fake de `fetch`. */
function rutaDeEspacio(id: string): string {
  return `/api/v1/repositories/${id}/space`
}

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useEspacioEnS3', () => {
  it('con repositorios caídos conserva lo de los sanos, los nombra en el orden del listado y declara un mínimo', async () => {
    instalarFetchFalso(({ ruta }) => {
      if (ruta === rutaDeEspacio('r-caido-b') || ruta === rutaDeEspacio('r-caido-a')) {
        return { status: 503, message: 'el repositorio no responde' }
      }
      if (ruta === rutaDeEspacio('r-sano')) return espacio(2048)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    const cliente = clienteDeFabrica()
    const { result } = renderHook(
      () =>
        useEspacioEnS3([
          // El listado pone al caído «b» **antes** que al caído «a»: si los
          // nombres llegaran en el orden del fallo, quedarían al revés.
          repositorio({ id: 'r-caido-b', name: 'b-caido' }),
          repositorio({ id: 'r-sano', name: 'sano' }),
          repositorio({ id: 'r-caido-a', name: 'a-caido' }),
        ]),
      { wrapper: envolver(cliente) },
    )

    await waitFor(() =>
      expect(result.current.repositoriosCaidos).toEqual(['b-caido', 'a-caido']),
    )

    expect(result.current.esMinimo).toBe(true)
    expect(result.current.bytes).toBe(2048)
    expect(result.current.cargando).toBe(false)

    // El recorte va **en la consulta** que depende del S3: una sola tentativa,
    // no las cuatro del `retry: 3` de fábrica. La clave es la del espacio.
    expect(
      cliente.getQueryCache().find({ queryKey: claves.espacio('r-caido-b') })?.options
        .retry,
    ).toBe(REINTENTOS_DE_S3)
    // Y el sano sí resolvió: su información no se pierde con el fallo de los otros.
    expect(
      cliente.getQueryCache().find({ queryKey: claves.espacio('r-sano') })?.state
        .data,
    ).toBeDefined()
  })

  it('con todos los repositorios sanos no hay caídos y la cifra es el total', async () => {
    instalarFetchFalso(({ ruta }) => {
      if (ruta === rutaDeEspacio('r1')) return espacio(1024)
      if (ruta === rutaDeEspacio('r2')) return espacio(2048)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    const cliente = clienteDeFabrica()
    const { result } = renderHook(
      () => useEspacioEnS3([repositorio({ id: 'r1' }), repositorio({ id: 'r2' })]),
      { wrapper: envolver(cliente) },
    )

    await waitFor(() => expect(result.current.bytes).toBe(3072))

    expect(result.current.repositoriosCaidos).toEqual([])
    expect(result.current.esMinimo).toBe(false)
    expect(result.current.cargando).toBe(false)
  })

  it('un repositorio sin copias vale cero y no es un caído ni declara un mínimo', async () => {
    instalarFetchFalso(({ ruta }) => {
      // El destino no tiene repositorio todavía: el `GET` de la métrica es una
      // lectura que no lo inicializa y el backend contesta cero, no un error.
      if (ruta === rutaDeEspacio('r-vacio')) return espacio(0)
      if (ruta === rutaDeEspacio('r-sano')) return espacio(1024)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    const cliente = clienteDeFabrica()
    const { result } = renderHook(
      () => useEspacioEnS3([repositorio({ id: 'r-vacio' }), repositorio({ id: 'r-sano' })]),
      { wrapper: envolver(cliente) },
    )

    await waitFor(() => expect(result.current.cargando).toBe(false))

    expect(result.current.bytes).toBe(1024)
    expect(result.current.esMinimo).toBe(false)
    expect(result.current.repositoriosCaidos).toEqual([])
  })

  it('la métrica vive en su propia clave, no en la de snapshots', async () => {
    instalarFetchFalso(({ ruta }) => {
      if (ruta === rutaDeEspacio('r1')) return espacio(1024)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    const cliente = clienteDeFabrica()
    const { result } = renderHook(() => useEspacioEnS3([repositorio({ id: 'r1' })]), {
      wrapper: envolver(cliente),
    })

    await waitFor(() => expect(result.current.bytes).toBe(1024))

    expect(cliente.getQueryCache().find({ queryKey: claves.espacio('r1') })).toBeDefined()
    // La entrada de caché ya no es un listado: la clave de snapshots no se toca.
    expect(
      cliente.getQueryCache().find({ queryKey: claves.snapshots('r1', { limit: 200 }) }),
    ).toBeUndefined()
  })

  it('no se pide el listado de instantáneas para calcular el espacio', async () => {
    const fetch = instalarFetchFalso(({ ruta }) => {
      if (ruta === rutaDeEspacio('r1')) return espacio(4096)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    const cliente = clienteDeFabrica()
    const { result } = renderHook(() => useEspacioEnS3([repositorio({ id: 'r1' })]), {
      wrapper: envolver(cliente),
    })

    await waitFor(() => expect(result.current.bytes).toBe(4096))

    // La métrica la mide el backend: el panel ya no suma listados en cliente.
    expect(fetch.a('/api/v1/snapshots')).toHaveLength(0)
  })

  it('reintentar invalida por prefijo de repositorio, también la variante que cambie de forma', async () => {
    const fetch = instalarFetchFalso(({ ruta }) => {
      if (ruta === rutaDeEspacio('r1')) return espacio(1024)
      throw new Error(`ruta inesperada: ${ruta}`)
    })

    // Un `gcTime` normal para esta prueba: la variante sembrada no tiene
    // consulta activa y con `gcTime: 0` el recolector se la llevaría antes de
    // que la invalidación la alcance.
    const cliente = new QueryClient({
      defaultOptions: { queries: { gcTime: 300_000, staleTime: 0 } },
    })
    cliente.setQueryData(['espacio', 'r1', 'variante'], { unique_bytes: 1 })

    const { result } = renderHook(() => useEspacioEnS3([repositorio({ id: 'r1' })]), {
      wrapper: envolver(cliente),
    })

    await waitFor(() => expect(result.current.bytes).toBe(1024))
    expect(cliente.getQueryCache().find({ queryKey: claves.espacio('r1') })).toBeDefined()
    const antes = fetch.a(rutaDeEspacio('r1')).length

    act(() => result.current.reintentar())

    await waitFor(() => expect(fetch.a(rutaDeEspacio('r1')).length).toBeGreaterThan(antes))
    // Y la variante, aunque no tenga consulta activa, queda marcada como vieja.
    expect(
      cliente.getQueryState(['espacio', 'r1', 'variante'])?.isInvalidated,
    ).toBe(true)
  })

  it('no cambia la política de reintento global del cliente', () => {
    // La puerta del 401 no declara `retry`: el recorte del S3 es cosa de cada
    // consulta, no del cliente entero.
    expect(crearClienteDeConsultas().getDefaultOptions().queries?.retry).toBeUndefined()
  })
})
