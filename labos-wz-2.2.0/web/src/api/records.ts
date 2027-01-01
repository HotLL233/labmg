import { LabosError, request, requestBlob } from './labos-client'
import { ElMessage } from 'element-plus'

export type RecordModule = 'archives' | 'templates' | 'finance' | 'assets' | 'quality' | 'contracts' | 'people'
export const calibrationLabels = { overdue: '已逾期', upcoming: '30日内到期', scheduled: '', missing: '未登记下次日期', attention: '校准待处理', retired: '已报废', hidden: '—' }
export interface LabRecord {
  id: number
  module: RecordModule
  title: string
  code: string
  category: string
  status: string
  owner: string
  due_date: string
  amount: number
  quantity: number
  data: Record<string, any>
  version: number
  created_at: string
  updated_at: string
  calibration?: { status: string; date?: string; due_on?: string; source: 'legacy' | 'record' | 'history' | 'none' }
  maintenance_cycle_days?: number | null
  maintenance_warn_days?: number
  last_maintenance_on?: string | null
  next_maintenance_on?: string | null
  labflow_instrument_code?: string | null
  maintenance_state?: 'overdue' | 'due_soon' | 'normal' | 'unset'
  maintenance_days_remaining?: number | null
  repair_count?: number
  repair_cost_total?: number
}
export const assetNumber = (row: LabRecord) => row.data.asset_no || row.code
const calibrationStatusAlias: Record<string, keyof typeof calibrationLabels> = {
  expired: 'overdue',
  soon: 'upcoming',
  valid: 'scheduled',
  none: 'missing'
}
export function calibrationText(row: LabRecord) {
  const due = row.calibration
  if (!due) return '—'
  const statusKey = (calibrationStatusAlias[due.status] || due.status) as keyof typeof calibrationLabels
  const dateText = due.date || due.due_on || ''
  return [dateText, calibrationLabels[statusKey] ?? '', (due.source === 'legacy' || due.source === 'record') ? '原台账日期' : ''].filter(Boolean).join(' · ')
}
export interface RecordField { key: string; label: string; type?: 'text' | 'number' | 'date' | 'select' | 'textarea'; options?: string[][] }
export interface RecordConfig { title: string; category: string; sectionKey: string; sections: string[][]; fields: RecordField[] }
const choices = (values: string[]) => values.map(value => [value, value])
export const recordConfigs: Record<RecordModule, RecordConfig> = {
  archives: {
    title: '资料档案', category: '资料类别', sectionKey: 'archive_type',
    sections: [['detection_records', '检测记录档案'], ['sample_registration', '样品登记档案'], ['method', '检测方法档案'], ['quality', '体系文件档案'], ['project', '项目资料档案'], ['equipment', '设备资料档案'], ['personnel', '人员能力档案']],
    fields: [{ key: 'version', label: '版本号' }, { key: 'keywords', label: '关键词' },
      { key: 'archive_type', label: '档案分区', type: 'select' }, { key: 'access_roles', label: '可查看角色' }, { key: 'archive_folder', label: '归档文件夹' }]
  },
  templates: {
    title: '电子模板', category: '模板类别', sectionKey: 'section',
    sections: [['equipment_use', '设备使用记录'], ['sample_receipt', '样品接收记录'], ['reagent_inout', '试剂出入库'], ['calibration', '检定校准'], ['maintenance', '维护保养']],
    fields: [{ key: 'section', label: '模板分区', type: 'select' }, { key: 'fields', label: '表单字段（逗号分隔）', type: 'textarea' }]
  },
  finance: {
    title: '收支管理', category: '费用科目', sectionKey: 'direction', sections: [['income', '收入'], ['expense', '支出'], ['budget', '预算']],
    fields: [{ key: 'direction', label: '收支方向', type: 'select' }, { key: 'account', label: '经费账户' }]
  },
  assets: {
    title: '设备台账', category: '资产类别', sectionKey: 'asset_stage',
    sections: [['purchase', '申购'], ['acceptance', '验收'], ['filing', '建档'], ['calibration', '检定/校准'], ['active', '投入使用'], ['check', '期间核查'], ['maintenance', '维护保养'], ['abnormal', '异常处理'], ['retired', '报废/处置']],
    fields: [{ key: 'model', label: '规格型号' }, { key: 'location', label: '存放地点' }, { key: 'asset_stage', label: '生命周期阶段', type: 'select' },
      { key: 'asset_no', label: '资产编号' }, { key: 'serial_no', label: '出厂序列号' }, { key: 'manufacturer', label: '生产厂家' },
      { key: 'supplier', label: '供应商' }, { key: 'purchase_date', label: '采购日期' }, { key: 'acceptance_date', label: '验收日期' },
      { key: 'installation_date', label: '安装日期' }, { key: 'calibration_due', label: '原台账校准到期' },
      { key: 'custodian', label: '责任人' }, { key: 'maintenance_cycle', label: '维护周期' },
      { key: 'template_record_id', label: '来源模板记录编号' }, { key: 'event_note', label: '本次阶段记录说明', type: 'textarea' }]
  },
  quality: {
    title: '体系文件', category: '文件类别', sectionKey: 'quality_section',
    sections: [['manual', '质量手册'], ['procedure', '程序文件'], ['instruction', '作业指导书'], ['form', '表单'], ['standard', '法定标准']],
    fields: [{ key: 'quality_section', label: '体系文件板块', type: 'select' }, { key: 'version', label: '版本号' },
      { key: 'is_current', label: '当前显示版本', type: 'select', options: choices(['是', '否']) }, { key: 'approver', label: '批准人' }]
  },
  contracts: {
    title: '委托单位与合同', category: '档案类别', sectionKey: 'category', sections: [['client', '委托单位'], ['contract', '合同'], ['project', '项目'], ['settlement', '结算']],
    fields: [{ key: 'client_name', label: '委托单位名称' }, { key: 'contract_no', label: '合同编号' },
      { key: 'contract_type', label: '合同类型', type: 'select', options: choices(['委托检测合同', '技术服务合同', '采购合同', '框架合同', '其他']) },
      { key: 'project_name', label: '关联项目' }, { key: 'contract_amount', label: '合同金额（元）', type: 'number' },
      { key: 'start_date', label: '合同开始日期', type: 'date' }, { key: 'end_date', label: '合同结束日期', type: 'date' },
      { key: 'settlement_status', label: '结算状态', type: 'select', options: choices(['未结算', '部分结算', '已结算']) }]
  },
  people: {
    title: '人员管理', category: '岗位/人员类别', sectionKey: 'section',
    sections: [['profile', '人员档案'], ['training', '培训记录'], ['authorization', '能力授权'], ['certificate', '证书资质'], ['evaluation', '能力评价']],
    fields: [{ key: 'section', label: '人员分区', type: 'select' }, { key: 'skills', label: '授权能力', type: 'textarea' },
      { key: 'certificate', label: '证书/资质', type: 'textarea' }, { key: 'training', label: '培训记录', type: 'textarea' }]
  }
}

