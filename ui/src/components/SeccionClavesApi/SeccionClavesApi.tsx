import { useState } from 'react'
import { Alert, Button, Empty, Popconfirm, Space, Table, Tag } from 'antd'
import type { TableProps } from 'antd'
import { useClaves, useRevocarClave } from '../../hooks/useClavesApi'
import type { ClaveApi } from '../../services/api/types'
import { mensajeDeError } from '../../services/errores'
import { formatearFecha } from '../../services/format'
import { Cargando } from '../Cargando/Cargando'
import { EstadoDeError } from '../EstadoDeError/EstadoDeError'
import { ModalDeClave } from '../ModalDeClave/ModalDeClave'

interface Aviso {
  tipo: 'success' | 'info' | 'error'
  texto: string
}

type EstadoDeLaClave = 'Vigente' | 'Revocada' | 'Caducada'

/**
 * El estado de una clave se deriva de sus fechas, nunca de un campo inventado:
 * revocada si tiene `revoked_at`; caducada si su `expires_at` ya pasó y no está
 * revocada; en cualquier otro caso, vigente.
 */
function estadoDe(clave: ClaveApi, ahora: number): EstadoDeLaClave {
  if (clave.revoked_at !== null) return 'Revocada'
  if (clave.expires_at !== null && Date.parse(clave.expires_at) < ahora) return 'Caducada'
  return 'Vigente'
}

const COLOR_DEL_ESTADO: Record<EstadoDeLaClave, string> = {
  Vigente: 'success',
  Caducada: 'warning',
  Revocada: 'default',
}

/**
 * Sección de claves API de Ajustes: listado sin el token en claro, alta en
 * modal (el token solo se ve al emitirla) y revocación con confirmación.
 */
export function SeccionClavesApi() {
  const claves = useClaves()
  const revocar = useRevocarClave()
  const [modalAbierto, setModalAbierto] = useState(false)
  const [aviso, setAviso] = useState<Aviso | null>(null)

  const alRevocar = async (clave: ClaveApi) => {
    try {
      await revocar.mutateAsync(clave.id)
      setAviso({ tipo: 'success', texto: 'Clave revocada.' })
    } catch (error) {
      setAviso({ tipo: 'error', texto: mensajeDeError(error) })
    }
  }

  const columnas: TableProps<ClaveApi>['columns'] = [
    { title: 'Nombre', dataIndex: 'name', key: 'nombre' },
    {
      title: 'Permisos',
      key: 'permisos',
      render: (_valor, clave) => (
        <Space size={4} wrap>
          {clave.scopes.map((scope) => (
            <Tag key={scope} color={scope === 'run' ? 'purple' : 'blue'}>
              {scope}
            </Tag>
          ))}
        </Space>
      ),
    },
    {
      title: 'Creada',
      key: 'creada',
      render: (_valor, clave) => formatearFecha(clave.created_at),
    },
    {
      title: 'Caducidad',
      key: 'caducidad',
      render: (_valor, clave) =>
        clave.expires_at === null ? 'Sin caducidad' : formatearFecha(clave.expires_at),
    },
    {
      title: 'Último uso',
      key: 'ultimo-uso',
      render: (_valor, clave) =>
        clave.last_used_at === null ? 'Nunca' : formatearFecha(clave.last_used_at),
    },
    {
      title: 'Estado',
      key: 'estado',
      render: (_valor, clave) => {
        const estado = estadoDe(clave, Date.now())
        return <Tag color={COLOR_DEL_ESTADO[estado]}>{estado}</Tag>
      },
    },
    {
      title: 'Acciones',
      key: 'acciones',
      render: (_valor, clave) => (
        <Popconfirm
          title="¿Revocar la clave API?"
          description="La clave dejará de funcionar de inmediato."
          okText="Revocar clave"
          cancelText="Cancelar"
          onConfirm={() => void alRevocar(clave)}
        >
          <Button
            size="small"
            danger
            disabled={clave.revoked_at !== null}
            loading={revocar.isPending && revocar.variables === clave.id}
          >
            Revocar
          </Button>
        </Popconfirm>
      ),
    },
  ]

  return (
    <>
      {aviso !== null && (
        <Alert
          type={aviso.tipo}
          showIcon
          message={aviso.texto}
          closable
          onClose={() => setAviso(null)}
          style={{ marginBottom: 16 }}
        />
      )}

      <Space
        align="center"
        style={{ width: '100%', justifyContent: 'flex-end', marginBottom: 16 }}
      >
        <Button type="primary" onClick={() => setModalAbierto(true)}>
          Nueva clave API
        </Button>
      </Space>

      {claves.error !== null ? (
        <EstadoDeError
          titulo="No se pudieron cargar las claves API"
          mensaje={mensajeDeError(claves.error)}
          onReintentar={() => void claves.refetch()}
        />
      ) : claves.isPending ? (
        <Cargando />
      ) : (claves.data ?? []).length === 0 ? (
        <Empty description="No hay claves API" />
      ) : (
        <Table<ClaveApi>
          aria-label="Claves API"
          rowKey="id"
          columns={columnas}
          dataSource={claves.data ?? []}
          pagination={false}
          size="small"
        />
      )}

      <ModalDeClave
        abierto={modalAbierto}
        alCerrar={() => setModalAbierto(false)}
        alCreada={(nombre) =>
          setAviso({ tipo: 'success', texto: `Clave «${nombre}» creada.` })
        }
      />
    </>
  )
}
