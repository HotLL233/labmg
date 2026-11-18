export interface NavigationItem {
  key: string
  label: string
  icon: string
  description: string
  target: string
  sort_order: number
  visible: number | boolean
}

export const moduleTitles: Record<string, string> = {
  dashboard: '工作台', archives: '资料档案', templates: '电子模板', finance: '收支管理',
  assets: '设备管理', materials: '物资管理', quality: '体系文件', contracts: '委托单位与合同',
  people: '人员档案', datahub: '导出与备份', management: '系统管理', permissions: '系统管理',
  audit: '审计日志', trash: '回收站'
}
export const recordModules = ['archives', 'templates', 'finance', 'assets', 'quality', 'contracts', 'people']
export const hasPermission = (permissions: string[], permission: string) =>
  permissions.includes('*') || permissions.includes(permission)

export function canOpenModule(target: string, permissions: string[]) {
  if (target === 'materials') return true
  if (['management', 'permissions'].includes(target)) return hasPermission(permissions, 'permissions.read')
  if (target === 'datahub') return ['export.read', 'backup.read', 'backup.restore'].some(permission => hasPermission(permissions, permission))
  return Object.hasOwn(moduleTitles, target) && hasPermission(permissions, target + '.read')
}

export function modulePath(target: string) {
  if (recordModules.includes(target)) return '/records/' + target
  if (target === 'materials') return '/materials/inventory'
  if (target === 'permissions') return '/management/accounts'
  if (target === 'management') return '/management/accounts'
  return Object.hasOwn(moduleTitles, target) ? '/' + target : ''
}

export function visibleNavigation(items: NavigationItem[], permissions: string[]) {
  return items.filter(item => item.visible !== false && item.visible !== 0 && canOpenModule(item.target, permissions))
    .sort((a, b) => a.sort_order - b.sort_order || a.key.localeCompare(b.key))
    .map(item => ({ ...item, path: modulePath(item.target) })).filter(item => item.path)
}

export function shellNavigation(items: NavigationItem[], permissions: string[]) {
  const configured = visibleNavigation(items, permissions)
  const paths = new Set<string>()
  const unique = configured.filter(item => {
    if (paths.has(item.path)) return false
    paths.add(item.path)
    return true
  })
  // The server always hides these legacy keys; keep their functions reachable once.
  const reserved = ['people', 'permissions', 'datahub', 'trash']
  for (const key of reserved) {
    const target = key === 'permissions' ? 'management' : key
    const path = modulePath(target)
    if (!canOpenModule(target, permissions) || paths.has(path)) continue
    const item = items.find(row => row.key === key && modulePath(row.target) === path)
    unique.push({ key: 'native-' + key, target, path, label: item?.label || moduleTitles[target], icon: item?.icon || '', description: item?.description || '', sort_order: item?.sort_order ?? 999, visible: 1 })
    paths.add(path)
  }
  return unique.sort((a, b) => a.sort_order - b.sort_order || a.key.localeCompare(b.key))
}

export function pathModule(path: string) {
  if (path.startsWith('/materials')) return 'materials'
  const record = /^\/records\/([^/]+)$/.exec(path)
  if (record) return record[1]
  return path.split('/')[1] || 'dashboard'
}

export function canOpenPath(path: string, permissions: string[]) {
  if (['/auth/login', '/403', '/404', '/500', '/'].includes(path)) return true
  return canOpenModule(pathModule(path), permissions)
}

export function safeNativeRedirect(value: unknown, permissions: string[]) {
  if (typeof value !== 'string' || !value.startsWith('/') || value.startsWith('//') || /[\\\r\n]/.test(value)) return '/materials/inventory'
  const url = new URL(value, 'http://labos.local')
  const known = /^\/(dashboard|datahub|audit|trash)$/.test(url.pathname)
    || /^\/records\/(archives|templates|finance|assets|quality|contracts|people)$/.test(url.pathname)
    || /^\/management\/(accounts|roles|navigation|dashboard)$/.test(url.pathname)
    || /^\/materials\/(inventory|catalog|requests|acceptance|issues|tools)(\/([1-9]\d*|new|detail)(\/workbench)?)?$/.test(url.pathname)
    || /^\/materials\/original\/[1-9]\d*$/.test(url.pathname)
  return known && canOpenPath(url.pathname, permissions) ? url.pathname + url.search : '/materials/inventory'
}
