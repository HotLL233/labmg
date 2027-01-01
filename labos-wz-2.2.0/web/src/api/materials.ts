import { formatScaled, request, token } from './labos-client'

export interface Page<T> {
  items: T[]
  total: number
  page: number
  pageSize: number
}

export interface CatalogRow extends Record<string, any> {
  id: number | string
  code: string
  name: string
  spec: string
  unit: string
  categoryName: string
  trackingMode: 'unit' | 'quantity'
  active: boolean
  remark: string
  stockQtyM?: number
}

export interface OpenedBottle {
  id: number
  openedDate: string
  remainingQtyM: number
  measureUnit?: string
  measuredRemainder?: string
}

export function bottleRemainder(bottle: OpenedBottle, unit: string) {
  return bottle.measureUnit ? `${bottle.measuredRemainder} ${bottle.measureUnit}` : `${formatScaled(bottle.remainingQtyM)} ${unit}`
}

export interface StockRow extends CatalogRow {
  catalogId: number
  regionId: number
  regionName: string
  warehouse: string
  batch: string
  expiryDate: string
  location: string
  manufacturer: string
  note: string
  qtyM: number
  borrowedQtyM: number
  damagedQtyM: number
  lostQtyM: number
  trackedAssetsQtyM: number
  ownedQtyM: number
  firstMovementAt: string | null
  firstInboundAt?: string | null
  arrivalDate?: string | null
  openedDate?: string | null
  openedBottles?: OpenedBottle[]
  amountCents?: number
  amountPending?: boolean
}

export interface StockSpecification extends Record<string, any> {
  id: number
  name: string
  spec: string
  unit: string
  trackingMode: 'unit' | 'quantity'
  qtyM: number
  batchCount: number
}

export interface Meta {
  openingClosed: boolean
  capabilities: Record<string, boolean>
  categories: DictionaryRow[]
  regions: DictionaryRow[]
  warehouses: { code: string; name: string }[]
  quantityScale: number
  amountScale: number
  storageAiEnabled?: boolean
  mobileBaseUrl?: string
}

export interface DictionaryRow { id: number; name: string }
export type Query = Record<string, string | number | undefined>

export function queryString(query: Query): string {
  return new URLSearchParams(Object.entries(query)
    .filter((entry): entry is [string, string | number] => entry[1] !== undefined)
    .map(([key, value]) => [key, String(value)])).toString()
}

export async function allRows<T>(path: string, query: Query = {}): Promise<T[]> {
  const rows: T[] = []
  let page = 1
  while (true) {
    const result = await request<Page<T>>(`${path}?${queryString({ ...query, page, pageSize: 200 })}`)
    if (!Array.isArray(result.items) || !Number.isSafeInteger(result.total) || result.total < 0) {
      throw new Error('列表响应格式无效，请重新查询。')
    }
    rows.push(...result.items)
    if (rows.length >= result.total) return rows
    if (!result.items.length) throw new Error('列表数据已变化，请重新查询。')
    page++
  }
}

const META_TTL_MS = 60_000
let metaCache: { token: string; at: number; value: Meta } | null = null
let metaInflight: { token: string; promise: Promise<Meta> } | null = null

function cloneMeta(value: Meta): Meta {
  return {
    ...value,
    capabilities: { ...value.capabilities },
    categories: value.categories.map(item => ({ ...item })),
    regions: value.regions.map(item => ({ ...item })),
    warehouses: value.warehouses.map(item => ({ ...item }))
  }
}

export function invalidateMetaCache() {
  metaCache = null
  metaInflight = null
}

export async function getMeta(force = false): Promise<Meta> {
  const currentToken = token()
  if (!force && metaCache && metaCache.token === currentToken && Date.now() - metaCache.at < META_TTL_MS) {
    return cloneMeta(metaCache.value)
  }
  if (!force && metaInflight && metaInflight.token === currentToken) {
    return cloneMeta(await metaInflight.promise)
  }
  const promise = request<Meta>('/api/lab/materials/meta').then(value => {
    if (token() === currentToken) metaCache = { token: currentToken, at: Date.now(), value }
    return value
  })
  metaInflight = { token: currentToken, promise }
  try { return cloneMeta(await promise) }
  finally { if (metaInflight?.promise === promise) metaInflight = null }
}

export function listCatalog(query: Query, signal?: AbortSignal) {
  return request<Page<CatalogRow>>('/api/lab/materials/catalog?' + queryString(query), signal ? { signal } : {})
}

export function listInventory(query: Query, signal?: AbortSignal) {
  return request<Page<StockRow>>('/api/lab/materials/stock/batches?' + queryString({ ...query, detail: 1 }), signal ? { signal } : {})
}

export interface StockSummary {
  specCount: number
  batchCount: number
  totalQtyM: number
  warningCount: number
  zeroCount: number
  lowStockCount: number
  nearExpiryCount: number
  totalAmountCents?: number
}

export function listStockSpecifications(query: Query, signal?: AbortSignal) {
  return request<Page<StockSpecification>>('/api/lab/materials/stock/specifications?' + queryString(query), signal ? { signal } : {})
}

export function getStockSummary(query: Query, signal?: AbortSignal) {
  return request<StockSummary>('/api/lab/materials/stock/summary?' + queryString(query), signal ? { signal } : {})
}

export async function getCatalog(id: string) {
  if (!/^[1-9]\d*$/.test(id)) throw new Error('物资编号无效。')
  return (await request<{ catalog: CatalogRow }>(`/api/lab/materials/catalog/${id}`)).catalog
}

export const listKeys = ['q', 'page', 'pageSize', 'catalogId', 'categoryId', 'trackingMode', 'regionId', 'warehouse']

export function listQuery(query: Record<string, unknown>): Record<string, string> {
  return Object.fromEntries(listKeys.filter(key => typeof query[key] === 'string')
    .map(key => [key, query[key] as string]))
}
