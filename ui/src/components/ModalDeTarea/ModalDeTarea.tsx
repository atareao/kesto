import { useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react'
import type { Ref } from 'react'
import { Alert, Button, Form, Input, InputNumber, Modal, Select, Space, Switch, Tabs } from 'antd'
import type { FormInstance, TabsProps } from 'antd'
import { ErrorDeApi } from '../../services/api/envelope'
import type { AltaJob, Contenedor, Job, Repository, Target } from '../../services/api/types'
import { mensajeDeError } from '../../services/errores'
import { CRON_POR_DEFECTO, GeneradorCron } from '../GeneradorCron/GeneradorCron'
import { useActualizarTarea, useCrearTarea } from '../../hooks/useTareas'
import { useContenedores } from '../../hooks/useContenedores'

/** Infraestructura de Kesto: nunca se para desde una tarea de copia. */
const CONTENEDORES_EXCLUIDOS = new Set(['kesto', 'kesto-motor', 'kesto-ipc-init'])

/** Valores del formulario, que coinciden con el cuerpo del alta. */
export interface ValoresDeTarea {
  /** El nombre, recortado al enviarlo; **obligatorio**: no vacío tras recortar. */
  name: string
  target_id: string
  repository_id: string
  cron_expression: string
  keep_daily: number
  keep_weekly: number
  keep_monthly: number
  enabled: boolean
  /** Nombres de contenedores a parar y reiniciar alrededor de la copia. */
  stop_containers: string[]
}

export interface PropsDeModalDeTarea {
  abierto: boolean
  /** Tarea a editar; `null` para un alta. */
  tarea: Job | null
  targets: readonly Target[]
  repositorios: readonly Repository[]
  onCerrar: () => void
  onGuardado: (tarea: Job) => void
}

/** Pestañas del formulario; la primera es la que se abre al entrar. */
type PestanaDeTarea = 'general' | 'cron' | 'persistencia'
const PESTANA_POR_DEFECTO: PestanaDeTarea = 'general'

/**
 * Un único plano campo → pestaña: lo usan los errores locales y los del API
 * para mostrar el mensaje donde el operador puede verlo y corregirlo.
 */
const PESTANA_POR_CAMPO: Readonly<Record<string, PestanaDeTarea>> = {
  target_id: 'general',
  repository_id: 'general',
  stop_containers: 'general',
  cron_expression: 'cron',
  keep_daily: 'persistencia',
  keep_weekly: 'persistencia',
  keep_monthly: 'persistencia',
}

/** Solo los campos del formulario pueden recibir un error en su `Form.Item`. */
function esCampoDeTarea(campo: string): campo is keyof ValoresDeTarea {
  return Object.prototype.hasOwnProperty.call(PESTANA_POR_CAMPO, campo)
}

/** Valores de un alta: todos los días a las 03:00 y retención 7/4/6. */
const VALORES_POR_DEFECTO: ValoresDeTarea = {
  name: '',
  target_id: '',
  repository_id: '',
  cron_expression: CRON_POR_DEFECTO,
  keep_daily: 7,
  keep_weekly: 4,
  keep_monthly: 6,
  enabled: true,
  stop_containers: [],
}

function valoresDe(tarea: Job): ValoresDeTarea {
  return {
    // El contrato ya no admite `null`, pero un panel que hable con un backend
    // anterior todavía puede recibirlo: `Input` no acepta `null` y el campo
    // arranca vacío, que el `required` del formulario no dejará guardar.
    name: tarea.name ?? '',
    target_id: tarea.target_id,
    repository_id: tarea.repository_id,
    cron_expression: tarea.cron_expression,
    keep_daily: tarea.keep_daily,
    keep_weekly: tarea.keep_weekly,
    keep_monthly: tarea.keep_monthly,
    enabled: tarea.enabled,
    // Un backend anterior puede no publicar la clave: el alta la manda vacía.
    stop_containers: tarea.stop_containers ?? [],
  }
}

/**
 * Convierte los valores del formulario en el cuerpo del alta y de la edición.
 *
 * El nombre es **obligatorio** y viaja **siempre**, recortado: el formulario ya
 * ha impedido el envío si queda vacío, así que la clave no se omite en ningún
 * caso y el servidor nunca recibe una tarea sin nombre.
 */
function cuerpoDeTarea(valores: ValoresDeTarea): AltaJob {
  return { ...valores, name: valores.name.trim() }
}

/**
 * El campo que nombra un rechazo de la API, o `null` si no cita ninguno.
 *
 * Los mensajes del backend entrecomillan el campo con backticks —«el campo
 * `name` es obligatorio», «el campo `cron_expression` no es una expresión cron
 * válida»—, así que se extrae **lo que va entre backticks** y se compara por el
 * nombre **completo**. Buscar la subcadena desnuda «name» casaría con cualquier
 * mensaje futuro que mencionara la palabra por otro motivo —«el `repository_id`
 * no apunta a ningún repositorio con ese name»— y señalaría el campo equivocado.
 */
function campoCitado(mensaje: string): string | null {
  const cita = /`([^`]+)`/.exec(mensaje)
  return cita?.[1] ?? null
}

/**
 * Campo inválido cuya pestaña conviene abrir, o `null` si ninguno tiene
 * pestaña. Ante varios errores se prefiere el de una pestaña distinta de la
 * activa —que sería invisible— y, si todos están en la activa, el primero.
 * `name` y `enabled` viven en la cabecera y no tienen pestaña: no cuentan.
 */
function primerCampoInvalido(error: unknown, pestanaActiva: PestanaDeTarea): string | null {
  if (typeof error !== 'object' || error === null || !('errorFields' in error)) return null
  const campos = (error as { errorFields?: unknown }).errorFields
  if (!Array.isArray(campos)) return null
  const nombres: string[] = []
  for (const campo of campos) {
    if (typeof campo !== 'object' || campo === null || !('name' in campo)) continue
    const nombre = (campo as { name?: unknown }).name
    if (Array.isArray(nombre) && typeof nombre[0] === 'string') nombres.push(nombre[0])
  }
  const conPestana = nombres.filter(esCampoDeTarea)
  return (
    conPestana.find((nombre) => PESTANA_POR_CAMPO[nombre] !== pestanaActiva) ??
    conPestana[0] ??
    null
  )
}

interface PropsDelFormularioDeTarea {
  tarea: Job | null
  targets: readonly Target[]
  repositorios: readonly Repository[]
  contenedores: readonly Contenedor[]
  catalogoCargando: boolean
  errorDelCatalogo: boolean
  onReintentar: () => void
  formulario: Ref<FormInstance<ValoresDeTarea>>
  pestanaActiva: PestanaDeTarea
  onCambiarPestana: (pestana: PestanaDeTarea) => void
}

/**
 * El formulario, dueño de su propia instancia (`Form.useForm`).
 *
 * Vive en un subcomponente que el padre pinta con `key={tarea?.id ?? 'nueva'}`:
 * cada entidad estrena instancia, así que `initialValues` se aplica de verdad y
 * editar una fila **nunca** arrastra lo que se escribió en otra.
 */
function FormularioDeTarea({
  tarea,
  targets,
  repositorios,
  contenedores,
  catalogoCargando,
  errorDelCatalogo,
  onReintentar,
  formulario,
  pestanaActiva,
  onCambiarPestana,
}: PropsDelFormularioDeTarea) {
  const [form] = Form.useForm<ValoresDeTarea>()
  useImperativeHandle(formulario, () => form, [form])

  // El target se lee del propio formulario: cambiarlo tiene que quitar
  // inmediatamente su contenedor de las opciones ofrecidas.
  const idDelTarget = Form.useWatch('target_id', form)
  const contenedorDelTarget = targets.find((target) => target.id === idDelTarget)?.container_name

  const opciones = useMemo(
    () =>
      contenedores
        .filter(
          (contenedor) =>
            contenedor.state === 'running' &&
            contenedor.name !== contenedorDelTarget &&
            !CONTENEDORES_EXCLUIDOS.has(contenedor.name),
        )
        .map((contenedor) => ({ value: contenedor.name, label: contenedor.name })),
    [contenedores, contenedorDelTarget],
  )

  // Si el nuevo target es uno de los contenedores elegidos, su nombre deja de
  // ser válido: se quita del campo para que ni la etiqueta ni el cuerpo lo
  // sigan enviando. El efecto solo depende del nombre del target.
  useEffect(() => {
    if (contenedorDelTarget === undefined || contenedorDelTarget === null) return
    const seleccionados = (form.getFieldValue('stop_containers') as string[] | undefined) ?? []
    if (!seleccionados.includes(contenedorDelTarget)) return
    form.setFieldsValue({
      stop_containers: seleccionados.filter((nombre) => nombre !== contenedorDelTarget),
    })
  }, [contenedorDelTarget, form])

  const items: TabsProps['items'] = [
    {
      key: 'general',
      label: 'Información general',
      // Montar todos los paneles mantiene registradas sus reglas incluso
      // si el operador nunca visita una pestaña antes de guardar.
      forceRender: true,
      children: (
        <>
          <Form.Item
            label="Target"
            name="target_id"
            rules={[{ required: true, message: 'Elige un target.' }]}
          >
            <Select
              placeholder="Elige un target"
              options={targets.map((target) => ({ value: target.id, label: target.name }))}
            />
          </Form.Item>

          <Form.Item
            label="Repositorio"
            name="repository_id"
            rules={[{ required: true, message: 'Elige un repositorio.' }]}
          >
            <Select
              placeholder="Elige un repositorio"
              options={repositorios.map((repositorio) => ({
                value: repositorio.id,
                label: repositorio.name,
              }))}
            />
          </Form.Item>

          <Form.Item
            label="Contenedores a parar"
            name="stop_containers"
            extra="Solo contenedores en marcha. Se excluyen el target y la infraestructura de Kesto."
          >
            <Select
              mode="multiple"
              allowClear
              showSearch
              placeholder="Elige contenedores a parar"
              loading={catalogoCargando}
              notFoundContent={
                errorDelCatalogo
                  ? 'No se pudo cargar el catálogo de contenedores.'
                  : 'No hay contenedores disponibles.'
              }
              options={opciones}
            />
          </Form.Item>
        </>
      ),
    },
    {
      key: 'cron',
      label: 'Cron',
      forceRender: true,
      children: (
        <Form.Item
          label="Expresión cron"
          name="cron_expression"
          rules={[{ required: true, message: 'Escribe una expresión cron.' }]}
        >
          <GeneradorCron />
        </Form.Item>
      ),
    },
    {
      key: 'persistencia',
      label: 'Persistencia',
      forceRender: true,
      children: (
        <Space size="middle" wrap>
          <Form.Item label="Diarias" name="keep_daily">
            <InputNumber min={0} precision={0} />
          </Form.Item>
          <Form.Item label="Semanales" name="keep_weekly">
            <InputNumber min={0} precision={0} />
          </Form.Item>
          <Form.Item label="Mensuales" name="keep_monthly">
            <InputNumber min={0} precision={0} />
          </Form.Item>
        </Space>
      ),
    },
  ]

  return (
    <Form
      form={form}
      layout="vertical"
      requiredMark
      initialValues={tarea === null ? VALORES_POR_DEFECTO : valoresDe(tarea)}
    >
      {errorDelCatalogo && (
        <Alert
          type="error"
          showIcon
          message="No se pudo cargar el catálogo de contenedores."
          description="Reintenta antes de guardar: no se puede comprobar la lista elegida."
          action={
            <Button size="small" onClick={onReintentar}>
              Reintentar
            </Button>
          }
          style={{ marginBottom: 16 }}
        />
      )}

      <Form.Item
        label="Nombre"
        name="name"
        // `required` con `whitespace: true`: un `required` a secas deja pasar una
        // cadena de solo espacios, que el servidor rechazaría con un `400`.
        rules={[{ required: true, whitespace: true, message: 'El nombre es obligatorio.' }]}
      >
        {/* El mismo tope que la API: más de 120 caracteres es un `400` que nombra
            `name`, y aquí se evita antes de salir. */}
        <Input allowClear maxLength={120} />
      </Form.Item>

      <Tabs
        activeKey={pestanaActiva}
        onChange={(clave) => onCambiarPestana(clave as PestanaDeTarea)}
        items={items}
      />

      <Form.Item label="Activa" name="enabled" valuePropName="checked">
        <Switch />
      </Form.Item>
    </Form>
  )
}

/**
 * Alta y edición de una tarea en un `Modal` con `Form`.
 *
 * - El target y el repositorio se eligen con `Select` sobre las listas que ya
 *   tienen las pantallas; no hay peticiones propias.
 * - La retención son tres `InputNumber` no negativos y **no se envía** una tarea
 *   con las tres a cero: no conservaría nada.
 * - El «Nombre» es obligatorio y viaja siempre recortado. Un `400` que nombre
 *   `name` y el `409` del nombre duplicado se señalan en su campo; un `400` del
 *   cron se pinta junto a `cron_expression`. En todos los casos el modal **no** se
 *   cierra: la validación del cliente es una ayuda, no la última palabra.
 *
 * El formulario es un subcomponente con `key` por entidad (ver
 * `FormularioDeTarea`): la instancia de `rc-field-form` se recrea en cada fila y
 * el `destroyOnHidden` del modal no deja valores de una edición anterior.
 */
export function ModalDeTarea({
  abierto,
  tarea,
  targets,
  repositorios,
  onCerrar,
  onGuardado,
}: PropsDeModalDeTarea) {
  const formularioRef = useRef<FormInstance<ValoresDeTarea>>(null)
  const [errorGeneral, setErrorGeneral] = useState<string | null>(null)
  const [pestanaActiva, setPestanaActiva] = useState<PestanaDeTarea>(PESTANA_POR_DEFECTO)
  const crear = useCrearTarea()
  const actualizar = useActualizarTarea()
  const catalogo = useContenedores(abierto)
  const guardando = crear.isPending || actualizar.isPending

  const activarPestanaDelCampo = (campo: string | null) => {
    if (campo === null) return
    const pestana = PESTANA_POR_CAMPO[campo]
    if (pestana !== undefined) setPestanaActiva(pestana)
  }

  const mostrarErrorEnCampo = (
    form: FormInstance<ValoresDeTarea>,
    campo: keyof ValoresDeTarea,
    mensaje: string,
  ) => {
    form.setFields([{ name: campo, errors: [mensaje] }])
    activarPestanaDelCampo(campo)
  }

  const cerrar = () => {
    setErrorGeneral(null)
    setPestanaActiva(PESTANA_POR_DEFECTO)
    onCerrar()
  }

  const reintentarCatalogo = () => {
    formularioRef.current?.setFields([{ name: 'stop_containers', errors: [] }])
    void catalogo.refetch()
  }

  const alGuardar = async () => {
    setErrorGeneral(null)

    const form = formularioRef.current
    if (form === null) return

    let valores: ValoresDeTarea
    try {
      valores = await form.validateFields()
    } catch (error) {
      activarPestanaDelCampo(primerCampoInvalido(error, pestanaActiva))
      return
    }

    if (catalogo.isError) {
      mostrarErrorEnCampo(
        form,
        'stop_containers',
        'No se pudo cargar el catálogo de contenedores; reintenta antes de guardar.',
      )
      return
    }

    if (valores.keep_daily === 0 && valores.keep_weekly === 0 && valores.keep_monthly === 0) {
      mostrarErrorEnCampo(
        form,
        'keep_daily',
        'Al menos una regla de retención tiene que conservar algo.',
      )
      return
    }

    const cuerpo: AltaJob = cuerpoDeTarea(valores)

    try {
      const guardada =
        tarea === null
          ? await crear.mutateAsync(cuerpo)
          : await actualizar.mutateAsync({ id: tarea.id, cuerpo })

      setPestanaActiva(PESTANA_POR_DEFECTO)
      onGuardado(guardada)
      onCerrar()
    } catch (error) {
      if (error instanceof ErrorDeApi) {
        // Los rechazos se reparten **por el campo que nombran**, sin importar
        // el código: el `409` del nombre duplicado y el `400` que cita `name`
        // señalan «Nombre»; el `503` que cita `stop_containers` señala ese campo.
        // El campo se lee **entre backticks** y se compara por su nombre
        // completo, no por una subcadena suelta que casaría con cualquier
        // mensaje que mencionara la palabra de pasada.
        const campo = campoCitado(error.message)

        // `name` va en la cabecera; el resto de campos citados se reparten por
        // su pestaña con el mismo plano que los errores locales. Un mensaje que
        // no nombra un campo conocido sigue yendo al aviso general.
        if (error.status === 409 || campo === 'name') {
          mostrarErrorEnCampo(form, 'name', error.message)
          return
        }

        if (campo !== null && esCampoDeTarea(campo)) {
          mostrarErrorEnCampo(form, campo, error.message)
          return
        }
      }

      setErrorGeneral(mensajeDeError(error))
    }
  }

  return (
    <Modal
      open={abierto}
      title={tarea === null ? 'Nueva tarea' : 'Editar tarea'}
      okText="Guardar"
      cancelText="Cancelar"
      confirmLoading={guardando}
      onOk={() => void alGuardar()}
      onCancel={cerrar}
      destroyOnHidden
    >
      {errorGeneral !== null && (
        <Alert
          type="error"
          showIcon
          message={errorGeneral}
          style={{ marginBottom: 16 }}
        />
      )}

      <FormularioDeTarea
        key={tarea?.id ?? 'nueva'}
        tarea={tarea}
        targets={targets}
        repositorios={repositorios}
        contenedores={catalogo.data ?? []}
        catalogoCargando={catalogo.isPending}
        errorDelCatalogo={catalogo.isError}
        onReintentar={reintentarCatalogo}
        formulario={formularioRef}
        pestanaActiva={pestanaActiva}
        onCambiarPestana={setPestanaActiva}
      />
    </Modal>
  )
}
