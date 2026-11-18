export interface LabosUser {
  id: number
  display_name: string
  role: string
  permissions: string[]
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
  uncertain: boolean
  errors?: unknown[]

  constructor(message: string, status: number, body: Record<string, unknown> = {}) {
    super(message)
    this.name = 'LabosError'
    this.status = status
    this.code = typeof body.code === 'string' ? body.code : undefined
    this.uncertain = body.uncertain === true
    this.errors = Array.isArray(body.errors) ? body.errors : undefined
  }
}

export async function request<T>(url: string, options: RequestInit = {}): Promise<T> {
  if (!url.startsWith('/api/') || /[\\\r\n]/.test(url)) {
    throw new Error('Only local LabOS API paths are allowed')
  }
  const writing = !['GET', 'HEAD'].includes((options.method || 'GET').toUpperCase())
  let response: Response
  let data: any
  const headers = new Headers(options.headers)
  if (!headers.has('Content-Type')) headers.set('Content-Type', 'application/json')
  try {
    response = await fetch(url, {
      ...options,
      credentials: 'same-origin',
      headers,
      signal: options.signal || AbortSignal.timeout(15000)
    })
    data = await response.json()
  } catch {
    throw new LabosError(
      writing ? '请求结果暂时无法确认，请先检查最新状态。' : '无法连接服务，请检查连接后重试。',
      0,
      { uncertain: writing }
    )
  }
  if (!response.ok) {
    const error = new LabosError(
      typeof data?.error === 'string' ? data.error : '请求失败',
      response.status,
      data && typeof data === 'object' ? data : {}
    )
    if (writing && response.status >= 500) error.uncertain = true
    if (response.status === 401 && typeof window !== 'undefined') {
      window.dispatchEvent(new Event('labos-session-expired'))
    }
    throw error
  }
  return data as T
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
