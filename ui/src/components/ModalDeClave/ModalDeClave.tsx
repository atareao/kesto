import { useImperativeHandle, useRef, useState } from 'react'
import type { Ref } from 'react'
import { Alert, Button, Checkbox, Form, Input, Modal, Space, Typography } from 'antd'
import type { FormInstance } from 'antd'
import { useCrearClave } from '../../hooks/useClavesApi'
import type { AltaClaveApi, ClaveEmitida, ScopeDeClave } from '../../services/api/types'
import { mensajeDeError } from '../../services/errores'

/** Valores del formulario de alta de una clave API. */
export interface ValoresDeClave {
  name: string
  scopes: ScopeDeClave[]
  expires_at?: string
}

export interface PropsDeModalDeClave {
  abierto: boolean
  alCerrar: () => void
  /**
   * Se avisa al cerrar el modal tras una emisión: la clave ya está en el
   * listado y el padre puede enseñar el aviso. Solo viaja el nombre: el
   * token no sale del modal y para entonces ya se ha descartado.
   */
  alCreada: (nombre: string) => void
}

interface PropsDelFormularioDeClave {
  formulario: Ref<FormInstance<ValoresDeClave>>
}

/** La forma mínima de un RFC 3339 en UTC o con desplazamiento. */
const FORMA_RFC3339 = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/

function copiarAlPortapapeles(): (texto: string) => Promise<void> {
  return async (texto: string) => {
    await navigator.clipboard.writeText(texto)
  }
}

/**
 * El formulario, dueño de su propia instancia (`Form.useForm`).
 *
 * Se pinta con `key` por apertura: cada vez que el modal se abre estrena
 * instancia, así que ningún valor de la emisión anterior sobrevive al cierre.
 */
function FormularioDeClave({ formulario }: PropsDelFormularioDeClave) {
  const [form] = Form.useForm<ValoresDeClave>()
  useImperativeHandle(formulario, () => form, [form])

  return (
    <Form form={form} layout="vertical" requiredMark initialValues={{ name: '', scopes: [] }}>
      <Form.Item
        label="Nombre"
        name="name"
        rules={[
          { required: true, whitespace: true, message: 'Escribe un nombre.' },
          { max: 120, message: 'El nombre no puede superar los 120 caracteres.' },
        ]}
      >
        {/* Mismo tope que la API: un `name` de más de 120 caracteres es un `400`. */}
        <Input placeholder="p. ej. agente-opencode" maxLength={120} />
      </Form.Item>

      <Form.Item
        label="Permisos"
        name="scopes"
        extra="Ningún token restaura ni borra: el permiso `run` incluye el de lectura."
        rules={[
          {
            validator: (_regla, valor: ScopeDeClave[] | undefined) =>
              valor !== undefined && valor.length >= 1
                ? Promise.resolve()
                : Promise.reject(new Error('Marca al menos un permiso.')),
          },
        ]}
      >
        <Checkbox.Group>
          <Space direction="vertical">
            <Checkbox value="read">read · consultar (solo lectura)</Checkbox>
            <Checkbox value="run">
              run · consultar y lanzar copias (incluye la lectura; ningún token restaura ni
              borra)
            </Checkbox>
          </Space>
        </Checkbox.Group>
      </Form.Item>

      <Form.Item
        label="Caducidad (opcional)"
        name="expires_at"
        extra="En formato RFC 3339, p. ej. 2027-01-02T03:04:05Z. Déjala vacía para que no caduque."
        rules={[
          {
            validator: (_regla, valor: string | undefined) => {
              if (valor === undefined || valor.trim() === '') return Promise.resolve()
              const texto = valor.trim()
              if (!FORMA_RFC3339.test(texto) || Number.isNaN(Date.parse(texto))) {
                return Promise.reject(
                  new Error('Escribe una fecha RFC 3339 válida, p. ej. 2027-01-02T03:04:05Z.'),
                )
              }
              if (Date.parse(texto) <= Date.now()) {
                return Promise.reject(
                  new Error('La fecha de caducidad tiene que ser futura.'),
                )
              }
              return Promise.resolve()
            },
          },
        ]}
      >
        <Input placeholder="2027-01-02T03:04:05Z" />
      </Form.Item>
    </Form>
  )
}

/** El fragmento MCP para opencode, con el origen actual como `KESTO_URL`. */
function fragmentoMcp(token: string): string {
  const origen = typeof window === 'undefined' ? '' : window.location.origin
  return JSON.stringify(
    {
      mcp: {
        kesto: {
          type: 'local',
          command: ['kesto-mcp'],
          environment: { KESTO_URL: origen, KESTO_API_TOKEN: token },
        },
      },
    },
    null,
    2,
  )
}

