import { ErrorDeProtocolo } from './api/envelope'
import { mensajeDeError } from './errores'

describe('mensajeDeError', () => {
  it('muestra el mensaje de protocolo, que nombra el listado involucrado', () => {
    const error = new ErrorDeProtocolo(
      200,
      'el listado de tareas no tiene la forma esperada: se esperaba un array o una envoltura paginada con `items` como array',
    )

    expect(mensajeDeError(error)).toBe(error.message)
    expect(mensajeDeError(error)).toContain('tareas')
  })

  it('conserva un texto genérico si el error de protocolo llegara sin mensaje', () => {
    expect(mensajeDeError(new ErrorDeProtocolo(200, ''))).toBe(
      'La respuesta del servidor no tiene el formato esperado.',
    )
  })
})
