import { useState } from 'react'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import { repositorio, tarea, target } from '../../../tests/fixtures'
import type { Job } from '../../services/api/types'
import { ModalDeTarea } from './ModalDeTarea'

vi.mock('../../api/contenedores', () => ({ listarContenedores: vi.fn(async () => []) }))

type Usuario = ReturnType<typeof userEvent.setup>

const TARGETS = [target({ id: 't1', name: 'web' })]
const REPOSITORIOS = [repositorio({ id: 'r1', name: 's3' })]

const GENERAL = 'Información general'
const CRON = 'Cron'
const PERSISTENCIA = 'Persistencia'

async function abrir(usuario: Usuario, pestana: string) {
  await usuario.click(screen.getByRole('tab', { name: pestana }))
}

/**
 * Arnés que reproduce el ciclo real de la pantalla de Tareas: abrir edición de
 * una fila, cerrar y abrir la de otra. La instancia de `ModalDeTarea` no se
 * desmonta entre filas, que es justo el escenario del hallazgo B1.
 */
function Arnes({ filas }: { filas: readonly Job[] }) {
  const [abierto, setAbierto] = useState(false)
  const [enEdicion, setEnEdicion] = useState<Job | null>(null)

  return (
    <>
      {filas.map((fila) => (
        <button
          key={fila.id}
          type="button"
          onClick={() => {
            setEnEdicion(fila)
            setAbierto(true)
          }}
        >
          {`Editar ${fila.id}`}
        </button>
      ))}
      <ModalDeTarea
        abierto={abierto}
        tarea={enEdicion}
        targets={TARGETS}
        repositorios={REPOSITORIOS}
        onCerrar={() => setAbierto(false)}
        onGuardado={() => setAbierto(false)}
      />
    </>
  )
}

function montarArnes(filas: readonly Job[]) {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={cliente}>
      <Arnes filas={filas} />
    </QueryClientProvider>,
  )
}

