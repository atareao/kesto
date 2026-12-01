import { instalarFetchFalso } from '../../../tests/fetchDePrueba'
import { listarSnapshots } from '../../api/snapshots'
import type {
  AltaJob,
  AltaRepository,
  AltaTarget,
  Estado,
  EventoDeEjecucion,
  EjecucionEncolada,
  Execution,
  Health,
  Job,
  ListadoDeEjecuciones,
  ListadoDeSnapshots,
  Repository,
  Sesion,
  Snapshot,
  Target,
  TipoDeTarget,
} from './types'

// Estas pruebas son el candado de los literales del cable: si alguien cambia
// una variante del enum, el `satisfies` deja de compilar y `tsc` falla antes
// que el backend y el panel se desalineen en silencio.

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('tipos del cable', () => {
  it('los cuatro estados de una ejecución son los del backend', () => {
    const estados = ['pending', 'running', 'success', 'failed'] satisfies Estado[]

    expect(estados).toHaveLength(4)
    expect(new Set(estados).size).toBe(4)
  })

  it('los tipos de target son los cuatro que sabe extraer el motor', () => {
    const tipos = ['directory', 'mariadb', 'postgresql', 'sqlite'] satisfies Array<
      Target['target_type']
    >

    expect(tipos).toHaveLength(4)
  })

  it('todo tipo de target está cubierto por el panel', () => {
    // Candado de exhaustividad: si el backend estrena una variante en
    // `TipoDeTarget`, este `Record` deja de compilar y `tsc` falla antes que el
    // panel se desalinee en silencio.
    const cubiertos: Record<TipoDeTarget, true> = {
      directory: true,
      mariadb: true,
      postgresql: true,
      sqlite: true,
    }

    expect(Object.values(cubiertos).every(Boolean)).toBe(true)
  })

  it('una lectura sqlite trae su db_path, que no es secreto', () => {
    const sqlite: Target = {
      id: '0199f0aa-0000-7000-8000-000000000002',
      name: 'kesto-db',
      target_type: 'sqlite',
      container_name: 'kesto',
      db_user: null,
      has_db_password: false,
      db_name: null,
      host_path: null,
      db_path: '/var/lib/kesto/kesto.db',
      created_at: '2026-01-02T03:04:05Z',
    }

    expect(sqlite.db_path).toBe('/var/lib/kesto/kesto.db')
    // El `db_path` describe la fuente, no la autentica: el DTO de lectura no lo
    // esconde, a diferencia de los tres secretos del §3.
    expect(sqlite.has_db_password).toBe(false)
    expect(sqlite.db_user).toBeNull()
    expect(sqlite.db_name).toBeNull()
    expect(sqlite.host_path).toBeNull()
  })

  it('un alta sqlite lleva contenedor y db_path, y ni host ni credenciales', () => {
    const alta: AltaTarget = {
      name: 'kesto-db',
      target_type: 'sqlite',
      container_name: 'kesto',
      db_path: '/var/lib/kesto/kesto.db',
    }

    expect(alta.db_path).toBe('/var/lib/kesto/kesto.db')
    expect(alta.name).toBe('kesto-db')
  })

  it('las lecturas traen el booleano del secreto y nunca el secreto', () => {
    const target: Target = {
      id: '0199f0aa-0000-7000-8000-000000000000',
      name: 'web',
      target_type: 'mariadb',
      container_name: 'mariadb',
      db_user: 'root',
      has_db_password: true,
      db_name: 'wordpress',
      host_path: null,
      db_path: null,
      created_at: '2026-01-02T03:04:05Z',
    }
    const repository: Repository = {
      id: '0199f0aa-0000-7000-8000-000000000001',
      name: 'b2',
      endpoint: 'https://s3.eu-central-003.backblazeb2.com',
      bucket: 'kesto',
      region: 'eu-central-003',
      access_key_id: 'AKIA',
      has_secret_access_key: true,
      has_passphrase: true,
      // La salud es de la **fila**, no del cuerpo: viaja en la lectura y no se
      // admite en el alta ni en la actualización.
      health: 'ok',
      health_checked_at: '2026-01-02T03:04:05Z',
      health_detail: null,
      created_at: '2026-01-02T03:04:05Z',
    }

    // El secreto solo existe como booleano en la lectura: declararlo aquí
    // (`db_password`, `secret_access_key`, `passphrase`) rompería la
    // compilación por exceso de propiedad sobre un literal local.
    expect([target.has_db_password, repository.has_secret_access_key, repository.has_passphrase]).toEqual([
      true,
      true,
      true,
    ])
  })

  it('los tipos de escritura sí llevan los campos secretos, opcionales', () => {
    const target: AltaTarget = { name: 'web', target_type: 'directory', host_path: '/srv/web' }
    const repository: AltaRepository = {
      name: 'b2',
      endpoint: 'https://s3.example',
      bucket: 'kesto',
      region: 'eu-central-003',
      access_key_id: 'AKIA',
    }

    expect(target.db_password).toBeUndefined()
    expect(repository.secret_access_key).toBeUndefined()
    expect(repository.passphrase).toBeUndefined()
  })

  it('el resto de DTOs encajan con el JSON del backend', () => {
    const job: Job = {
      id: 'j',
      // El nombre es obligatorio y único (#87): la clave viaja siempre como
      // cadena no vacía, nunca `null`.
      name: 'copia nocturna',
      target_id: 't',
      repository_id: 'r',
      cron_expression: '0 3 * * *',
      keep_daily: 7,
      keep_weekly: 4,
      keep_monthly: 6,
      enabled: true,
      stop_containers: [],
      created_at: '2026-01-02T03:04:05Z',
    }
    const altaJob: AltaJob = {
      name: 'copia nocturna',
      target_id: 't',
      repository_id: 'r',
      cron_expression: '0 3 * * *',
      keep_daily: 7,
      keep_weekly: 4,
      keep_monthly: 6,
      enabled: true,
      stop_containers: [],
    }
    const encolada: EjecucionEncolada = { id: 'e', job_id: 'j', status: 'pending' }
    const execution: Execution = {
      id: 'e',
      job_id: 'j',
      // Su tarea no tiene nombre: la clave va presente con `null` (`issue #65`).
      job_name: null,
      status: 'running',
      snapshot_id: null,
      bytes_processed: 1024,
      bytes_uploaded: 512,
      error_message: null,
      started_at: '2026-01-02T03:04:05Z',
      finished_at: null,
    }
    const snapshot: Snapshot = {
      id: 'a'.repeat(64),
      time: '2026-01-02T03:04:05Z',
      paths: ['/srv/web'],
      label: 'manual',
      change_manifest: 'abc123def456',
      // La etiqueta del snapshot no se toca; `job_name` es aparte y anulable
      // (`issue #65`): aquí no hay tarea con nombre que lo pueble.
      job_name: null,
      files: 12,
      bytes: 4096,
      target_id: 't',
      target_name: 'web',
      target_type: 'directory',
    }
    const health: Health = { auth_mode: 'disabled' }
    const sesion: Sesion = { sub: 'u', email: 'u@example.org', version: '0.1.0' }
    const evento: EventoDeEjecucion = {
      execution_id: 'e',
      job_id: 'j',
      status: 'running',
      bytes_processed: 10,
      bytes_uploaded: 5,
      percentage: null,
      current_action: 'subiendo',
    }

    expect([job.enabled, altaJob.keep_daily, encolada.status]).toEqual([true, 7, 'pending'])
    expect([execution.finished_at, snapshot.files, health.auth_mode, sesion.email, evento.percentage]).toEqual([
      null,
      12,
      'disabled',
      'u@example.org',
      null,
    ])
  })

  it('los listados paginados traen su página, su total y el aviso de recorte', () => {
    // Candado del contrato de paginación: ejecuciones y snapshots envuelven la
    // página con un `total` ajeno a `limit`/`offset`, y snapshots añade
    // `truncated`. Si el backend deja el listado en array pelado, esto no
    // compila.
    const ejecuciones: ListadoDeEjecuciones = { executions: [], total: 120 }
    const snapshots: ListadoDeSnapshots = { snapshots: [], total: 45, truncated: false }

    expect([ejecuciones.total, ejecuciones.executions.length]).toEqual([120, 0])
    expect([snapshots.total, snapshots.truncated, snapshots.snapshots.length]).toEqual([45, false, 0])
  })

  it('el listado del cable trae change_manifest con el hash sin prefijo y null', async () => {
    instalarFetchFalso(() => ({
      status: 200,
      data: {
        snapshots: [
          {
            id: 'a'.repeat(64),
            time: '2026-01-02T03:04:05Z',
            paths: ['/srv/web'],
            label: 'manual',
            change_manifest: 'abc123def456',
            job_name: 'copia nocturna',
            files: 12,
            bytes: 4096,
            target_id: 't',
            target_name: 'web',
            target_type: 'directory',
          },
          {
            id: 'b'.repeat(64),
            time: '2026-01-01T03:04:05Z',
            paths: ['/srv/web'],
            label: 'manual',
            change_manifest: null,
            job_name: 'copia nocturna',
            files: 10,
            bytes: 2048,
            target_id: 't',
            target_name: 'web',
            target_type: 'directory',
          },
        ],
        total: 2,
        truncated: false,
      },
    }))

    const listado = await listarSnapshots('r1')

    expect(listado.snapshots.map((snap) => snap.change_manifest)).toEqual(['abc123def456', null])
  })
})
