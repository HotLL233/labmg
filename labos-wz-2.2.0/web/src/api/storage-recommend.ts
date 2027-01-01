import { request } from './labos-client'
import { materialDownload } from './material-workbench'

export interface CodeLabel {
  code: string
  label: string
}

export interface StorageOptions {
  physicalStates: CodeLabel[]
  nodeKinds: CodeLabel[]
  hazardTags: CodeLabel[]
  controlledTags: CodeLabel[]
  storageFlags: CodeLabel[]
}

export interface ShelfTemplate {
  name: string
  physicalState: string
  physicalStateLabel?: string
  allowedHazards: string[]
  allowedHazardLabels?: CodeLabel[]
  forbiddenHazards: string[]
  forbiddenHazardLabels?: CodeLabel[]
  specialFlags: string[]
  specialFlagLabels?: CodeLabel[]
  minWeightG: number | null
  maxWeightG: number | null
  capacityLimit: number | null
  isRestricted: boolean
  isQuarantine: boolean
  priority: number
  note: string
}

export interface CabinetType {
  id: number
  code: string
  name: string
  defaultState: string
  defaultStateLabel?: string
  isRestricted: boolean
  isQuarantine: boolean
  tempMinC: number | null
  tempMaxC: number | null
  humidityMin: number | null
  humidityMax: number | null
  shelfTemplates: ShelfTemplate[]
  color: string
  remark: string
  active: boolean
  version: number
}

export interface PlaceRule {
  configured: boolean
  physicalState: string
  physicalStateLabel?: string
  allowedHazards: string[]
  allowedHazardLabels?: CodeLabel[]
  forbiddenHazards: string[]
  forbiddenHazardLabels?: CodeLabel[]
  specialFlags: string[]
  specialFlagLabels?: CodeLabel[]
  minWeightG: number | null
  maxWeightG: number | null
  capacityLimit: number | null
  isRestricted: boolean
  isQuarantine: boolean
  priority: number
  note: string
}

export interface PlaceRuleDetail {
  placeId: number
  name: string
  nodeKind: string
  nodeKindLabel?: string
  cabinetTypeId: number | null
  defaultRegionId: number | null
  rule: PlaceRule
}

export interface IncompatibilityRule {
  id: number
  hazardA: string
  hazardALabel: string
  hazardB: string
  hazardBLabel: string
  severity: 'warn' | 'block'
  severityLabel?: string
  reason: string
  active: boolean
}

export interface ChemicalDictEntry {
  id: number
  casNumber: string
  canonicalName: string
  aliases: string[]
  physicalState: string
  physicalStateLabel?: string
  meltingPointC: number | null
  hazardTags: string[]
  hazardTagLabels?: CodeLabel[]
  controlledTags: string[]
  controlledTagLabels?: CodeLabel[]
  storageFlags: string[]
  storageFlagLabels?: CodeLabel[]
  tempMinC: number | null
  tempMaxC: number | null
  source: string
  sourceLabel?: string
  remark: string
  active: boolean
}

export interface AiConfigView {
  enabled: boolean
  primaryLabel: string
  primaryBaseUrl: string
  primaryModel: string
  primaryApiKeyConfigured: boolean
  primaryApiKeyMasked: string
  fallbackEnabled: boolean
  fallbackLabel: string
  fallbackBaseUrl: string
  fallbackModel: string
  fallbackApiKeyConfigured: boolean
  fallbackApiKeyMasked: string
  timeoutMs: number
  source: string
  sourceLabel?: string
  updatedBy: string
  updatedAt: string
}

export interface StorageRecommendationCandidate {
  placeId: number
  path: string
  cabinetTypeName: string
  score: number
  isRestricted: boolean
  isQuarantine: boolean
  crossRoomHint: boolean
  occupancy: number
  capacityLimit: number | null
  reasons: string[]
  warnings: string[]
}

export interface StorageRecommendationProfile {
  physicalState: string
  hazardTags: string[]
  controlledTags: string[]
  storageFlags: string[]
  tempMinC: number | null
  tempMaxC: number | null
  unitWeightG: number | null
  confidence: 'high' | 'medium' | 'low' | string
  source: string
  reason: string
}

export interface StorageRecommendationItem {
  itemId: number | null
  catalogId: number | null
  rulesConfigured: boolean
  profile: StorageRecommendationProfile
  physicalStateLabel?: string
  confidenceLabel?: string
  sourceLabel?: string
  hazardTagLabels: CodeLabel[]
  controlledTagLabels: CodeLabel[]
  storageFlagLabels?: CodeLabel[]
  recommendations: StorageRecommendationCandidate[]
  warnings: string[]
  aiStatus: string
  aiStatusLabel?: string
  aiProvider: string
  aiLatencyMs: number | null
  aiError: string | null
  aiRawAttrs: Record<string, unknown> | null
}

