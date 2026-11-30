import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import { repositorio, tarea, target } from '../../../tests/fixtures'
import { ModalDeTarea } from './ModalDeTarea'

vi.mock('../../api/contenedores', () => ({ listarContenedores: vi.fn(async () => []) }))

const TARGETS = [target({ id: 't1', name: 'web' })]
const REPOSITORIOS = [repositorio({ id: 'r1', name: 's3' })]

const GENERAL = 'Información general'
const CRON = 'Cron'
const PERSISTENCIA = 'Persistencia'

function montar({ tareaEditada = null }: { tareaEditada?: ReturnType<typeof tarea> | null } = {}) {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  })
  const onGuardado = vi.fn()
  render(
    <QueryClientProvider client={cliente}>
      <ModalDeTarea
        abierto
        tarea={tareaEditada}
        targets={TARGETS}
        repositorios={REPOSITORIOS}
        onCerrar={vi.fn()}
        onGuardado={onGuardado}
      />
    </QueryClientProvider>,
  )
  return { onGuardado }
}

async function abrir(usuario: ReturnType<typeof userEvent.setup>, pestana: string) {
  await usuario.click(screen.getByRole('tab', { name: new RegExp(pestana) }))
}

function activa(pestana: string) {
  // El tab enfocado añade un `aria-live` con «Tab 2 of 3», que cambia su nombre accesible.
  expect(screen.getByRole('tab', { name: new RegExp(pestana) })).toHaveAttribute(
    'aria-selected',
    'true',
  )
}

async function elegir(usuario: ReturnType<typeof userEvent.setup>, etiqueta: string, opcion: string) {
  await usuario.click(screen.getByRole('combobox', { name: etiqueta }))
  await usuario.click(await screen.findByTitle(opcion))
}

afterEach(() => vi.unstubAllGlobals())

