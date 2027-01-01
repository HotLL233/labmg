import { request, requestBlob, checkedDownloadBlob, formatScaled, secureId } from './labos-client'
import { resolveMaterialLabel } from './material-tools'

export type MaterialRecord = Record<string, any>
export interface WorkOperation {
  path: string
  method: string
  body: string
  idempotent: boolean
  busy: boolean
  uncertain: boolean
}

export function materialId(value: unknown): string {
  const text = String(value ?? '')
  if (!/^[1-9]\d*$/.test(text) || !Number.isSafeInteger(Number(text))) throw new Error('业务编号无效。')
  return text
}
export function scaledDecimal(value: unknown, digits: number, label: string, allowZero = false): number {
  const text = String(value ?? '').trim()
  if (!new RegExp(`^\\d+(?:\\.\\d{1,${digits}})?$`).test(text)) throw new Error(`${label}须为非负数字，最多${digits}位小数。`)
  const [whole, fraction = ''] = text.split('.')
  const result = BigInt(whole) * 10n ** BigInt(digits) + BigInt(fraction.padEnd(digits, '0'))
  if (result > BigInt(Number.MAX_SAFE_INTEGER) || result < (allowZero ? 0n : 1n)) throw new Error(`${label}超出范围或须大于0。`)
  return Number(result)
}
export function requiredText(value: unknown, label: string, max = 200): string {
  const text = String(value ?? '').trim()
  if (!text || text.length > max) throw new Error(`${label}不能为空，且不能超过${max}个字符。`)
  return text
}
export function localDate(): string {
  const date = new Date()
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
}
export function workOperation(path: string, body: MaterialRecord, idempotent = false, method = 'POST'): WorkOperation {
  if (!/^\/api\/(?:lab\/)?materials\//.test(path) || /[\\\r\n?#]/.test(path)) throw new Error('物资操作路径无效。')
  return { path, method, body: JSON.stringify({ ...body, ...(idempotent ? { requestIdempotencyKey: secureId() } : {}) }),
    idempotent, busy: false, uncertain: false }
}

const returnPrefix = (actor: unknown) => `labos.pending-return.${materialId(actor)}.`
export const returnOperationPath = (issue: unknown) => `/api/materials/issues/${materialId(issue)}/return`

function pendingReturns(actor: unknown, issue?: string) {
  const prefix = returnPrefix(actor)
  return Object.keys(localStorage).flatMap(key => {
    if (!key.startsWith(issue ? prefix + issue + '.' : prefix)) return []
    const [issueId, requestId] = key.slice(prefix.length).split('.')
    const body = localStorage.getItem(key)
    if (!body) return []
    const input = JSON.parse(body)
    if (input?.requestIdempotencyKey !== requestId || !Number.isSafeInteger(input.stockId)) throw new Error('待确认的归还记录无法读取，请核对原单流水。')
    return [{ issueId: Number(issueId), input, operation: { path: returnOperationPath(issueId), body, method: 'POST', idempotent: true, busy: false, uncertain: true } }]
  })
}

export function readPendingReturn(actor: unknown, issue: unknown): WorkOperation | null {
  return pendingReturns(actor, materialId(issue))[0]?.operation ?? null
}

export function savePendingReturn(actor: unknown, issue: unknown, operation: WorkOperation) {
  const id = materialId(issue)
  const previous = readPendingReturn(actor, id)
  // Separate keys also retain both exact bodies if two tabs start before either sees a saved request.
  if (!previous) localStorage.setItem(returnPrefix(actor) + id + '.' + JSON.parse(operation.body).requestIdempotencyKey, operation.body)
  return previous
}

export function clearPendingReturn(actor: unknown, issue: unknown, operation: WorkOperation) {
  const key = returnPrefix(actor) + materialId(issue) + '.' + JSON.parse(operation.body).requestIdempotencyKey
  if (localStorage.getItem(key) === operation.body) localStorage.removeItem(key)
}

/** A committed return can already be absent from scan candidates when its response was lost. */
export function pendingReturnsForStock(actor: number | undefined, stockId: number | undefined, unitCode?: string) {
  if (!actor || !stockId) return []
  try {
    const matches = pendingReturns(actor).filter(({ input }) => input.stockId === stockId && (!unitCode || input.unitCodes?.includes(unitCode)))
    return [...new Set(matches.map(({ issueId }) => issueId))].map(issueId => ({ issueId, stockId, pending: true }))
  } catch { return [] }
}

export async function sendWorkOperation<T>(operation: WorkOperation,
  send: typeof request = request): Promise<T> {
  if (operation.busy) throw new Error('操作仍在提交中。')
  if (operation.uncertain && !operation.idempotent) throw new Error('提交结果未知；此操作不能重复提交，请先核对最新记录。')
  operation.busy = true
  try {
    const result = await send<T>(operation.path, { method: operation.method, body: operation.body })
    operation.uncertain = false
    return result
  } catch (error) {
    operation.uncertain = Boolean((error as { uncertain?: boolean })?.uncertain)
    throw error
  } finally { operation.busy = false }
}
/** Parse a mobile label locally; never open or fetch the origin embedded in a scanned URL. */
export function mobileMaterialLabel(value: string): { kind: 'stock' | 'unit'; code: string } | null {
  try {
    const url=new URL(value.trim());if(!['http:','https:'].includes(url.protocol)||url.username||url.password||url.search)return null
    const match=/^#\/borrow\/(stock|unit)\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i.exec(url.hash)
    return match?{kind:match[1].toLowerCase() as 'stock'|'unit',code:match[2].toLowerCase()}:null
  }catch{return null}
}
export function resolveUnitScan(code: string) {
  const mobile = mobileMaterialLabel(code)
  if (mobile) {
    if (mobile.kind !== 'unit') throw new Error('请扫描单件工具标签，批次标签不能指定单件。')
    return resolveMaterialLabel(mobile.kind, mobile.code)
  }
  return request<MaterialRecord>('/api/materials/scan/resolve', { method: 'POST', body: JSON.stringify({ code }) })
}
export const stockIdentity = (row: MaterialRecord) => ({ catalogId: Number(row.catalogId), regionId: Number(row.regionId),
  warehouse: String(row.warehouse || ''), batch: String(row.batch || ''), expiryDate: String(row.expiryDate || '') })
export const stockIdentityKey = (row: MaterialRecord) => JSON.stringify(stockIdentity(row))
export function canPrintReceipt(row: MaterialRecord): boolean {
  return row.type === 'acceptance' && !row.reversed && row.qtyM > 0 &&
    Number(row.snapshot?.catalogId) > 0 && Number(row.snapshot?.regionId) > 0
}

export function receiptLabelRoute(row: MaterialRecord) {
  if (!canPrintReceipt(row)) return
  const receiptId = String(row.id)
  if (Number(row.unitCount) > 0) {
    return { path: '/materials/tools', query: { mode: 'units', receiptId, action: 'labels' } }
  }
  const snapshot = row.snapshot
  const quantity = Number(row.qtyM)
  const copies = Number.isSafeInteger(quantity) && quantity % 1000 === 0 && quantity <= 1000000 ? String(quantity / 1000) : undefined
  return {
    path: '/materials/tools', query: {
      mode: 'batches', action: 'labels', catalogId: String(snapshot.catalogId), regionId: String(snapshot.regionId),
      warehouse: String(snapshot.warehouse || ''), batch: String(snapshot.batch || ''), expiryDate: String(snapshot.expiryDate || ''),
      manufacturer: String(snapshot.manufacturer || ''), labelReceiptId: receiptId, copies
    }
  }
}

const receiptInputs = ['quantity', 'warehouse', 'manufacturer', 'manufacturerStatus', 'manufacturerReason', 'differenceReason',
  'rejectedQuantity', 'rejectedReason', 'batch', 'expiryDate', 'location', 'date', 'note', 'catalogId',
  'newName', 'newSpec', 'newUnit', 'newCategoryId', 'newTrackingMode', 'newRemark', 'casNumber', 'purity', 'storageConditions', 'sdsUrl']
export function receiptDraftChanged(row: MaterialRecord): boolean {
  return Boolean(row.selected) || row.baseline !== JSON.stringify(receiptInputs.map(field => row[field]))
}
export function receiptDraft(item: MaterialRecord, date = localDate()): MaterialRecord {
  const row: MaterialRecord = { selected: false, expanded: false, quantity: formatScaled(item.remainingQtyM), warehouse: item.warehouse || '',
    manufacturer: item.manufacturer || '', manufacturerStatus: 'known', manufacturerReason: '', differenceReason: '',
    rejectedQuantity: '0', rejectedReason: '', batch: '', expiryDate: '', location: '', date,
    dateOverride: false, note: '', catalogId: item.catalogId || '', newName: item.name, newSpec: item.spec,
    newUnit: item.unit, newCategoryId: item.categoryId, newTrackingMode: 'unit', newRemark: '',
    casNumber: '', purity: '', storageConditions: '', sdsUrl: '', position: null,
    identity: JSON.stringify([item.catalogId, item.name, item.spec, item.unit, item.regionId, item.warehouse]) }
  row.baseline = JSON.stringify(receiptInputs.map(field => row[field]))
  return row
}
export function receiptCatalog(item: MaterialRecord, draft: MaterialRecord): MaterialRecord {
  if (item.catalogId) return {}
  if (draft.catalogId === 'new') return { newCatalog: {
    name: requiredText(draft.newName, '物资名称'), spec: requiredText(draft.newSpec, '规格'),
    unit: requiredText(draft.newUnit, '单位', 30), categoryId: Number(materialId(draft.newCategoryId)),
    trackingMode: draft.newTrackingMode, remark: draft.newRemark || '', casNumber: draft.casNumber || '',
    purity: draft.purity || '', storageConditions: draft.storageConditions || '', sdsUrl: draft.sdsUrl || ''
  } }
  if (!draft.catalogId) throw new Error('请选择匹配已有物资或建立新物资资料。')
  return { catalogId: Number(materialId(draft.catalogId)) }
}
export function receiptBody(item: MaterialRecord, row: MaterialRecord, catalog: MaterialRecord[] = []): MaterialRecord {
  const identity = JSON.stringify([item.catalogId, item.name, item.spec, item.unit, item.regionId, item.warehouse])
  if (row.identity !== identity) throw new Error('物资身份或归属已变化，原输入保留；请重新核对。')
  const quantity = scaledDecimal(row.quantity, 3, '合格数量', true)
  const rejected = scaledDecimal(row.rejectedQuantity || '0', 3, '拒收数量', true)
  if (quantity + rejected === 0 || quantity + rejected > item.remainingQtyM) throw new Error('合格与拒收合计须大于0，且不能超过剩余需求。')
  if (rejected) requiredText(row.rejectedReason, '拒收原因', 1000)
  if (row.manufacturerStatus === 'unknown') requiredText(row.manufacturerReason, '厂家未标明原因', 1000)
  else if (quantity) {
    const manufacturer = String(row.manufacturer || '').trim()
    if (manufacturer.length > 300 || /^(未标明|未知|不详)$/.test(manufacturer)) throw new Error('请填写真实厂家或留空，最多300个字符。')
    if (item.manufacturer && manufacturer !== item.manufacturer) requiredText(row.differenceReason, '厂家差异原因', 1000)
  }
  const master = catalog.find(entry => String(entry.id) === String(item.catalogId || row.catalogId))
  if ((master?.trackingMode || (row.catalogId === 'new' ? row.newTrackingMode : item.trackingMode)) === 'unit' &&
      (quantity % 1000 || rejected % 1000)) throw new Error('逐件物资须为整数瓶／件。')
  return { itemId: item.id, itemVersion: item.version, quantity: row.quantity,
    ...(quantity ? { amountPending: true, warehouse: row.warehouse || 'MAIN' } : { warehouse: '' }), date: row.date,
    rejectedQuantity: row.rejectedQuantity || '0', rejectedReason: row.rejectedReason,
    batch: row.batch, expiryDate: row.expiryDate, manufacturer: row.manufacturerStatus === 'unknown' ? '' : row.manufacturer,
    manufacturerStatus: row.manufacturerStatus, manufacturerReason: row.manufacturerReason, differenceReason: row.differenceReason,
    note: row.note, location: row.location, ...receiptCatalog(item, row) }
}
export function issueUnitCodes(value: string, quantity: number): string[] {
  const codes = value.trim().split(/\s+/).filter(Boolean)
  if (!codes.length || codes.length > 1000 || new Set(codes).size !== codes.length) throw new Error('单件编号不得重复，每次须选择1至1000件。')
  if (codes.length * 1000 !== quantity) throw new Error('单件编号数须等于申请数量。')
  return codes
}
export function validateArrivalFiles(files: File[]): void {
  if (!files.length || files.length > 10 || files.reduce((sum, file) => sum + file.size, 0) > 40 * 1024 * 1024) {
    throw new Error('清单须为1至10份，总大小最多40 MiB。')
  }
  const types: Record<string, string> = { jpg: 'image/jpeg', jpeg: 'image/jpeg', png: 'image/png', pdf: 'application/pdf' }
  for (const file of files) {
    if (!file.size || file.size > 20 * 1024 * 1024 || types[file.name.split('.').at(-1)?.toLowerCase() || ''] !== file.type) {
      throw new Error(`「${file.name}」须为非空JPEG、PNG或PDF，单份最多20 MiB。`)
    }
  }
}
export async function materialFile(file: File): Promise<{ name: string; mimeType: string; content: string }> {
  if (!file || !file.size || file.size > 20 * 1024 * 1024) throw new Error('请选择非空文件，单份最多20 MiB。')
  const content = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(new Error('文件读取失败，请重新选择。'))
    reader.onload = () => {
      const raw = String(reader.result)
      resolve(raw.slice(raw.indexOf(',') + 1))
    }
    reader.readAsDataURL(file)
  })
  return { name: file.name, mimeType: file.type || 'application/octet-stream', content }
}
export function originalPath(id: unknown, revision: unknown, excel = false): string {
  return `/api/lab/materials/requests/${materialId(id)}/snapshot${excel ? '/export.xlsx' : ''}?revision=${materialId(revision)}`
}
export const paperKinds = [{ value: 'request', label: '申报单' }, { value: 'acceptance', label: '验收单' }, { value: 'purchase', label: '采购单' }] as const
export type PaperKind = typeof paperKinds[number]['value']
export function paperPath(id: unknown, revision: unknown, kind: PaperKind, source: string, excel = false) {
  return `/api/lab/materials/requests/${materialId(id)}/paper${excel ? '.xlsx' : ''}?` + new URLSearchParams({ revision: materialId(revision), kind, source })
}
export function printMaterialSheet(sheet: HTMLElement, title: string, styles: string) {
  const popup = window.open('', '_blank', 'width=1200,height=850')
  if (!popup) throw new Error('打印窗口被阻止，请允许本站弹出窗口。')
  popup.opener = null
  popup.document.title = title
  const style = popup.document.createElement('style')
  style.textContent = styles
  popup.document.head.append(style)
  const button = popup.document.createElement('button')
  button.textContent = '系统打印／保存 PDF'
  button.onclick = () => popup.print()
  popup.document.body.append(button, sheet.cloneNode(true))
}
export function materialReportPath(type: 'requests' | 'issues', filters: MaterialRecord = {}): string {
  if (!['requests', 'issues'].includes(type)) throw new Error('报表类型无效。')
  const query = new URLSearchParams({ type })
  for (const key of ['q', 'status', 'from', 'to', 'acceptanceStatus', 'version', 'requestId', 'usage']) {
    const value = filters[key]
    if (value === undefined || value === null || value === '') continue
    if (key === 'version' && !['current', 'original'].includes(value)) throw new Error('报表版本无效。')
    query.set(key, key === 'requestId' ? materialId(value) : String(value))
  }
  return '/api/lab/materials/export.xlsx?' + query
}
export async function materialDownload(path: string, name: string): Promise<void> {
  if (!path.startsWith('/api/lab/materials/') || /[\\\r\n]/.test(path)) throw new Error('下载地址无效。')
  const blob = await checkedDownloadBlob(await requestBlob(path, { signal: AbortSignal.timeout(30000) }), name)
  const href = URL.createObjectURL(blob), link = document.createElement('a')
  link.href = href; link.download = name; link.click()
  setTimeout(() => URL.revokeObjectURL(href), 1000)
}