export interface ConflictCheckResult {
  matchedPlace: boolean
  placeId?: number
  path?: string
  status: 'ok' | 'warn' | 'block'
  warnings: string[]
  occupancy?: number
  capacityLimit?: number | null
}

export const getStorageOptions = () => request<StorageOptions>('/api/lab/materials/storage-options')

export const listCabinetTypes = (active = 'all', q = '') =>
  request<{ items: CabinetType[]; total: number }>(
    `/api/lab/materials/cabinet-types?active=${encodeURIComponent(active)}${q ? `&q=${encodeURIComponent(q)}` : ''}`
  )

export const createCabinetType = (body: Record<string, unknown>) =>
  request<CabinetType>('/api/lab/materials/cabinet-types', { method: 'POST', body: JSON.stringify(body) })

export const updateCabinetType = (id: number, body: Record<string, unknown>) =>
  request<CabinetType>(`/api/lab/materials/cabinet-types/${id}`, { method: 'PATCH', body: JSON.stringify(body) })

export const deleteCabinetType = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/cabinet-types/${id}`, { method: 'DELETE' })

export const createCabinetFromTemplate = (body: {
  name: string
  parentId: number | null
  cabinetTypeId: number
  layerCount?: number | null
  defaultRegionId?: number | null
}) =>
  request<{ id: number; name: string; shelves: { id: number; name: string }[] }>(
    '/api/lab/materials/storage-places/from-template',
    { method: 'POST', body: JSON.stringify(body) }
  )

export const getPlaceRule = (placeId: number) =>
  request<PlaceRuleDetail>(`/api/lab/materials/storage-places/${placeId}/rule`)

export const savePlaceRule = (placeId: number, body: Record<string, unknown>) =>
  request<{ ok: boolean; placeId: number }>(`/api/lab/materials/storage-places/${placeId}/rule`, {
    method: 'PUT',
    body: JSON.stringify(body)
  })

export const listIncompatibilities = () =>
  request<{ items: IncompatibilityRule[]; total: number }>('/api/lab/materials/hazard-incompatibilities')

export const upsertIncompatibility = (body: Record<string, unknown>) =>
  request<IncompatibilityRule>('/api/lab/materials/hazard-incompatibilities', {
    method: 'POST',
    body: JSON.stringify(body)
  })

export const deleteIncompatibility = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/hazard-incompatibilities/${id}`, { method: 'DELETE' })

export const listChemicalDict = (q = '', page = 1, pageSize = 20) =>
  request<{ items: ChemicalDictEntry[]; total: number; page: number; pageSize: number }>(
    `/api/lab/materials/chemical-dict?page=${page}&pageSize=${pageSize}${q ? `&q=${encodeURIComponent(q)}` : ''}`
  )

export const createChemicalDict = (body: Record<string, unknown>) =>
  request<ChemicalDictEntry>('/api/lab/materials/chemical-dict', { method: 'POST', body: JSON.stringify(body) })

export const updateChemicalDict = (id: number, body: Record<string, unknown>) =>
  request<ChemicalDictEntry>(`/api/lab/materials/chemical-dict/${id}`, { method: 'PATCH', body: JSON.stringify(body) })

export const deleteChemicalDict = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/chemical-dict/${id}`, { method: 'DELETE' })

export const importChemicalDictFile = (file: File) => {
  const fd = new FormData()
  fd.append('file', file)
  return request<{ imported: number; skipped: number }>('/api/lab/materials/chemical-dict/import', {
    method: 'POST',
    body: fd
  })
}

export const downloadChemicalDictTemplate = () =>
  materialDownload('/api/lab/materials/chemical-dict/template', '化学属性字典模板.xlsx')

export const recommendStorage = (items: Record<string, unknown>[], useAi = false, topN = 3) =>
  request<{ rulesConfigured: boolean; items: StorageRecommendationItem[] }>('/api/lab/materials/storage-recommend', {
    method: 'POST',
    body: JSON.stringify({ items, useAi, topN })
  })

export const checkLocationConflict = (body: Record<string, unknown>) =>
  request<ConflictCheckResult>('/api/lab/materials/storage-recommend/check-conflict', {
    method: 'POST',
    body: JSON.stringify(body)
  })

export const getAiConfig = () => request<AiConfigView>('/api/lab/materials/ai-config')

export const saveAiConfig = (body: Record<string, unknown>) =>
  request<AiConfigView>('/api/lab/materials/ai-config', { method: 'PUT', body: JSON.stringify(body) })

export const testAiConfig = (body: Record<string, unknown>) =>
  request<{ reachable: boolean; jsonValid: boolean; latencyMs?: number; endpoint: string; message: string }>(
    '/api/lab/materials/ai-config/test',
    { method: 'POST', body: JSON.stringify(body) }
  )
