import { request, requestBlob } from './labos-client'

export interface MaterialImageItem {
  id: number
  materialId: number | null
  name: string
  spec: string
  materialType: string
  manufacturer: string
  originalName: string
  mimeType: string
  sha256: string
  sizeBytes: number
  width: number
  height: number
  caption: string
  isPrimary: boolean
  source: string
  sourceLabel: string
  matchLevel: 'exact' | 'spec' | 'family' | string
  matchLabel: string
  thumbUrl: string
  previewUrl: string
  createdAt: string
}

export interface MaterialImageSummary {
  id: number
  count: number
  matchLevel: 'exact' | 'spec' | 'family' | string
  matchLabel: string
  thumbUrl: string
  previewUrl: string
  caption: string
  manufacturer: string
}

export interface BackupConfigView {
  autoEnabled: boolean
  fullIntervalHours: number
  incrIntervalHours: number
  keepFullCount: number
  keepIncrCount: number
  lastFullAt: string | null
  lastIncrAt: string | null
  updatedBy: string
  updatedAt: string
}

export interface BackupStatusView {
  uploadDir: string
  backupDir: string
  imageFilesOnDisk: number
  imageBytesOnDisk: number
  activeImageRecords: number
  backupFilesOnDisk: number
  backupBytesOnDisk: number
  diskFreeBytes: number | null
  diskTotalBytes: number | null
  maxImageUploadMb: number
  maxRequestBodyMb: number
  pgDumpReady: boolean
  pgRestoreReady: boolean
  config: BackupConfigView
}

export interface BackupTargetItem {
  id: number
  name: string
  kind: 'webdav' | 'local_dir'
  kindLabel: string
  endpointUrl: string
  remoteDir: string
  username: string
  secretConfigured: boolean
  secretMasked: string
  autoUpload: boolean
  enabled: boolean
  lastStatus: string
  lastMessage: string
  lastPushedAt: string
}

export interface BackupRecordItem {
  id: number
  backupMode: 'full' | 'incremental'
  backupModeLabel: string
  triggerKind: 'manual' | 'auto'
  triggerKindLabel: string
  baseBackupId: number | null
  fileName: string
  fileSizeBytes: number
  sha256: string
  dbDumpBytes: number
  imageCount: number
  deletedImageCount: number
  pushResults: { targetId: number; name: string; kind: string; ok: boolean; status: string; message: string }[]
  status: string
  statusLabel: string
  note: string
  createdBy: string
  createdAt: string
}

export const listMaterialImages = (params: {
  catalogId?: number | string | null
  name?: string
  spec?: string
  materialType?: string
  manufacturer?: string
  exactOnly?: boolean
}) => {
  const qs = new URLSearchParams()
  if (params.catalogId) qs.set('catalogId', String(params.catalogId))
  if (params.name) qs.set('name', params.name)
  if (params.spec) qs.set('spec', params.spec)
  if (params.materialType) qs.set('materialType', params.materialType)
  if (params.manufacturer) qs.set('manufacturer', params.manufacturer)
  if (params.exactOnly) qs.set('exactOnly', '1')
  return request<{ items: MaterialImageItem[]; total: number }>(`/api/lab/materials/images?${qs.toString()}`)
}

export const batchMaterialImageSummary = (
  items: { key: string; catalogId?: number | null; name?: string; spec?: string; materialType?: string; manufacturer?: string }[]
) =>
  request<{ summaries: Record<string, MaterialImageSummary> }>('/api/lab/materials/images/batch-summary', {
    method: 'POST',
    body: JSON.stringify({ items })
  })

export const uploadMaterialImage = (payload: {
  file: File
  catalogId?: number | string | null
  name?: string
  spec?: string
  materialType?: string
  manufacturer?: string
  caption?: string
  isPrimary?: boolean
  source?: 'upload' | 'camera'
}) => {
  const fd = new FormData()
  fd.append('file', payload.file)
  if (payload.catalogId) fd.append('catalogId', String(payload.catalogId))
  if (payload.name) fd.append('name', payload.name)
  if (payload.spec) fd.append('spec', payload.spec)
  if (payload.materialType) fd.append('materialType', payload.materialType)
  if (payload.manufacturer) fd.append('manufacturer', payload.manufacturer)
  if (payload.caption) fd.append('caption', payload.caption)
  if (payload.isPrimary) fd.append('isPrimary', '1')
  if (payload.source) fd.append('source', payload.source)
  return request<MaterialImageItem>('/api/lab/materials/images', { method: 'POST', body: fd })
}