function montar({ tareaEditada = null }: { tareaEditada?: ReturnType<typeof tarea> | null } = {}) {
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

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ModalDeTarea', () => {
  it('el alta envía el cuerpo del contrato y avisa de la tarea creada', async () => {
    const usuario = userEvent.setup()
    const creada = tarea({ id: 'j9', target_id: 't1', repository_id: 'r1' })
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') return { status: 201, data: creada }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    const { onGuardado, onCerrar } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(onGuardado).toHaveBeenCalledWith(creada))

    const alta = fetch.a('/api/v1/jobs').find((llamada) => llamada.method === 'POST')
    expect(alta?.cuerpo).toEqual({
      name: 'copia nocturna',
      target_id: 't1',
      repository_id: 'r1',
      cron_expression: '0 0 3 * * *',
      keep_daily: 7,
      keep_weekly: 4,
      keep_monthly: 6,
      enabled: true,
      stop_containers: [],
    })
    expect(onCerrar).toHaveBeenCalled()
  })

  it('no envía una tarea con la retención a 0/0/0 y lo explica', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    montar({ tareaEditada: tarea({ id: 'j1', target_id: 't1', repository_id: 'r1' }) })

    await screen.findByRole('dialog')
    await abrir(usuario, PERSISTENCIA)
    for (const etiqueta of ['Diarias', 'Semanales', 'Mensuales']) {
      const campo = screen.getByRole('spinbutton', { name: etiqueta })
      await usuario.clear(campo)
      await usuario.type(campo, '0')
    }

    await abrir(usuario, GENERAL)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(
      await screen.findByText(/al menos una regla de retención tiene que conservar algo/i),
    ).toBeInTheDocument()
    expect(fetch.llamadas).toHaveLength(0)
  })

  it('un 400 que cita `cron_expression` se pinta junto a ese campo y no cierra el modal', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs' && method === 'POST'
        ? {
            status: 400,
            // El mensaje real del backend, que cita el campo entre backticks.
            message:
              'el campo `cron_expression` no es una expresión cron válida: formato no válido',
          }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    const { onCerrar, onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(await screen.findByText(/no es una expresión cron válida/i)).toBeInTheDocument()
    await abrir(usuario, CRON)
    // El rechazo del cron se señala en el cron, no en el nombre.
    const itemNombre = screen.getByRole('textbox', { name: 'Nombre' }).closest('.ant-form-item')
    expect(
      within(itemNombre as HTMLElement).queryByText(/no es una expresión cron válida/i),
    ).not.toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(onCerrar).not.toHaveBeenCalled()
    expect(onGuardado).not.toHaveBeenCalled()
  })

  it('un 400 que cita `repository_id` lo asocia al campo y activa «Información general»', async () => {
    const usuario = userEvent.setup()
    // El mensaje menciona la palabra «name», pero el campo que cita —el que va
    // entre backticks— es otro: no puede repartirse al campo «Nombre».
    const mensaje = 'el campo `repository_id` no apunta a ningún repositorio con ese name'
    instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs' && method === 'POST'
        ? { status: 400, message: mensaje }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    const { onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await abrir(usuario, CRON)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(screen.getByRole('tab', { name: /Información general/ })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    const itemRepositorio = screen
      .getByRole('combobox', { name: 'Repositorio' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(itemRepositorio).findByText(/repository_id/)).toBeInTheDocument()
    const itemNombre = screen
      .getByRole('textbox', { name: 'Nombre' })
      .closest('.ant-form-item') as HTMLElement
    expect(within(itemNombre).queryByText(/repository_id/)).not.toBeInTheDocument()
    // El nombre y la selección siguen ahí: el operador corrige sin volver a empezar.
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia nocturna')
    expect(screen.getByRole('combobox', { name: 'Target' })).toBeInTheDocument()
    expect(onGuardado).not.toHaveBeenCalled()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('un 400 que nombra `target_id` lo asocia al campo desde «Cron»', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs' && method === 'POST'
        ? { status: 400, message: 'el campo `target_id` no existe' }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await abrir(usuario, CRON)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(screen.getByRole('tab', { name: /Información general/ })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    const itemTarget = screen
      .getByRole('combobox', { name: 'Target' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(itemTarget).findByText(/target_id/)).toBeInTheDocument()
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia nocturna')
  })

  it('un 400 que nombra `name` se señala en el campo «Nombre», no en el cron', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs' && method === 'POST'
        ? { status: 400, message: 'el campo `name` es obligatorio: falta el nombre de la tarea' }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    const { onCerrar } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    const itemNombre = screen
      .getByRole('textbox', { name: 'Nombre' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(itemNombre).findByText(/falta el nombre/i)).toBeInTheDocument()

    await abrir(usuario, CRON)
    const itemCron = screen
      .getByRole('textbox', { name: 'Expresión cron' })
      .closest('.ant-form-item') as HTMLElement
    expect(within(itemCron).queryByText(/falta el nombre/i)).not.toBeInTheDocument()
    expect(onCerrar).not.toHaveBeenCalled()
  })

  it('un 409 del nombre duplicado se muestra junto al campo «Nombre» y no cierra el modal', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs' && method === 'POST'
        ? { status: 409, message: 'el campo `name` ya está en uso: elige otro nombre para la tarea' }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    const { onCerrar, onGuardado } = montar()

    await screen.findByRole('dialog')
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    const itemNombre = screen
      .getByRole('textbox', { name: 'Nombre' })
      .closest('.ant-form-item') as HTMLElement
    expect(await within(itemNombre).findByText(/ya está en uso/i)).toBeInTheDocument()
    // El formulario no se cierra: el operador corrige el nombre ahí mismo.
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(onCerrar).not.toHaveBeenCalled()
    expect(onGuardado).not.toHaveBeenCalled()
  })

  it('al editar carga los datos de la fila y envía un PUT con el mismo id', async () => {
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
    const fetch = instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs/j7' && method === 'PUT'
        ? { status: 200, data: original }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    montar({ tareaEditada: original })

    await screen.findByRole('dialog')
    await abrir(usuario, CRON)
    expect(screen.getByRole('textbox', { name: 'Expresión cron' })).toHaveValue('5 4 3 * * *')
    await abrir(usuario, PERSISTENCIA)
    expect(screen.getByRole('spinbutton', { name: 'Diarias' })).toHaveValue('1')

    await abrir(usuario, GENERAL)
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(fetch.a('/api/v1/jobs/j7')).toHaveLength(1))
    expect(fetch.a('/api/v1/jobs/j7')[0]?.method).toBe('PUT')
  })

  it('al cerrar y editar otra fila, el formulario muestra los valores de la nueva fila', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    const fila1 = tarea({
      id: 'j1',
      target_id: 't1',
      repository_id: 'r1',
      cron_expression: '1 1 1 * * *',
      keep_daily: 1,
    })
    const fila2 = tarea({
      id: 'j2',
      target_id: 't1',
      repository_id: 'r1',
      cron_expression: '2 2 2 * * *',
      keep_daily: 2,
    })

    montarArnes([fila1, fila2])

    // Editar la fila 1: se cambia un campo para que el estado quede "sucio".
    await usuario.click(screen.getByRole('button', { name: 'Editar j1' }))
    await abrir(usuario, CRON)
    const cron1 = await screen.findByRole('textbox', { name: 'Expresión cron' })
    await usuario.clear(cron1)
    await usuario.type(cron1, '9 9 9 * * *')

    // Cerrar y abrir la edición de la fila 2: el formulario arranca en la
    // pestaña por defecto, sin arrastrar la pestaña de la fila anterior.
    await usuario.click(screen.getByRole('button', { name: 'Cancelar' }))
    await usuario.click(screen.getByRole('button', { name: 'Editar j2' }))
    expect(screen.getByRole('tab', { name: GENERAL })).toHaveAttribute('aria-selected', 'true')
    await abrir(usuario, CRON)

    expect(await screen.findByRole('textbox', { name: 'Expresión cron' })).toHaveValue('2 2 2 * * *')
    await abrir(usuario, PERSISTENCIA)
    expect(screen.getByRole('spinbutton', { name: 'Diarias' })).toHaveValue('2')
  })

  it('el campo «Nombre» es obligatorio y viaja en el alta', async () => {
    const usuario = userEvent.setup()
    const creada = tarea({ id: 'j9', target_id: 't1', repository_id: 'r1', name: 'copia nocturna' })
    const fetch = instalarFetchFalso(({ ruta, method }) => {
      if (ruta === '/api/v1/jobs' && method === 'POST') return { status: 201, data: creada }
      throw new Error(`ruta inesperada: ${method} ${ruta}`)
    })

    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')

    // El campo existe, es de texto y arranca vacío; y es obligatorio.
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('')

    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), 'copia nocturna')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(fetch.a('/api/v1/jobs')).toHaveLength(1))
    expect(fetch.a('/api/v1/jobs')[0]?.cuerpo).toMatchObject({ name: 'copia nocturna' })
  })

  it('sin nombre, el alta no se envía y lo explica', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')

    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('')

    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    // Una tarea sin nombre ya no es un estado válido: el formulario lo impide.
    expect(await screen.findByText(/el nombre es obligatorio/i)).toBeInTheDocument()
    expect(fetch.llamadas).toHaveLength(0)
  })

  it('al editar, el nombre de la fila se precarga y viaja en el PUT', async () => {
    const usuario = userEvent.setup()
    const original = tarea({
      id: 'j7',
      target_id: 't1',
      repository_id: 'r1',
      name: 'copia nocturna',
    })
    const fetch = instalarFetchFalso(({ ruta, method }) =>
      ruta === '/api/v1/jobs/j7' && method === 'PUT'
        ? { status: 200, data: original }
        : (() => {
            throw new Error(`ruta inesperada: ${method} ${ruta}`)
          })(),
    )

    montar({ tareaEditada: original })

    await screen.findByRole('dialog')
    expect(screen.getByRole('textbox', { name: 'Nombre' })).toHaveValue('copia nocturna')

    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    await waitFor(() => expect(fetch.a('/api/v1/jobs/j7')).toHaveLength(1))
    expect(fetch.a('/api/v1/jobs/j7')[0]?.cuerpo).toMatchObject({ name: 'copia nocturna' })
  })

  it('un nombre borrado con «allowClear» bloquea el alta en vez de enviarla sin nombre', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')

    const nombre = screen.getByRole('textbox', { name: 'Nombre' })
    await usuario.type(nombre, 'copia nocturna')

    // La cruz de `allowClear` deja el campo en blanco —`rc-input` escribe `''`—,
    // y un campo vacío no es un nombre válido: el alta no sale.
    await usuario.click(screen.getByRole('button', { name: 'close-circle' }))
    expect(nombre).toHaveValue('')

    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(await screen.findByText(/el nombre es obligatorio/i)).toBeInTheDocument()
    expect(fetch.llamadas).toHaveLength(0)
  })

  it('un nombre de solo espacios no se envía', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    montar()

    await screen.findByRole('dialog')
    await elegir(usuario, 'Target', 'web')
    await elegir(usuario, 'Repositorio', 's3')

    // Unos espacios no son un nombre: el formulario los rechaza antes de salir.
    await usuario.type(screen.getByRole('textbox', { name: 'Nombre' }), '   ')
    await usuario.click(screen.getByRole('button', { name: 'Guardar' }))

    expect(await screen.findByText(/el nombre es obligatorio/i)).toBeInTheDocument()
    expect(fetch.llamadas).toHaveLength(0)
  })
})
