import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { listarContenedores } from '../../api/contenedores'
import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import { repositorio, tarea, target } from '../../../tests/fixtures'
import type { Contenedor, Job } from '../../services/api/types'
import { ModalDeTarea } from './ModalDeTarea'

type Usuario = ReturnType<typeof userEvent.setup>

vi.mock('../../api/contenedores', () => ({ listarContenedores: vi.fn() }))

/** Catálogo del motor: solo `gitea` es un consumidor en marcha ofrecible. */
const CATALOGO: Contenedor[] = [
  { name: 'gitea', state: 'running', labels: {} },
  { name: 'gitea-db', state: 'running', labels: { 'io.kesto.backup-source': 'true' } },
  { name: 'kesto', state: 'running', labels: {} },
  { name: 'kesto-motor', state: 'running', labels: {} },
  { name: 'kesto-ipc-init', state: 'running', labels: {} },
  { name: 'traefik', state: 'exited', labels: {} },
]

const TARGETS = [
  target({ id: 't1', name: 'gitea-db', container_name: 'gitea-db' }),
  target({ id: 't2', name: 'Gitea app', container_name: 'gitea' }),
]
const REPOSITORIOS = [repositorio({ id: 'r1', name: 's3' })]

function montar({ tareaEditada = null }: { tareaEditada?: Job | null } = {}) {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  })
  const onCerrar = vi.fn()
  const onGuardado = vi.fn()

  render(
    <QueryClientProvider client={cliente}>
      <ModalDeTarea
        abierto
        tarea={tareaEditada}
        targets={TARGETS}
        repositorios={REPOSITORIOS}
        onCerrar={onCerrar}
        onGuardado={onGuardado}
      />
    </QueryClientProvider>,
  )

  return { onCerrar, onGuardado }
}

async function elegir(usuario: Usuario, etiqueta: string, opcion: string) {
  await usuario.click(screen.getByRole('combobox', { name: etiqueta }))
  await usuario.click(await screen.findByTitle(opcion))
}

async function seleccionarContenedor(usuario: Usuario, nombre: string) {
  const campo = screen.getByRole('combobox', { name: 'Contenedores a parar' })
  await usuario.click(campo)
  await usuario.type(campo, nombre)
  await usuario.click(await screen.findByTitle(nombre))
}

async function abrir(usuario: Usuario, pestana: string) {
  await usuario.click(screen.getByRole('tab', { name: pestana }))
}