describe('ModalDeTarea — pestañas', () => {
  it('muestra nombre y activación fuera de tres pestañas, con «Información general» activa', async () => {
    montar()

    await screen.findByRole('dialog')
    const nombre = screen.getByRole('textbox', { name: 'Nombre' })
    expect(nombre).toBeInTheDocument()
    expect(screen.getByRole('switch')).toBeInTheDocument()
    expect(screen.getAllByRole('tab').map((pestana) => pestana.textContent)).toEqual([
      GENERAL,
      CRON,
      PERSISTENCIA,
    ])
    activa(GENERAL)
    expect(screen.getByRole('tabpanel', { name: GENERAL })).not.toContainElement(nombre)
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toBeInTheDocument()
  })

  it('conserva los valores de las tres pestañas y envía el mismo payload', async () => {
    const usuario = userEvent.setup()
    const original = tarea({
      id: 'j7',
      target_id: 't1',
      repository_id: 'r1',
      cron_expression: '5 4 3 * * *',
      keep_daily: 1,
      keep_weekly: 2,
      keep_monthly: 3,
    })
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs/j7' && method === 'PUT') return { status: 200, data: original }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })
    const { onGuardado } = montar({ tareaEditada: original })

    await screen.findByRole('dialog')
    await usuario.clear(screen.getByRole('textbox', { name: 'Nombre' }))
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia con pestañas')

    await abrir(usuario, CRON)
    const cron = screen.getByRole('textbox', { name: 'Expresión cron' })
    await usuario.clear(cron)
    await usuario.type(cron, '8 7 6 * * *')

    await abrir(usuario, PERSISTENCIA)
    const diarias = screen.getByRole('spinbutton', { name: 'Diarias' })
    await usuario.clear(diarias)
    await usuario.type(diarias, '9')

    await abrir(usuario, GENERAL)
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia con pestañas')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(onGuardado).toHaveBeenCalled())
    expect(fetch.a('/api/v1/jobs/j7')[0]?.cuerpo).toEqual({
      name: 'copia con pestañas',
      target_id: 't1',
      repository_id: 'r1',
      cron_expression: '8 7 6 * * *',
      keep_daily: 9,
      keep_weekly: 2,
      keep_monthly: 3,
      enabled: original.enabled,
      stop_containers: original.stop_containers,
    })
  })

  it('un error local en retención activa «Persistencia» aunque se guarde desde «Información general»', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })
    montar({
      tareaEditada: tarea({
        id: 'j1',
        target_id: 't1',
        repository_id: 'r1',
        keep_daily: 0,
        keep_weekly: 0,
        keep_monthly: 0,
      }),
    })

    await screen.findByRole('dialog')
    await abrir(usuario, PERSISTENCIA)
    for (const etiqueta of ['Diarias', 'Semanales', 'Mensuales']) {
      const campo = screen.getByRole('spinbutton', { name: etiqueta })
      await usuario.clear(campo)
      await usuario.type(campo, '0')
    }
    await abrir(usuario, GENERAL)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    activa(PERSISTENCIA)
    const item = screen
      .getByRole('spinbutton', { name: 'Diarias' })
      .closest('.ant-form-item') as HTMLElement
    await waitFor(async () =>
      expect(
        within(item).getByText(/al menos una regla de retención tiene que conservar algo/i),
      ).toBeInTheDocument(),
    )
  })

  it.each([400, 503])(
    'un %s que cita `stop_containers` desde «Cron» activa «Información general» sin perder cambios',
    async (status) => {
      const usuario = userEvent.setup()
      const mensaje = 'el campo `stop_containers` contiene un contenedor que ya no está en marcha'
      instalarFetchFalso(({ ruta, method }) => {
        if (ruta === '/api/v1/jobs' && method === 'POST') return { status, message: mensaje }
        throw new Error(`ruta inesperada: ${method} ${ruta}`)
      })
      montar()

      await screen.findByRole('dialog')
      await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia con pestañas')
      await elegir(usuario, 'Target', 'web')
      await elegir(usuario, 'Repositorio', 's3')
      await abrir(usuario, CRON)
      const cron = screen.getByRole('textbox', { name: 'Expresión cron' })
      await usuario.clear(cron)
      await usuario.type(cron, '7 7 7 * * *')
      await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

      activa(GENERAL)
      const item = screen
        .getByRole('combobox', { name: 'Contenedores a parar' })
        .closest('.ant-form-item') as HTMLElement
      await waitFor(async () =>
        expect(within(item).getByText(/ya no está en marcha/i)).toBeInTheDocument(),
      )
      expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia con pestañas')

      await abrir(usuario, CRON)
      expect(screen.getByRole('textbox', { name: 'Expresión cron' })).toHaveValue('7 7 7 * * *')
    },
  )

  it('errores simultáneos abren la pestaña oculta aunque el primero esté en la activa', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })
    montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia con pestañas')
    await abrir(usuario, CRON)
    await usuario.clear(screen.getByRole('textbox', { name: 'Expresión cron' }))
    await abrir(usuario, GENERAL)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    activa(CRON)
    const cron = screen
      .getByRole('textbox', { name: 'Expresión cron' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(cron).findByText(/escribe una expresión cron/i)).toBeInTheDocument()
    await abrir(usuario, GENERAL)
    const target = screen
      .getByRole('combobox', { name: 'Target' })
      .closest('.ant-form-item') as HTMLElement
    expect(within(target).getByText(/elige un target/i)).toBeInTheDocument()
  })

  it('un primer error sin pestaña (`name`) no oculta el error de la pestaña Cron', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })
    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await abrir(usuario, CRON)
    await usuario.clear(screen.getByRole('textbox', { name: 'Expresión cron' }))
    await abrir(usuario, GENERAL)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    activa(CRON)
    const cron = screen
      .getByRole('textbox', { name: 'Expresión cron' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(cron).findByText(/escribe una expresión cron/i)).toBeInTheDocument()
  })

  it('las flechas mueven el foco y Enter/Espacio abren la pestaña enfocada', async () => {
    const usuario = userEvent.setup()
    montar()

    await screen.findByRole('dialog')
    const general = screen.getByRole('tab', { name: /Información general/ })
    const cron = screen.getByRole('tab', { name: /Cron/ })
    const persistencia = screen.getByRole('tab', { name: /Persistencia/ })
    act(() => general.focus())
    await usuario.keyboard('{ArrowRight}')
    expect(cron).toHaveFocus()
    activa(GENERAL)
    await usuario.keyboard('{Enter}')
    activa(CRON)

    await usuario.keyboard('{ArrowRight}')
    expect(persistencia).toHaveFocus()
    await usuario.keyboard(' ')
    activa(PERSISTENCIA)

    await usuario.keyboard('{ArrowLeft}')
    expect(cron).toHaveFocus()
    await usuario.keyboard('{ArrowLeft}')
    expect(general).toHaveFocus()
  })
})