/**
 * Alta de una clave API.
 *
 * El token en claro solo vive en el estado local de este modal, en la vista de
 * éxito que sigue a la creación: nunca se guarda en `localStorage` ni en
 * caché, y al cerrar el modal se descarta. El listado no lo trae nunca.
 */
export function ModalDeClave({ abierto, alCerrar, alCreada }: PropsDeModalDeClave) {
  const formularioRef = useRef<FormInstance<ValoresDeClave>>(null)
  const enviandoRef = useRef(false)
  const [apertura, setApertura] = useState(0)
  const [emitida, setEmitida] = useState<ClaveEmitida | null>(null)
  const [errorGeneral, setErrorGeneral] = useState<string | null>(null)
  const [mensajeDeCopia, setMensajeDeCopia] = useState<string | null>(null)
  const crear = useCrearClave()

  const cerrar = () => {
    const claveEmitida = emitida
    enviandoRef.current = false
    // El token se descarta al cerrar: es la única copia que había.
    setEmitida(null)
    setErrorGeneral(null)
    setMensajeDeCopia(null)
    setApertura((n) => n + 1)
    if (claveEmitida !== null) alCreada(claveEmitida.name)
    alCerrar()
  }

  const alCopiar = async (texto: string, mensaje: string) => {
    setMensajeDeCopia(null)
    try {
      await copiarAlPortapapeles()(texto)
      setMensajeDeCopia(mensaje)
    } catch {
      setMensajeDeCopia('No se pudo copiar automáticamente; cópialo a mano.')
    }
  }

  const alCrear = async () => {
    if (crear.isPending || emitida !== null || enviandoRef.current) return
    enviandoRef.current = true
    setErrorGeneral(null)

    const form = formularioRef.current
    if (form === null) {
      enviandoRef.current = false
      return
    }

    let valores: ValoresDeClave
    try {
      valores = await form.validateFields()
    } catch {
      enviandoRef.current = false
      return
    }

    const cuerpo: AltaClaveApi = { name: valores.name.trim(), scopes: valores.scopes }
    if (valores.expires_at !== undefined && valores.expires_at.trim() !== '') {
      cuerpo.expires_at = valores.expires_at.trim()
    }

    try {
      const creada = await crear.mutateAsync(cuerpo)
      setMensajeDeCopia(null)
      setEmitida(creada)
    } catch (error) {
      enviandoRef.current = false
      setErrorGeneral(mensajeDeError(error))
    }
  }

  return (
    <Modal
      open={abierto}
      title="Nueva clave API"
      okText="Crear clave"
      cancelText="Cancelar"
      confirmLoading={crear.isPending}
      onOk={() => void alCrear()}
      onCancel={cerrar}
      destroyOnHidden
      footer={
        emitida === null ? undefined : (
          <Button type="primary" onClick={cerrar}>
            Cerrar
          </Button>
        )
      }
    >
      {errorGeneral !== null && (
        <Alert type="error" showIcon message={errorGeneral} style={{ marginBottom: 16 }} />
      )}

      {emitida !== null ? (
        <Space direction="vertical" size="middle" style={{ width: '100%' }}>
          <Alert
            type="warning"
            showIcon
            message="Cópiala ahora: no se volverá a mostrar"
            description="El token solo se enseña esta vez; guárdalo en el gestor de secretos de tu agente."
          />

          <div>
            <Typography.Text strong id="etiqueta-del-token">
              Token de la clave API
            </Typography.Text>
            <Space.Compact style={{ width: '100%', marginTop: 8 }}>
              <Input
                aria-labelledby="etiqueta-del-token"
                readOnly
                value={emitida.token}
                style={{ fontFamily: 'monospace' }}
              />
              <Button onClick={() => void alCopiar(emitida.token, 'Token copiado.')}>
                Copiar token
              </Button>
            </Space.Compact>
          </div>

          <div>
            <Typography.Text strong id="etiqueta-del-fragmento-mcp">
              Fragmento MCP para opencode
            </Typography.Text>
            <Input.TextArea
              aria-labelledby="etiqueta-del-fragmento-mcp"
              aria-label="Fragmento MCP"
              readOnly
              rows={8}
              value={fragmentoMcp(emitida.token)}
              style={{ marginTop: 8, fontFamily: 'monospace' }}
            />
            <Button
              style={{ marginTop: 8 }}
              onClick={() => void alCopiar(fragmentoMcp(emitida.token), 'Fragmento copiado.')}
            >
              Copiar snippet MCP
            </Button>
          </div>

          {mensajeDeCopia !== null && (
            <Typography.Text aria-live="polite">{mensajeDeCopia}</Typography.Text>
          )}
        </Space>
      ) : (
        <FormularioDeClave key={apertura} formulario={formularioRef} />
      )}
    </Modal>
  )
}
