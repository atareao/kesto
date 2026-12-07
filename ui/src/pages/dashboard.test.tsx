import { render, screen, within } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { EventSourceFalso, eventoDePrueba, instalarEventSourceFalso } from '../../tests/eventosDePrueba'
import { ProveedorDeEventos } from '../services/events'
import { NOMBRE_DEL_EVENTO } from '../services/useEventStream'
import { instalarFetchFalso } from '../../tests/fetchDePrueba'
import type { LlamadaDePrueba, ManejadorDeFetch, RespuestaSimulada } from '../../tests/fetchDePrueba'
import type { Repository } from '../services/api/types'
import { ejecucion, repositorio, tarea, target } from '../../tests/fixtures'
import Dashboard from './dashboard'

function montar() {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0, staleTime: 0 } },
  })
  return render(
    <QueryClientProvider client={cliente}>
      <ProveedorDeEventos>
        <Dashboard />
      </ProveedorDeEventos>
    </QueryClientProvider>,
  )
}

function filaDe(nombre: string): HTMLElement {
  const fila = screen.getByText(nombre).closest('tr')
  if (fila === null) throw new Error(`no hay fila para ${nombre}`)
  return fila as HTMLElement
}

/** Las rutas que pide el Dashboard; el repositorio 1 llega con salud anotada. */
const manejadorBase: ManejadorDeFetch = ({ ruta }) => {
  if (ruta === '/api/v1/repositories') {
    return {
      status: 200,
      data: [
        repositorio({
          id: 'r1',
          name: 's3-uno',
          health: 'ok',
          health_checked_at: '2026-01-02T03:04:05Z',
        }),
        repositorio({ id: 'r2', name: 's3-dos' }),
      ],
    }
  }
  if (ruta === '/api/v1/jobs') {
    return {
      status: 200,
      data: [
        tarea({ id: 'j1', target_id: 't1', name: 'copia web' }),
        tarea({ id: 'j2', target_id: 't2', name: 'copia base' }),
        tarea({ id: 'j3', target_id: 't3', name: 'copia pausada', enabled: false }),
      ],
    }
  }
  if (ruta === '/api/v1/targets') {
    return {
      status: 200,
      data: [
        target({ id: 't1', name: 'web' }),
        target({ id: 't2', name: 'base' }),
        target({ id: 't3', name: 'pausada' }),
      ],
    }
  }
  if (ruta === '/api/v1/executions') {
    return {
      status: 200,
      data: { executions: [ejecucion({ id: 'e1', job_id: 'j1', status: 'success' })], total: 1 },
    }
  }
  if (ruta === '/api/v1/repositories/r1/space') {
    return { status: 200, data: { unique_bytes: 4 * 1024 } }
  }
  // El destino de r2 no responde: la métrica acaba en error y la cifra del
  // resumen se declara «al menos» con el aviso que nombra a `s3-dos` — el
  // equivalente, bajo el contrato nuevo, del recortado que antes daba
  // `total: 500` en el listado de instantáneas.
  if (ruta === '/api/v1/repositories/r2/space') {
    return { status: 503, message: 'el repositorio no responde' }
  }
  throw new Error(`ruta inesperada: ${ruta}`)
}

/**
 * Las tres respuestas paginadas que SEC-19 pone en producción. Los listados
 * siguen siendo los de `manejadorBase`; solo cambia la envoltura del `data`.
 */
const LISTADOS_PAGINADOS = new Set([
  '/api/v1/jobs',
  '/api/v1/repositories',
  '/api/v1/targets',
])

const manejadorPaginado: ManejadorDeFetch = async (
  llamada: LlamadaDePrueba,
): Promise<RespuestaSimulada> => {
  if (!LISTADOS_PAGINADOS.has(llamada.ruta)) return manejadorBase(llamada)

  const base = await manejadorBase(llamada)
  const items = Array.isArray(base.data) ? base.data : []
  return {
    status: base.status,
    data: { items, total: items.length, limit: 50, offset: 0, next_page: null },
  }
}

