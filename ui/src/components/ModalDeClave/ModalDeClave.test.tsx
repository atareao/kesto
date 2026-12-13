import { useState } from 'react'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import type { RespuestaSimulada } from '../../../tests/fetchDePrueba'
import { ModalDeClave } from './ModalDeClave'

function montar(abierto = true) {
  const cliente = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  })
  const alCerrar = vi.fn()
  const alCreada = vi.fn()
  const vista = render(
    <QueryClientProvider client={cliente}>
      <ModalDeClave abierto={abierto} alCerrar={alCerrar} alCreada={alCreada} />
    </QueryClientProvider>,
  )
  return { ...vista, alCerrar, alCreada }
}

const EMITIDA = {
  id: 'k1',
  name: 'agente-opencode',
  scopes: ['read', 'run'],
  token: 'kesto-token-secreto-una-vez',
  created_at: '2026-01-02T03:04:05Z',
  expires_at: null,
}

beforeEach(() => {
  vi.unstubAllGlobals()
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: vi.fn().mockResolvedValue(undefined) },
  })
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('ModalDeClave', () => {
  it('no envía la petición si falta el nombre o no hay ningún scope', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    const { unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    // Quita el scope por defecto si lo hubiera y deja el nombre vacío: valida.
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(await within(dialogo).findByText('Escribe un nombre.')).toBeInTheDocument()
    expect(fetch.a('/api/v1/tokens')).toHaveLength(0)
    unmount()
  })

  it('rechaza una caducidad con formato válido pero en el pasado', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => {
      throw new Error('no debería llamarse a fetch')
    })

    const { unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'clave-pasada')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.type(within(dialogo).getByLabelText(/caducidad/i), '2000-01-01T00:00:00Z')
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(
      await within(dialogo).findByText('La fecha de caducidad tiene que ser futura.'),
    ).toBeInTheDocument()
    expect(fetch.a('/api/v1/tokens')).toHaveLength(0)
    unmount()
  })

  it('da de alta la clave y muestra el token y el snippet MCP una sola vez; al cerrar avisa solo el nombre', async () => {
    const usuario = userEvent.setup()
    const fetch = instalarFetchFalso(() => ({ status: 201, data: EMITIDA }))

    const { alCerrar, alCreada, unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-opencode')
    // Marca los dos scopes.
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.click(within(dialogo).getByLabelText(/consultar y lanzar copias/i))
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    await waitFor(() => {
      expect(fetch.a('/api/v1/tokens')).toHaveLength(1)
    })
    const llamada = fetch.a('/api/v1/tokens')[0]
    expect(llamada?.method).toBe('POST')
    expect(llamada?.cuerpo).toMatchObject({
      name: 'agente-opencode',
      scopes: ['read', 'run'],
    })

    // El token en claro aparece en la vista de éxito.
    expect(await screen.findByDisplayValue('kesto-token-secreto-una-vez')).toBeInTheDocument()
    expect(screen.getByText(/no se volverá a mostrar/i)).toBeInTheDocument()

    // El snippet MCP trae la URL del origen y el token.
    const snippet = screen.getByLabelText('Fragmento MCP')
    expect((snippet as HTMLTextAreaElement).value).toContain('kesto-mcp')
    expect((snippet as HTMLTextAreaElement).value).toContain('KESTO_URL')
    expect((snippet as HTMLTextAreaElement).value).toContain('KESTO_API_TOKEN')
    expect((snippet as HTMLTextAreaElement).value).toContain('kesto-token-secreto-una-vez')
    expect((snippet as HTMLTextAreaElement).value).toContain(window.location.origin)

    // Al cerrar, el padre solo recibe el nombre: el token no sale del modal.
    await usuario.click(screen.getByRole('button', { name: 'Cerrar' }))
    expect(alCreada).toHaveBeenCalledTimes(1)
    expect(alCreada).toHaveBeenCalledWith('agente-opencode')
    expect(alCerrar).toHaveBeenCalled()
    unmount()
  })

  it('copia el token al portapapeles', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => ({ status: 201, data: EMITIDA }))
    const escribir = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: escribir },
    })

    const { unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-opencode')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    await screen.findByDisplayValue('kesto-token-secreto-una-vez')
    await usuario.click(screen.getByRole('button', { name: 'Copiar token' }))

    expect(escribir).toHaveBeenCalledWith('kesto-token-secreto-una-vez')
    unmount()
  })

  it('tras crear, al cerrar y reabrir, el token y el snippet ya no están visibles', async () => {
    const usuario = userEvent.setup()
    instalarFetchFalso(() => ({ status: 201, data: EMITIDA }))

    function Arnes() {
      const [abierto, setAbierto] = useState(true)
      const [cliente] = useState(
        () =>
          new QueryClient({
            defaultOptions: {
              queries: { retry: false, gcTime: 0 },
              mutations: { retry: false },
            },
          }),
      )
      return (
        <>
          <button type="button" onClick={() => setAbierto(true)}>
            Abrir
          </button>
          <QueryClientProvider client={cliente}>
            <ModalDeClave abierto={abierto} alCerrar={() => setAbierto(false)} alCreada={() => {}} />
          </QueryClientProvider>
        </>
      )
    }

    const { unmount } = render(<Arnes />)

    let dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-opencode')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(await screen.findByDisplayValue('kesto-token-secreto-una-vez')).toBeInTheDocument()
    await usuario.click(screen.getByRole('button', { name: 'Cerrar' }))

    // Al reabrir, la vista de éxito ya no está: el estado emitido se descartó
    // al cerrar y lo que se ve es el formulario vacío. (Antd conserva el nodo
    // del modal cerrado en jsdom, así que la ausencia se afirma tras reabrir.)
    await usuario.click(screen.getByRole('button', { name: 'Abrir' }))
    dialogo = await screen.findByRole('dialog')
    expect(within(dialogo).queryByDisplayValue('kesto-token-secreto-una-vez')).not.toBeInTheDocument()
    expect(within(dialogo).queryByLabelText('Fragmento MCP')).not.toBeInTheDocument()
    expect(within(dialogo).getByLabelText('Nombre')).toHaveValue('')
    unmount()
  })

  it('un fallo de la API muestra el error y el formulario sigue usable', async () => {
    const usuario = userEvent.setup()
    let peticiones = 0
    const fetch = instalarFetchFalso(() => {
      peticiones += 1
      if (peticiones === 1) {
        return { status: 500, message: 'la base de datos no responde' }
      }
      return { status: 201, data: { ...EMITIDA, name: 'agente-reintento' } }
    })

    const { unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-fallido')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(await within(dialogo).findByText('la base de datos no responde')).toBeInTheDocument()
    expect(within(dialogo).getByLabelText('Nombre')).toHaveValue('agente-fallido')
    expect(within(dialogo).queryByDisplayValue('kesto-token-secreto-una-vez')).not.toBeInTheDocument()

    // El formulario sigue usable: se puede corregir y volver a enviar.
    await usuario.clear(within(dialogo).getByLabelText('Nombre'))
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-reintento')
    await usuario.click(within(dialogo).getByRole('button', { name: 'Crear clave' }))

    expect(await screen.findByDisplayValue('kesto-token-secreto-una-vez')).toBeInTheDocument()
    expect(fetch.a('/api/v1/tokens')).toHaveLength(2)
    unmount()
  })

  it('no dispara dos POST si se pulsa dos veces mientras la creación está en curso', async () => {
    const usuario = userEvent.setup()
    let resolver: ((respuesta: RespuestaSimulada) => void) | undefined
    const fetch = instalarFetchFalso(
      () =>
        new Promise<RespuestaSimulada>((resolve) => {
          resolver = resolve
        }),
    )

    const { unmount } = montar()

    const dialogo = await screen.findByRole('dialog')
    await usuario.type(within(dialogo).getByLabelText('Nombre'), 'agente-doble')
    await usuario.click(within(dialogo).getByLabelText(/consultar \(solo lectura\)/i))

    const boton = within(dialogo).getByRole('button', { name: 'Crear clave' })
    // Disparo doble a bajo nivel para reproducir el doble envío aunque el botón
    // quede deshabilitado por `confirmLoading` tras el primer click.
    fireEvent.click(boton)
    fireEvent.click(boton)

    await waitFor(() => {
      expect(fetch.a('/api/v1/tokens')).toHaveLength(1)
    })

    if (resolver === undefined) throw new Error('la petición no llegó a quedar pendiente')
    resolver({ status: 201, data: { ...EMITIDA, name: 'agente-doble' } })

    expect(await screen.findByDisplayValue('kesto-token-secreto-una-vez')).toBeInTheDocument()
    expect(fetch.a('/api/v1/tokens')).toHaveLength(1)
    unmount()
  })
})
