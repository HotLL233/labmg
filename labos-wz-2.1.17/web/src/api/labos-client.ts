export interface LabosUser {
  id: number
  display_name: string
  account?: string
  role: string
  permissions: string[]
  email?: string
}

export interface Session {
  user: LabosUser | null
  appVersion: string
  setupRequired: boolean
  setupUsername?: string
}

export class LabosError extends Error {
  status: number
  code?: string
  captchaRequired: boolean
  uncertain: boolean
  errors?: unknown[]

  constructor(message: string, status: number, body: Record<string, unknown> = {}) {
    super(message)
    this.name = 'LabosError'
    this.status = status
    this.code = typeof body.code === 'string' ? body.code : undefined
    this.captchaRequired = body.captchaRequired === true
    this.uncertain = body.uncertain === true
    this.errors = Array.isArray(body.errors) ? body.errors : undefined
  }
}

/** Cryptographic UUID usable in local HTTP contexts where randomUUID is unavailable. */
export function secureId(): string {
  if (!globalThis.crypto?.getRandomValues) throw new Error('浏览器无法安全生成操作编号，请更换浏览器或使用 HTTPS。')
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID()
  const bytes=crypto.getRandomValues(new Uint8Array(16));bytes[6]=(bytes[6]&15)|64;bytes[8]=(bytes[8]&63)|128
  const value=Array.from(bytes,x=>x.toString(16).padStart(2,'0')).join('')
  return `${value.slice(0,8)}-${value.slice(8,12)}-${value.slice(12,16)}-${value.slice(16,20)}-${value.slice(20)}`
}

export function token(): string {
  return document.cookie.match(/(?:^|;\s*)LabOS-WZ-Token=([A-Za-z0-9._-]+)(?:;|$)/)?.[1] || ''
}

function cookieScope() {
  return 'Path=/; SameSite=Strict' + (location.protocol === 'https:' ? '; Secure' : '')
}

export function setToken(value: string, remember = false) {
  if (typeof value !== 'string' || !/^[A-Za-z0-9._-]+$/.test(value)) throw new Error('登录未返回有效令牌。')
  document.cookie = `LabOS-WZ-Token=${value}; ${cookieScope()}${remember ? "; Max-Age=604800" : ""}`
}

export function clearToken() {
  document.cookie = `LabOS-WZ-Token=; Max-Age=0; ${cookieScope()}`
}

export function mountBasePath(): string {
  if (typeof window !== 'undefined' && (window.location.pathname === '/wz' || window.location.pathname.startsWith('/wz/'))) {
    return '/wz'
  }
  return ''
}

function apiBasePrefix(): string {
  return mountBasePath() ? '/wz/prod-api' : '/api'
}