beforeEach(() => {
  vi.mocked(listarContenedores).mockReset()
  vi.mocked(listarContenedores).mockResolvedValue(CATALOGO)
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ModalDeTarea — contenedores a parar', () => {
  it('seleccionar `gitea` para el target `gitea-db` envía stop_containers: ["gitea"]', async () => {
    const usuario = userEvent.setup()
    const creada = tarea({
      id: 'j9',
      target_id: 't1',
      repository_id: 'r1',
      stop_containers: ['gitea'],
    })
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') return { status: 201, data: creada }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia de gitea-db')
    await elegir(usuario, 'Target', 'gitea-db')
    await elegir(usuario, 'Repositorio', 's3')
    await seleccionarContenedor(usuario, 'gitea')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(onGuardado).toHaveBeenCalledWith(creada))
    expect(fetch.a('/api/v1/jobs')[0]?.cuerpo).toMatchObject({ stop_containers: ['gitea'] })
  })

  it('el selector no ofrece el target ni los contenedores de infraestructura', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'gitea-db')
    await usuario.click(screen.getByRole('combobox', { name: 'Contenedores a parar' }))

    // Antd deja montadas otras listas (`target_id`, `repository_id`): la de
    // contenedores se identifica por el `aria-controls` de su combobox.
    const opciones = await waitFor(() => {
      const lista = document.getElementById('stop_containers_list')
      if (lista === null) throw new Error('la lista de contenedores no se abrió')
      return lista
    })
    for (const excluido of ['gitea-db', 'kesto', 'kesto-motor', 'kesto-ipc-init']) {
      expect(within(opciones).queryByRole('option', { name: excluido })).not.toBeInTheDocument()
    }
    expect(within(opciones).queryByRole('option', { name: 'traefik' })).not.toBeInTheDocument()
    expect(within(opciones).getByRole('option', { name: 'gitea' })).toBeInTheDocument()
  })

  it('un 400 que cita stop_containers se pinta en el campo sin perder los demás cambios', async () => {
    const usuario = userEvent.setup()
    const mensaje = 'el campo `stop_containers` contiene un contenedor que ya no está en marcha'
    instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') return { status: 400, message: mensaje }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onCerrar, onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia de gitea-db')
    await elegir(usuario, 'Target', 'gitea-db')
    await elegir(usuario, 'Repositorio', 's3')
    await seleccionarContenedor(usuario, 'gitea')
    // Se guarda desde otra pestaña: el error tiene que traer la pestaña del campo.
    await abrir(usuario, 'Cron')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    const campo = screen
      .getByRole('combobox', { name: 'Contenedores a parar' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(campo).findByText(/ya no está en marcha/i)).toBeInTheDocument()
    // El nombre escrito y la selección siguen ahí: el operador corrige sin volver a empezar.
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia de gitea-db')
    expect(within(campo).getByText('gitea')).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(onCerrar).not.toHaveBeenCalled()
    expect(onGuardado).not.toHaveBeenCalled()
  })

  it('un 503 que cita stop_containers se asocia al campo, no al aviso general', async () => {
    const usuario = userEvent.setup()
    const mensaje =
      'el campo `stop_containers` no se pudo validar: el catálogo del motor no responde'
    instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') return { status: 503, message: mensaje }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onCerrar, onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia de gitea-db')
    await elegir(usuario, 'Target', 'gitea-db')
    await elegir(usuario, 'Repositorio', 's3')
    await seleccionarContenedor(usuario, 'gitea')
    await abrir(usuario, 'Cron')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    const campo = screen
      .getByRole('combobox', { name: 'Contenedores a parar' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(campo).findByText(/no se pudo validar/i)).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(onCerrar).not.toHaveBeenCalled()
    expect(onGuardado).not.toHaveBeenCalled()
  })

  it('si el catálogo falla, avisa fuera del selector, ofrece reintentar y no guarda', async () => {
    const usuario = userEvent.setup()
    vi.mocked(listarContenedores)
      .mockRejectedValueOnce(new Error('el motor no respondió'))
      .mockResolvedValue(CATALOGO)
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') {
        return {
          status: 201,
          data: tarea({ id: 'j9', target_id: 't1', repository_id: 'r1', stop_containers: ['gitea'] }),
        }
      }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onGuardado } = montar()

    await screen.findByRole('dialog')
    // El aviso se ve sin abrir el desplegable: no es un `notFoundContent` silencioso.
    expect(await screen.findByText(/no se pudo cargar el catálogo/i)).toBeInTheDocument()
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia de gitea-db')
    await elegir(usuario, 'Target', 'gitea-db')
    await elegir(usuario, 'Repositorio', 's3')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))
    expect(fetch.a('/api/v1/jobs')).toHaveLength(0)

    await usuario.click(screen.getByRole('button', { name: /reintentar/i }))
    await waitFor(() => expect(listarContenedores).toHaveBeenCalledTimes(2))
    await waitFor(() =>
      expect(screen.queryByText('No se pudo cargar el catálogo de contenedores.')).not.toBeInTheDocument(),
    )

    await seleccionarContenedor(usuario, 'gitea')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))
    await waitFor(() => expect(onGuardado).toHaveBeenCalled())
    expect(fetch.a('/api/v1/jobs')[0]?.cuerpo).toMatchObject({ stop_containers: ['gitea'] })
  })

  it('al cambiar el target se poda el contenedor que pasa a ser el target', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') {
        return { status: 201, data: tarea({ id: 'j9', target_id: 't2', repository_id: 'r1' }) }
      }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia de Gitea')
    await elegir(usuario, 'Target', 'gitea-db')
    await elegir(usuario, 'Repositorio', 's3')
    await seleccionarContenedor(usuario, 'gitea')

    const campo = screen
      .getByRole('combobox', { name: 'Contenedores a parar' })
      .closest('.ant-form-item') as HTMLElement
    expect(within(campo).getByText('gitea')).toBeInTheDocument()

    await elegir(usuario, 'Target', 'Gitea app')
    expect(within(campo).queryByText('gitea')).not.toBeInTheDocument()

    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))
    await waitFor(() => expect(onGuardado).toHaveBeenCalled())
    expect(fetch.a('/api/v1/jobs')[0]?.cuerpo).toMatchObject({ stop_containers: [] })
  })
})