export function recordModule(value: unknown): RecordModule {
  if (typeof value !== 'string' || !Object.hasOwn(recordConfigs, value)) throw new Error('记录模块无效。')
  return value as RecordModule
}
export function recordId(value: unknown): number {
  const id = Number(value)
  if (!/^[1-9]\d*$/.test(String(value)) || !Number.isSafeInteger(id)) throw new Error('记录编号无效。')
  return id
}
export function sectionValue(module: RecordModule, key: string): string {
  const entry = recordConfigs[module].sections.find(row => row[0] === key)
  return entry ? (recordConfigs[module].sectionKey === 'section' ? entry[0] : entry[1]) : ''
}
export function sectionOf(record: Pick<LabRecord, 'module' | 'category' | 'data'>): string {
  const config = recordConfigs[record.module]
  const value = config.sectionKey === 'category' ? record.category : record.data[config.sectionKey]
  return config.sections.find(row => row[0] === value || row[1] === value)?.[0] || String(value || '')
}
export function recordAllowed(permissions: string[], record: Pick<LabRecord, 'module' | 'category' | 'data'>, action: 'read' | 'write' | 'delete', roles: string[]): boolean {
  if (record.module === 'archives' && !roles.some(role => role.toUpperCase() === 'ADMIN')) {
    const allowed = String(record.data.access_roles || 'ADMIN').split(',').map(value => value.trim().toUpperCase())
    if (!allowed.includes('ALL') && !roles.some(role => allowed.includes(role.toUpperCase()))) return false
  }
  if (permissions.includes('*')) return true
  if (!permissions.includes(`${record.module}.${action}`)) return false
  const sections = recordConfigs[record.module].sections.map(row => row[0])
  const granted = sections.filter(key => permissions.includes(`${record.module}.${key}.${action}`))
  if (granted.length && granted.length < sections.length && !granted.includes(sectionOf(record))) return false
  return action === 'read' || recordAllowed(permissions, record, 'read', roles)
}
export function recordListPath(module: RecordModule, query: Record<string, unknown> = {}): string {
  const params = new URLSearchParams({ module: recordModule(module) })
  for (const key of ['q', 'from', 'to']) if (typeof query[key] === 'string' && query[key]) params.set(key, query[key] as string)
  return '/api/lab/records?' + params
}
export async function listRecords(module: RecordModule, query: Record<string, unknown> = {}): Promise<LabRecord[]> {
  const rows = await request<LabRecord[]>(recordListPath(module, query))
  if (!Array.isArray(rows) || rows.some(row => row.module !== module || !Number.isSafeInteger(row.id) || row.id < 1 ||
      typeof row.title !== 'string' || !row.data || typeof row.data !== 'object' || Array.isArray(row.data) || !Number.isSafeInteger(row.version) || row.version < 1)) {
    throw new Error('记录列表格式无效。')
  }
  return rows
}
export async function getRecord(module: RecordModule, id: number) {
  const row = await request<LabRecord>(`/api/lab/records/${recordId(id)}`)
  if (row?.id !== id || row.module !== module || !row.data || !Number.isSafeInteger(row.version)) throw new Error('记录不存在或不属于此模块。')
  return row
}
export function recordPayload(module: RecordModule, form: Record<string, any>, old?: LabRecord | null) {
  const data = { ...(old?.data || {}) }
  for (const field of recordConfigs[module].fields) {
    if (module === 'assets' && field.key === 'calibration_due' && old && (old.calibration?.source === 'history' || old.calibration?.status === 'hidden')) continue
    const value = form.data?.[field.key] ?? ''
    data[field.key] = field.key === 'fields' ? String(value).split(',').map(value => value.trim()).filter(Boolean) : value
  }
  if (!String(form.title || '').trim()) throw new Error('请输入名称。')
  for (const key of ['amount', 'quantity'] as const) if (!Number.isFinite(Number(form[key] ?? old?.[key] ?? 0))) throw new Error('金额和数量必须是有效数字。')
  return { module, title: String(form.title).trim(), code: String(form.code || ''), category: String(form.category || ''),
    status: String(form.status || ''), owner: String(form.owner || ''), due_date: String(form.due_date || ''),
    amount: form.amount ?? old?.amount ?? 0, quantity: form.quantity ?? old?.quantity ?? 0, data,
    ...(module === 'assets' ? {
      maintenance_cycle_days: form.maintenance_cycle_days ? Number(form.maintenance_cycle_days) : null,
      maintenance_warn_days: form.maintenance_warn_days ? Number(form.maintenance_warn_days) : 15,
      last_maintenance_on: String(form.last_maintenance_on || ''),
      next_maintenance_on: String(form.next_maintenance_on || ''),
      labflow_instrument_code: String(form.labflow_instrument_code || '')
    } : {}),
    ...(old ? { version: old.version } : {}) }
}
export async function saveRecord(module: RecordModule, form: Record<string, any>, old?: LabRecord | null) {
  const result = await request<LabRecord>(old ? `/api/lab/records/${recordId(old.id)}` : '/api/lab/records', {
    method: old ? 'PUT' : 'POST', body: JSON.stringify(recordPayload(module, form, old))
  })
  if (!result || !Number.isSafeInteger(result.id) || result.id < 1 || result.module !== module ||
      !Number.isSafeInteger(result.version) || result.version < 1 || !result.data || typeof result.data !== 'object' || Array.isArray(result.data)) {
    throw new LabosError('保存响应无法核实，请保留输入并核对最新记录，勿重复保存。', 0, { uncertain: true })
  }
  return result
}
export interface RecordFile { id: number; original_name: string; size: number; created_at: string; mime_type: string }
export function fileContent(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',', 2)[1] || '')
    reader.onerror = () => reject(new Error('读取文件失败，请重新选择。'))
    reader.readAsDataURL(file)
  })
}

