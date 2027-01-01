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

const path = '/api/lab/materials/purchase-catalog'
export const listPurchaseCatalog = (q: string, page = 1) =>
  request<{ items: PurchaseItem[]; total: number; pageSize: number }>(path + '?' + queryString({ q, page }))

export function importPurchaseCatalog(file: File) {
  const body = new FormData()
  body.append('file', file)
  return request<{ imported: number }>(path + '/import', { method: 'POST', body, signal: AbortSignal.timeout(120_000) })
}