/**
 * `/jobs` con la forma inválida del escenario «forma inesperada» del spec.
 * La envoltura sigue siendo HTTP 200: el fallo está en el `data`, no en el código.
 */
const manejadorConJobsInvalidos: ManejadorDeFetch = (llamada) => {
  if (llamada.ruta === '/api/v1/jobs') {
    return {
      status: 200,
      data: { items: 'no es un array', total: 0, limit: 50, offset: 0, next_page: null },
    }
  }
  return manejadorPaginado(llamada)
}

/** Texto visible: jsdom no implementa `innerText`, así que cae a `textContent`. */
function textoVisible(): string {
  return document.body.innerText ?? document.body.textContent ?? ''
}

/** El mismo panel, pero con el listado de repositorios que pida la prueba. */
function manejadorConRepositorios(delPanel: Repository[]): ManejadorDeFetch {
  return (llamada) => {
    if (llamada.ruta === '/api/v1/repositories') return { status: 200, data: delPanel }
    return manejadorBase(llamada)
  }
}

beforeEach(() => {
  instalarEventSourceFalso()
  instalarFetchFalso(manejadorBase)
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('Dashboard', () => {
  it('sigue pintando el panel con las tres respuestas paginadas de SEC-19', async () => {
    instalarFetchFalso(manejadorPaginado)

    const errores: string[] = []
    const alError = (evento: ErrorEvent) => errores.push(evento.message)
    const alRechazo = (evento: Event) =>
      errores.push(String((evento as PromiseRejectionEvent).reason))
    window.addEventListener('error', alError)
    window.addEventListener('unhandledrejection', alRechazo)
    // React informa de los errores de render por `console.error`: en el navegador
    // son los que acaban desmontando el árbol. Los silenciamos para que el test
    // falle por su aserción y no por el ruido del doble.
    const consola = vi.spyOn(console, 'error').mockImplementation(() => {})

    try {
      montar()

      expect(
        await screen.findByRole('heading', { name: 'Dashboard', level: 1 }),
      ).toBeInTheDocument()
      const tablaDeRepositorios = await screen.findByRole('table', {
        name: 'Salud de los repositorios',
      })
      expect(within(tablaDeRepositorios).getByText('s3-uno')).toBeInTheDocument()
      expect(within(tablaDeRepositorios).getByText('s3-dos')).toBeInTheDocument()
      const tablaDeTareas = await screen.findByRole('table', { name: 'Tareas activas' })
      expect(within(tablaDeTareas).getByText('copia web')).toBeInTheDocument()
      expect(within(tablaDeTareas).getByText('copia base')).toBeInTheDocument()
      expect(textoVisible().trim()).not.toBe('')
      expect(errores).toEqual([])
      expect(
        consola.mock.calls.filter(([mensaje]) =>
          String(mensaje).includes('filter is not a function'),
        ),
      ).toEqual([])
    } finally {
      window.removeEventListener('error', alError)
      window.removeEventListener('unhandledrejection', alRechazo)
      consola.mockRestore()
    }
  })

  it('muestra el nombre del listado cuando /jobs llega con una forma inesperada', async () => {
    instalarFetchFalso(manejadorConJobsInvalidos)

    montar()

    expect(
      await screen.findByRole('heading', { name: 'Dashboard', level: 1 }),
    ).toBeInTheDocument()
    expect(await screen.findByText(/el listado de tareas/)).toBeInTheDocument()
    expect(screen.getByText('No se pudieron cargar las tareas')).toBeInTheDocument()
    expect(textoVisible().trim()).not.toBe('')
  })

  it('resume repositorios, tareas activas y espacio mínimo, y pinta el avance en vivo', async () => {
    const { unmount } = montar()

    expect(await screen.findByTestId('tarjeta-repositorios')).toBeInTheDocument()
    expect(within(screen.getByTestId('tarjeta-repositorios')).getByText('2')).toBeInTheDocument()
    expect(within(screen.getByTestId('tarjeta-tareas')).getByText('2')).toBeInTheDocument()
    // El espacio de r1 (4 KiB) se lee; el de r2 no, así que la cifra es un
    // mínimo y el aviso nombra al caído. Los bytes únicos, no los lógicos.
    const tarjeta = await screen.findByTestId('tarjeta-espacio')
    expect(await within(tarjeta).findByText(/al menos/i)).toBeInTheDocument()
    expect(within(tarjeta).getByText('4 KiB')).toBeInTheDocument()
    expect(await screen.findByTestId('aviso-de-repositorios-caidos')).toHaveTextContent('s3-dos')

    await screen.findByText('copia web')
    expect(within(filaDe('copia web')).getByText('Correcta')).toBeInTheDocument()

    EventSourceFalso.ultima().emitir(
      NOMBRE_DEL_EVENTO,
      eventoDePrueba({ execution_id: 'e2', job_id: 'j1', status: 'running', percentage: 42 }),
    )

    expect(within(filaDe('copia web')).getByText('En curso')).toBeInTheDocument()
    expect(screen.getAllByText('42%').length).toBeGreaterThan(0)
    unmount()
  })

  it('una tarea activa sin ejecuciones no se pinta como correcta', async () => {
    const { unmount } = montar()

    await screen.findByText('copia base')

    expect(within(filaDe('copia base')).getByText('Sin ejecuciones')).toBeInTheDocument()
    expect(within(filaDe('copia base')).queryByText('Correcta')).not.toBeInTheDocument()
    unmount()
  })

  it('muestra la salud persistida de los repositorios sin disparar ninguna comprobación', async () => {
    const fetch = instalarFetchFalso(manejadorBase)

    montar()

    const tabla = await screen.findByRole('table', { name: 'Salud de los repositorios' })
    expect(within(filaDe('s3-uno')).getByText('Correcto')).toBeInTheDocument()
    // El repositorio 2 nunca se comprobó: se pinta como desconocido, no como sano.
    expect(within(filaDe('s3-dos')).getByText('Desconocido')).toBeInTheDocument()

    // Cargar el Dashboard no comprueba nada contra los destinos.
    expect(fetch.a('/api/v1/repositories/health')).toHaveLength(0)
    expect(fetch.a('/api/v1/repositories/r1/health')).toHaveLength(0)
    expect(fetch.a('/api/v1/repositories/r2/health')).toHaveLength(0)
    expect(fetch.llamadas.every((llamada) => llamada.method === 'GET')).toBe(true)
    expect(tabla).toBeInTheDocument()
  })

  it('con un repositorio caído, el listado sigue enseñando a los sanos', async () => {
    // El listado del Dashboard no es todo-o-nada: un destino caído se nombra en
    // su fila y no borra la información de los que sí responden.
    const fetch = instalarFetchFalso(
      manejadorConRepositorios([
        repositorio({
          id: 'r1',
          name: 'sano',
          health: 'ok',
          health_checked_at: '2026-01-02T03:04:05Z',
        }),
        repositorio({
          id: 'r2',
          name: 'caido',
          health: 'inaccesible',
          health_detail: 'el destino no responde',
        }),
      ]),
    )

    montar()

    await screen.findByRole('table', { name: 'Salud de los repositorios' })

    const sano = filaDe('sano')
    const caido = filaDe('caido')
    // El caído se nombra, con su motivo…
    expect(within(caido).getByText('Inaccesible')).toBeInTheDocument()
    expect(within(caido).getByText('el destino no responde')).toBeInTheDocument()
    // …y el sano sigue ahí, con su estado y su fecha.
    expect(within(sano).getByText('Correcto')).toBeInTheDocument()
    expect(within(sano).getByText(/última comprobación/i)).toHaveTextContent('2026')
    // El resumen de arriba tampoco se sustituye por un error global.
    expect(screen.getByTestId('tarjeta-repositorios')).toBeInTheDocument()
    expect(screen.queryByText('No se pudo cargar el resumen')).not.toBeInTheDocument()
    // Y en ningún caso se ha lanzado una comprobación al cargar.
    expect(fetch.llamadas.every((llamada) => llamada.method === 'GET')).toBe(true)
  })
})