function apiPath(url: string): string {
  if (!url.startsWith('/api/') || /[\\\r\n]/.test(url)) {
    throw new Error('Only local LabOS API paths are allowed')
  }
  const { pathname, search } = new URL(url, location.origin)
  if (pathname !== url.split(/[?#]/, 1)[0]) throw new Error('Only local LabOS API paths are allowed')
  const prefix = apiBasePrefix()
  // The unchanged Art shell still passes its logical logout and business paths here.
  if (pathname === '/api/auth/logout') return prefix + '/logout' + search
  if (/^\/api\/(login|getInfo|logout|captchaImage)$/.test(pathname) || pathname.startsWith('/api/lab/')) return prefix + pathname.slice('/api'.length) + search
  return prefix + '/lab/' + pathname.slice('/api/'.length) + search
}

export function isAbortError(error: unknown): boolean {
  return error instanceof DOMException && error.name === 'AbortError'
}

function combineSignals(a: AbortSignal, b: AbortSignal): AbortSignal {
  if (typeof AbortSignal.any === 'function') return AbortSignal.any([a, b])
  const ctrl = new AbortController()
  const onAbort = () => ctrl.abort()
  if (a.aborted || b.aborted) { ctrl.abort(); return ctrl.signal }
  a.addEventListener('abort', onAbort, { once: true })
  b.addEventListener('abort', onAbort, { once: true })
  return ctrl.signal
}

async function transfer(url: string, options: RequestInit, download: boolean): Promise<unknown> {
  const path = apiPath(url)
  const writing = !['GET', 'HEAD'].includes((options.method || 'GET').toUpperCase())
  const sentToken = token()
  const headers = new Headers(options.headers)
  if (sentToken) headers.set('Authorization', 'Bearer ' + sentToken)
  else headers.delete('Authorization')
  if (!download && !(options.body instanceof FormData) && !headers.has('Content-Type')) headers.set('Content-Type', 'application/json')
  const timeoutSignal = AbortSignal.timeout(15000)
  const signal = options.signal ? combineSignals(options.signal, timeoutSignal) : timeoutSignal
  try {
    const response = await fetch(path, {
      ...options,
      mode: 'same-origin', credentials: 'omit', redirect: 'error',
      headers,
      signal
    })
    const file = download && response.ok ? await response.blob() : undefined
    const data = file ? (/\bjson\b/i.test(file.type) ? JSON.parse(await file.text()) : null)
      : response.ok ? await response.json() : await response.json().catch(() => null)
    const status = response.ok && typeof data?.code === 'number' ? data.code : response.status
    if (!response.ok || status < 200 || status >= 300) {
      const error = new LabosError(data?.msg || data?.error || '请求失败', status, data ?? {})
      if (writing && status >= 500) error.uncertain = true
      if (status === 401 && token() === sentToken) {
        clearToken()
        window.dispatchEvent(new Event('labos-session-expired'))
      }
      throw error
    }
    const prefix = apiBasePrefix()
    if (path === prefix + '/logout' && writing && token() === sentToken) clearToken()
    if (file) return file
    return path.startsWith(prefix + '/lab/') && data?.code === 200 && Object.hasOwn(data, 'data') ? data.data : data
  } catch (error) {
    if (error instanceof LabosError) throw error
    if (options.signal?.aborted) throw error
    throw new LabosError(
      writing ? '请求结果暂时无法确认，请先检查最新状态。' : '无法连接服务，请检查连接后重试。',
      0,
      { uncertain: writing }
    )
  }
}

export function request<T>(url: string, options: RequestInit = {}): Promise<T> {
  return transfer(url, options, false) as Promise<T>
}

export function requestBlob(url: string, options: RequestInit = {}): Promise<Blob> {
  return transfer(url, options, true) as Promise<Blob>
}

/** Prevent an HTML/error fallback from being saved as an Excel workbook. */
export async function checkedDownloadBlob(blob: Blob, name: string): Promise<Blob> {
  if (name.toLowerCase().endsWith('.xlsx')) {
    const signature = new Uint8Array(await blob.slice(0, 4).arrayBuffer())
    if (signature.length !== 4 || signature[0] !== 0x50 || signature[1] !== 0x4b || signature[2] !== 0x03 || signature[3] !== 0x04)
      throw new Error('下载内容不是有效的 Excel 工作簿，请刷新后重试或联系管理员。')
  }
  return blob
}

export function checkedUser(user: LabosUser | null): LabosUser | null {
  if (user === null) return null
  if (!user || !Number.isSafeInteger(user.id) || user.id < 1 ||
      typeof user.role !== 'string' || typeof user.display_name !== 'string' ||
      !Array.isArray(user.permissions) || !user.permissions.every(p => typeof p === 'string')) {
    throw new Error('账号信息格式无效，请重新登录。')
  }
  return user
}

export function legacyOriginalUrl(hash: string, legacyUrl: string, origin: string): string | null {
  const match = /^#material-original=([1-9]\d*)&revision=([1-9]\d*)$/.exec(hash)
  if (!match || !match.slice(1).every(value => Number.isSafeInteger(Number(value)))) return null
  const url = new URL(legacyUrl, origin)
  if (!['http:', 'https:'].includes(url.protocol)) return null
  url.hash = hash
  return url.href
}

export function nativeOriginalPath(hash: string): string | null {
  const match = /^#material-original=([1-9]\d*)&revision=([1-9]\d*)$/.exec(hash)
  if (!match || !match.slice(1).every(value => Number.isSafeInteger(Number(value)))) return null
  return `/materials/original/${match[1]}?revision=${match[2]}`
}

export function formatScaled(value: unknown, scale = 1000): string {
  if (!Number.isSafeInteger(value)) return '—'
  const n = value as number
  const digits = String(scale).length - 1
  const fraction = String(Math.abs(n) % scale).padStart(digits, '0').replace(/0+$/, '')
  return `${n < 0 ? '-' : ''}${Math.trunc(Math.abs(n) / scale)}${fraction ? '.' + fraction : ''}`
}