export const patchMaterialImage = (id: number, body: { caption?: string; isPrimary?: boolean; manufacturer?: string }) =>
  request<{ ok: boolean }>(`/api/lab/materials/images/${id}`, { method: 'PATCH', body: JSON.stringify(body) })

export const deleteMaterialImage = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/images/${id}`, { method: 'DELETE' })

// Lightweight in-memory Blob URL cache so authenticated images render safely without tokens in URLs
const blobUrlCache = new Map<string, Promise<string>>()

export function loadAuthImageUrl(path: string): Promise<string> {
  const hit = blobUrlCache.get(path)
  if (hit) return hit
  const promise = requestBlob(path)
    .then(blob => URL.createObjectURL(blob))
    .catch(err => {
      blobUrlCache.delete(path)
      throw err
    })
  if (blobUrlCache.size > 200) {
    const oldest = blobUrlCache.keys().next().value
    if (oldest) {
      blobUrlCache.get(oldest)?.then(u => URL.revokeObjectURL(u)).catch(() => undefined)
      blobUrlCache.delete(oldest)
    }
  }
  blobUrlCache.set(path, promise)
  return promise
}

export function evictAuthImageCache(id: number) {
  for (const key of Array.from(blobUrlCache.keys())) {
    if (key.includes(`/images/${id}/`)) {
      blobUrlCache.get(key)?.then(u => URL.revokeObjectURL(u)).catch(() => undefined)
      blobUrlCache.delete(key)
    }
  }
}

export function clearAuthImageCache() {
  for (const key of Array.from(blobUrlCache.keys())) {
    blobUrlCache.get(key)?.then(u => URL.revokeObjectURL(u)).catch(() => undefined)
    blobUrlCache.delete(key)
  }
}

if (typeof window !== 'undefined') {
  window.addEventListener('labos-session-cleared', clearAuthImageCache)
}

export const getBackupStatus = () => request<BackupStatusView>('/api/lab/materials/backup/status')
export const saveBackupConfig = (body: Partial<BackupConfigView>) =>
  request<BackupConfigView>('/api/lab/materials/backup/config', { method: 'PUT', body: JSON.stringify(body) })
export const listBackupTargets = () => request<{ items: BackupTargetItem[]; total: number }>('/api/lab/materials/backup/targets')
export const saveBackupTarget = (body: Record<string, unknown>) =>
  request<{ ok: boolean; id: number }>('/api/lab/materials/backup/targets', { method: 'POST', body: JSON.stringify(body) })
export const deleteBackupTarget = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/backup/targets/${id}`, { method: 'DELETE' })
export const testBackupTarget = (id: number) =>
  request<{ ok: boolean; message: string }>(`/api/lab/materials/backup/targets/${id}/test`, { method: 'POST' })
export const listBackups = () => request<{ items: BackupRecordItem[]; total: number }>('/api/lab/materials/backups')
export const runBackupNow = (mode: 'full' | 'incremental', note = '') =>
  request<BackupRecordItem>('/api/lab/materials/backups/run', { method: 'POST', body: JSON.stringify({ mode, note }) })
export const downloadBackupBlob = (id: number) => requestBlob(`/api/lab/materials/backups/${id}/download`)
export const pushBackupById = (id: number, targetId?: number) =>
  request<{ ok: boolean; results: BackupRecordItem['pushResults'] }>(`/api/lab/materials/backups/${id}/push`, {
    method: 'POST',
    body: JSON.stringify(targetId ? { targetId } : {})
  })
export const restoreBackupById = (id: number) =>
  request<{ ok: boolean; restored: boolean; mode: string }>(`/api/lab/materials/backups/${id}/restore`, { method: 'POST' })
export const deleteBackupById = (id: number) =>
  request<{ ok: boolean }>(`/api/lab/materials/backups/${id}`, { method: 'DELETE' })
export const preflightBackupZip = (file: File) => {
  const fd = new FormData()
  fd.append('file', file)
  return request<{ ok: boolean; compatible: boolean; manifest: Record<string, any>; warnings: string[]; pgRestoreReady: boolean }>(
    '/api/lab/materials/backup/preflight-zip',
    { method: 'POST', body: fd }
  )
}
export const restoreBackupZip = (file: File) => {
  const fd = new FormData()
  fd.append('file', file)
  return request<{ ok: boolean; restored: boolean; mode: string }>(
    '/api/lab/materials/backup/restore-zip',
    { method: 'POST', body: fd }
  )
}
