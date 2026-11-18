import { request, checkedUser, type LabosUser, type Session, LabosError } from './labos-client'

export function userInfo(user: LabosUser): Api.Auth.UserInfo {
  checkedUser(user)
  return {
    userId: user.id,
    userName: user.display_name,
    roles: user.role.split(',').filter(Boolean),
    buttons: user.permissions,
    email: ''
  }
}

export async function fetchSession(): Promise<Session> {
  const result = await request<Session>('/api/auth/me')
  checkedUser(result.user)
  if (typeof result.appVersion !== 'string' || typeof result.setupRequired !== 'boolean') {
    throw new Error('会话信息格式无效，请重新加载。')
  }
  return result
}

export async function fetchLogin(params: { username: string; password: string }) {
  const result = await request<{ user: LabosUser }>('/api/auth/login', {
    method: 'POST', body: JSON.stringify(params)
  })
  checkedUser(result.user)
  if (!result.user) throw new Error('登录未返回有效账号。')
  return userInfo(result.user)
}

export async function fetchGetUserInfo() {
  const result = await fetchSession()
  if (!result.user) throw new LabosError('登录已失效，请重新登录。', 401)
  return userInfo(result.user)
}
