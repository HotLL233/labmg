import { request } from './labos-client'
import { queryString } from './materials'

export interface PurchaseItem {
  code: string
  name: string
  spec: string
  unit: string
  categoryCode: string
  categoryName: string
  purchasable: boolean
}

export type PurchaseImportMode = 'update' | 'replace'

export interface PurchaseImportResult {
  imported: number
  mode: PurchaseImportMode
  total: number
  streaming?: boolean
}

const path = '/api/lab/materials/purchase-catalog'
export const listPurchaseCatalog = (q: string, page = 1, signal?: AbortSignal) =>
  request<{ items: PurchaseItem[]; total: number; pageSize: number }>(path + '?' + queryString({ q, page }), signal ? { signal } : {})

export function importPurchaseCatalog(file: File, mode: PurchaseImportMode = 'update') {
  const body = new FormData()
  body.append('mode', mode)
  body.append('file', file)
  return request<PurchaseImportResult>(path + '/import', {
    method: 'POST',
    body,
    signal: AbortSignal.timeout(300_000)
  })
}
