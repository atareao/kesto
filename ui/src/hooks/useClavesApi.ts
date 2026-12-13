import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { crearClave, listarClaves, revocarClave } from '../api/claves'
import type { AltaClaveApi } from '../services/api/types'
import { claves } from './claves'

/** Lista de claves API. La clave es la raíz: una mutación invalida la lista entera. */
export function useClaves() {
  return useQuery({
    queryKey: claves.clavesApi,
    queryFn: ({ signal }) => listarClaves(signal),
  })
}

/** Alta de una clave API. El token devuelto solo lo consume quien lo pide. */
export function useCrearClave() {
  const cliente = useQueryClient()
  return useMutation({
    mutationFn: (cuerpo: AltaClaveApi) => crearClave(cuerpo),
    onSuccess: () => cliente.invalidateQueries({ queryKey: claves.clavesApi }),
  })
}

/** Revocación de una clave API. */
export function useRevocarClave() {
  const cliente = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => revocarClave(id),
    onSuccess: () => cliente.invalidateQueries({ queryKey: claves.clavesApi }),
  })
}
