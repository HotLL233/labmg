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
  materials: '物资管理', datahub: '导出与备份', management: '系统管理', permissions: '系统管理',
  assets: '设备台账', templates: '电子模板', trash: '回收站', audit: '审计日志', notifications: '通知中心'
}
export const recordModules = ['assets', 'templates']
export const hasPermission = (permissions: string[], permission: string) =>
  permissions.includes('*') || permissions.includes(permission)
export const inventoryViewerOnly = (permissions: string[]) =>
  hasPermission(permissions, 'materials.stock.view') && !hasPermission(permissions, 'materials.basic')

export function canOpenModule(target: string, permissions: string[]) {
  if (target === 'materials' && (hasPermission(permissions, 'materials.basic') || inventoryViewerOnly(permissions))) return true
  if (target === 'notifications') return hasPermission(permissions, 'materials.basic') || hasPermission(permissions, 'permissions.read')
  if (['management', 'permissions'].includes(target)) return hasPermission(permissions, 'permissions.read')
  if (target === 'datahub') return ['export.read', 'backup.read', 'backup.restore'].some(permission => hasPermission(permissions, permission))
  return Object.hasOwn(moduleTitles, target) && hasPermission(permissions, target + '.read')
}

export function modulePath(target: string) {
  if (recordModules.includes(target)) return '/records/' + target
  if (target === 'materials') return '/materials/inventory-reagent'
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
  // Reserved rows have native shortcuts. An explicit menu (even hidden) takes precedence.
  // Management has its own editable row: never resurrect it from the hidden permissions alias.
  for (const target of ['datahub', 'trash']) {
    const path = modulePath(target)
    const item = items.find(row => row.key === target && row.target === target)
    if (!item || paths.has(path) || !canOpenModule(target, permissions) || items.some(row => row !== item && modulePath(row.target) === path)) continue
    unique.push({ ...item, key: 'native-' + target, path, visible: 1 })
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
  if (path.startsWith('/borrow/')) return true
  if (['/auth/login', '/sso', '/403', '/404', '/500', '/'].includes(path)) return true
  if (pathModule(path) === 'materials' && inventoryViewerOnly(permissions)) return ['/materials', '/materials/inventory', '/materials/inventory-reagent', '/materials/inventory-consumable', '/materials/inventory-office'].includes(path)
  if (path === '/materials/quick-opening') {
    return hasPermission(permissions, 'materials.read') && (hasPermission(permissions, 'materials.stock.initialize') || hasPermission(permissions, 'materials.stock.adjust'))
  }
  if (/^\/materials\/acceptance(?:\/|$)/.test(path)) {
    return hasPermission(permissions, 'materials.read') || hasPermission(permissions, 'materials.receive') || hasPermission(permissions, 'materials.receipt.review')
  }
  return canOpenModule(pathModule(path), permissions)
}

export const managementSections = [
  { key: 'accounts', label: '人员账号' },
  { key: 'roles', label: '角色权限' },
  { key: 'navigation', label: '导航配置' },
  { key: 'dashboard', label: '工作台配置' },
  { key: 'integration', label: 'API 接入' },
  { key: 'sso', label: 'SSO 接入' },
  { key: 'notifications', label: '通知中心' }
]

export function isKnownAppPath(path: string) {
  if (['/', '/auth/login', '/sso', '/403', '/404', '/500', '/materials', '/management', '/management/permissions'].includes(path)) return true
  if (path.startsWith('/borrow/')) return /^\/borrow\/(stock|unit)\/[0-9a-f-]{36}$/i.test(path)
  if (/^\/(datahub|audit|trash)$/.test(path)) return true
  if (/^\/records\/(assets|templates)$/.test(path)) return true
  if (managementSections.some(({ key }) => path === '/management/' + key)) return true
  if (/^\/materials\/(inventory|inventory-reagent|inventory-consumable|inventory-office|catalog|purchase-catalog|requests|acceptance|issues|tools|prices|quick-opening|families|guest-borrows|incidents|inventory-counts|notifications)(\/([1-9]\d*|new|detail)(\/workbench)?)?$/.test(path)) return true
  return /^\/materials\/original\/[1-9]\d*$/.test(path)
}

export function safeNativeRedirect(value: unknown, permissions: string[]) {
  const first = ['materials', ...Object.keys(moduleTitles)].find(target => canOpenModule(target, permissions))
  const fallback = first ? modulePath(first) : '/403'
  if (typeof value !== 'string' || !value.startsWith('/') || value.startsWith('//') || /[\\\r\n]/.test(value)) return fallback
  const url = new URL(value, 'http://labos.local')
  const known = /^\/borrow\/(stock|unit)\/[0-9a-f-]{36}$/i.test(url.pathname)
    || /^\/(datahub|audit|trash)$/.test(url.pathname)
    || /^\/records\/(assets|templates)$/.test(url.pathname)
    || managementSections.some(({ key }) => url.pathname === '/management/' + key)
    || /^\/materials\/(inventory|inventory-reagent|inventory-consumable|inventory-office|catalog|purchase-catalog|requests|acceptance|issues|tools|prices|quick-opening|families|guest-borrows|incidents|inventory-counts|notifications)(\/([1-9]\d*|new|detail)(\/workbench)?)?$/.test(url.pathname)
    || /^\/materials\/original\/[1-9]\d*$/.test(url.pathname)
  return known && canOpenPath(url.pathname, permissions) ? url.pathname + url.search : fallback
}