// Art renders a normal anchor. Move only an activated record attachment through the authenticated transport;
// a bearer must never be embedded in a link or sent to a different origin.
function openFileLink(event: MouseEvent) {
  const a = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('.records-files a[href]') : null
  if (!a || event.defaultPrevented || event.button > 1 || a.origin !== location.origin) return
  const match = /^\/api\/(?:lab\/)?files\/([1-9]\d*)\/download$/.exec(a.pathname)
  if (!match || a.search || a.hash) return
  event.preventDefault()
  const name = a.closest('li')?.querySelector('strong')?.textContent || `附件-${match[1]}`
  void requestBlob(`/api/lab/files/${recordId(match[1])}/download`).then(blob => downloadBlob(blob, name))
    .catch(e => ElMessage.error(e instanceof Error ? e.message : '附件下载失败'))
}
if (typeof document !== 'undefined') {
  document.addEventListener('click', openFileLink)
  document.addEventListener('auxclick', openFileLink)
  import.meta.hot?.dispose(() => { document.removeEventListener('click', openFileLink); document.removeEventListener('auxclick', openFileLink) })
}
export function recordFiles(id: number) { return request<RecordFile[]>(`/api/lab/files?record_id=${recordId(id)}`) }
export function uploadRecordFile(id: number, file: File, content: string) {
  return request('/api/lab/files', { method: 'POST', body: JSON.stringify({ record_id: recordId(id), name: file.name, type: file.type, content }) })
}
function hasFormulaPrefix(text: string): boolean {
  if (!text) return false
  const first = text.charCodeAt(0)
  if (first === 0x09 || first === 0x0a || first === 0x0d || first === 0x00) return true
  let i = 0
  while (i < text.length) {
    const code = text.charCodeAt(i)
    if (code <= 0x20 || /\s/.test(text[i])) i++
    else break
  }
  if (i >= text.length) return false
  return '=+-@\uFF1D\uFF0B\uFF0D\uFF20'.includes(text[i])
}
export function csvCell(value: unknown): string {
  let text = String(value ?? '')
  if (typeof value !== 'number' && hasFormulaPrefix(text)) text = '\t' + text
  return '"' + text.replaceAll('"', '""') + '"'
}
export function recordCsv(module: RecordModule, rows: LabRecord[]): string {
  let headings: string[] = ['名称', '编号', '类别', '状态', '负责人', '日期']
  let body: unknown[][] = rows.map(row => [row.title, row.code, row.category, row.status, row.owner, row.due_date])
  if (module === 'archives') {
    headings = ['档案名称', '编号', '分区', '角色范围', '状态', '负责人', '日期']
    body = rows.map(row => [row.title, row.code, row.data.archive_type || row.category, row.data.access_roles, row.status, row.owner, row.due_date])
  } else if (module === 'assets') {
    headings = ['设备名称', '资产编号', '阶段', '规格型号', '序列号', '责任人', '地点', '校准到期', '状态']
    body = rows.map(row => [row.title, assetNumber(row), row.data.asset_stage || '建档', row.data.model, row.data.serial_no, row.data.custodian || row.owner, row.data.location, calibrationText(row), row.status])
  } else if (module === 'quality') {
    headings = ['文件名称', '编号', '二级板块', '版本', '当前显示', '批准人', '状态']
    body = rows.map(row => [row.title, row.code, row.data.quality_section, row.data.version, row.data.is_current, row.data.approver, row.status])
  } else if (module === 'contracts') {
    headings = ['名称', '编号', '类别', '委托单位', '合同类型', '关联项目', '合同金额', '结算状态', '状态']
    body = rows.map(row => [row.title, row.data.contract_no || row.code, row.category, row.data.client_name, row.data.contract_type, row.data.project_name, row.data.contract_amount, row.data.settlement_status, row.status])
  } else if (module === 'finance') {
    headings.push('收支方向', '经费账户', '金额（元）')
    body.forEach((row, index) => row.push(rows[index].data.direction, rows[index].data.account, rows[index].amount))
  }
  return '\uFEFF' + [headings, ...body].map(row => row.map(csvCell).join(',')).join('\r\n')
}
export function downloadBlob(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob), anchor = document.createElement('a')
  anchor.href = url; anchor.download = name; anchor.click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}
