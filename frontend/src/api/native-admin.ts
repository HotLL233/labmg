import { request, LabosError } from './labos-client'
import type { NavigationItem } from './native-navigation'

export interface RoleRow { role: string; permissions: string[] }
export interface PermissionData { catalog: string[]; sections: Record<string, string[]>; roles: RoleRow[]; roleNames: Record<string, string> }
export interface UserRow { id: number; username: string; display_name: string; role: string; roles: string[] }
export interface DashboardItem { key: string; label: string; description: string; kind: string; target: string; sort_order: number; visible: number | boolean }
export interface DashboardData { totals: Record<string, number>; finance: { income: number; expense: number }; warnings: number }
export interface AuditRow { id: number; created_at: string; user_id: number; display_name: string; action: string; entity: string; entity_id: number; detail: string }
export interface TrashRow { id: number; module: string; title: string; code: string; owner: string; deleted_at: string; version: number; data: Record<string, unknown> }

export const getNavigation = () => request<NavigationItem[]>('/api/ui-config/nav')
export const getDashboardItems = () => request<DashboardItem[]>('/api/ui-config/dashboard')
export const getDashboard = () => request<DashboardData>('/api/dashboard')
export const getPermissions = () => request<PermissionData>('/api/permissions')
export const getUsers = () => request<UserRow[]>('/api/users')
export const getAudit = (entity = '') => request<AuditRow[]>('/api/audit' + (entity ? '?entity=' + encodeURIComponent(entity) : ''))
export const getTrash = () => request<TrashRow[]>('/api/trash')
export const writeAdmin = <T = unknown>(url: string, method: 'POST' | 'PUT' | 'DELETE', body?: unknown) =>
  request<T>(url, { method, ...(body === undefined ? {} : { body: JSON.stringify(body) }) })

export interface AdminReviewRow { key: string; fields: Record<string, unknown>; deleted?: boolean; passwordChanged?: boolean }
export function adminReviewFields(section: string, row: Record<string, any>) {
  const allowed = section === 'accounts' ? ['id', 'username', 'display_name', 'roles', 'role', 'version']
    : section === 'roles' ? ['role', 'permissions', 'version']
      : ['key', 'label', 'description', 'target', 'sort_order', 'visible', ...(section === 'navigation' ? ['icon'] : ['kind']), 'version']
  return Object.fromEntries(allowed.filter(key => Object.hasOwn(row, key)).map(key => [key, row[key]]))
}
export function adminReviewIntent(section: string, url: string, method: string, payload: any): AdminReviewRow[] {
  const rows = section === 'accounts' && Array.isArray(payload?.rows) ? payload.rows : [payload || {}]
  return rows.map((row: Record<string, any>) => {
    const fields = adminReviewFields(section, row)
    const key = section === 'accounts' ? String(row.username || '') : section === 'roles' ? String(row.role || decodeURIComponent(url.split('/').at(-1) || '')) : String(row.key || decodeURIComponent(url.split('/').at(-1) || ''))
    if (section === 'roles') fields.role = key
    return { key, fields, ...(method === 'DELETE' ? { deleted: true } : {}), ...(section === 'accounts' && row.password ? { passwordChanged: true } : {}) }
  })
}

export async function downloadAdmin(url: string, name: string) {
  if (!url.startsWith('/api/') || /[\\\r\n]/.test(url)) throw Error('只能下载本站文件。')
  const response = await fetch(url, { credentials: 'same-origin' })
  if (!response.ok) {
    if (response.status === 401) window.dispatchEvent(new Event('labos-session-expired'))
    const body = await response.json().catch(() => ({}))
    throw new LabosError(body.error || '下载失败。', response.status, body)
  }
  const objectUrl = URL.createObjectURL(await response.blob())
  const link = document.createElement('a')
  link.href = objectUrl; link.download = name
  document.body.append(link); link.click(); link.remove()
  setTimeout(() => URL.revokeObjectURL(objectUrl), 1000)
}

export function downloadCsv(rows: unknown[][], name: string) {
  const cell = (value: unknown) => {
    let text = String(value ?? '')
    if (/^[\s\u0000-\u001f]*[=+@-]/.test(text)) text = "'" + text
    return '"' + text.replaceAll('"', '""') + '"'
  }
  const url = URL.createObjectURL(new Blob(['\ufeff' + rows.map(row => row.map(cell).join(',')).join('\r\n')], { type: 'text/csv;charset=utf-8' }))
  const link = document.createElement('a'); link.href = url; link.download = name
  document.body.append(link); link.click(); link.remove()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

export function adminError(error: unknown) {
  if (!(error instanceof Error)) return String(error)
  const details = error instanceof LabosError && Array.isArray(error.errors) ? error.errors : []
  return [error.message, ...details.map((entry: any) => `${entry.row ? '第 ' + entry.row + ' 行 ' : ''}${entry.column ? entry.column + ' 列 ' : ''}${entry.field || ''}：${entry.message || '请检查此处'}`)].join('\n')
}
