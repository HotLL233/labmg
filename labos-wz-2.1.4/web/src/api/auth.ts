import { request, checkedUser, setToken, type LabosUser, type Session, LabosError } from './labos-client'
import { useUserStore } from '@/store/modules/user'
import { recordModules } from './native-navigation'

if (typeof window !== 'undefined') window.addEventListener('labos-session-expired', () => {
  const user = useUserStore()
  if (user.isLogin) {
    user.sessionError = ''
    user.logOut()
  }
})

interface Identity {
  user: { userId: number; userName: string; nickName?: string; email?: string }
  roles: string[]
  permissions: string[]
}

export const normalizePerm = (permission: string) => permission === '*:*:*' ? '*' : permission.replaceAll(':', '.')

function artButtons(keys: string[]) {
  const buttons = new Set(keys.map(normalizePerm)), grants = new Set(keys)
  // Keep D9 marks; the unchanged record pages also compare the T03 legacy module/partition aliases.
  // Derive display aliases only when the coarse API and exact module grant are both present.
  for (const key of keys) {
    const m = /^records:([a-z]+):(?:([a-z_]+):)?(read|write|delete)$/.exec(key)
    if (!m || !(recordModules.includes(m[1]) || m[1] === 'materials')) continue
    const [, module, section, action] = m
    const scope = module === 'materials' ? 'materials' : 'records:' + module
    if (module === 'materials' && action !== 'read' || !grants.has('records:read') || !grants.has(scope + ':read') ||
        !grants.has('records:' + action) || !grants.has(scope + ':' + action)) continue
    buttons.add([module, section, action].filter(Boolean).join('.'))
  }
  return [...buttons]
}

export function userInfo(user: LabosUser): Api.Auth.UserInfo {
  checkedUser(user)
  return {
    userId: user.id,
    userName: user.display_name,
    account: user.account,
    roles: user.role.split(',').filter(Boolean),
    buttons: artButtons(user.permissions),
    email: user.email || ''
  }
}

export async function fetchSession(): Promise<Session> {
  let user: LabosUser | null = null
  try {
    const info = await request<Identity>('/api/getInfo')
    if (!info?.user || !Array.isArray(info.roles) || !info.roles.every(r => typeof r === 'string') ||
        (info.user.email != null && typeof info.user.email !== 'string')) throw new Error('会话信息格式无效，请重新加载。')
    user = checkedUser({ id: info.user.userId, display_name: info.user.nickName || info.user.userName,
      account: info.user.userName, role: info.roles.join(','), permissions: info.permissions, email: info.user.email || '' })
  } catch (error) {
    if (!(error instanceof LabosError) || error.status !== 401) throw error
  }
  return { user, appVersion: __APP_VERSION__, setupRequired: false }
}

export async function fetchLogin(params: { username: string; password: string; code?: string; uuid?: string; rememberSession?: boolean }) {
  const result = await request<{ token: string }>('/api/login', {
    method: 'POST', body: JSON.stringify(params)
  })
  setToken(result.token, params.rememberSession)
  return fetchGetUserInfo()
}

export async function fetchSsoLogin(ticket: string, rememberSession = false) {
  const result = await request<{ token: string }>('/api/lab/sso/login', {
    method: 'POST', body: JSON.stringify({ ticket, rememberSession })
  })
  setToken(result.token, rememberSession)
  return fetchGetUserInfo()
}

export const logout = () => request('/api/logout', { method: 'POST' })

export async function fetchGetUserInfo() {
  const result = await fetchSession()
  if (!result.user) throw new LabosError('登录已失效，请重新登录。', 401)
  return userInfo(result.user)
}