export interface MaintenanceAlertItem {
  id: number; title: string; code: string; owner: string; status: string
  maintenance_cycle_days: number | null; maintenance_warn_days: number
  last_maintenance_on: string | null; next_maintenance_on: string | null
  labflow_instrument_code: string | null; maintenance_state: 'overdue' | 'due_soon' | 'normal' | 'unset'
  days_remaining: number | null
}
export interface MaintenanceAlertsResponse { overdue: number; due_soon: number; total: number; items: MaintenanceAlertItem[] }
export function getMaintenanceAlerts(days?: number) {
  const qs = days && days > 0 ? `?days=${days}` : ''
  return request<MaintenanceAlertsResponse>(`/api/lab/records/maintenance-alerts${qs}`)
}
export function updateMaintenanceCycle(id: number, body: {
  maintenance_cycle_days?: number | null; maintenance_warn_days?: number
  last_maintenance_on?: string | null; next_maintenance_on?: string | null
  labflow_instrument_code?: string | null
}) {
  return request<LabRecord>(`/api/lab/records/${recordId(id)}/maintenance-cycle`, { method: 'PUT', body: JSON.stringify(body) })
}
export interface LabflowUsageResponse {
  configured: boolean; reachable: boolean; instrument_code: string; asset_title: string
  granularity: 'day' | 'week' | 'month'; message?: string
  series: Array<{ period: string; record_count: number; total_quantity: number }>
  summary: { total_records: number; total_quantity: number; active_days: number }
  methods?: Array<{ method_name: string; record_count: number; total_quantity: number }>
}
export function listLabflowInstruments() {
  return request<{ configured: boolean; reachable: boolean; items: Array<{ code: string; name: string; status?: string }>; message?: string }>('/api/lab/records/labflow-instruments')
}
export function getAssetLabflowUsage(id: number, params: { granularity: 'day' | 'week' | 'month'; from?: string; to?: string; code?: string }) {
  const qs = new URLSearchParams({ granularity: params.granularity })
  if (params.from) qs.set('from', params.from)
  if (params.to) qs.set('to', params.to)
  if (params.code) qs.set('code', params.code)
  return request<LabflowUsageResponse>(`/api/lab/records/${recordId(id)}/labflow-usage?${qs}`)
}
