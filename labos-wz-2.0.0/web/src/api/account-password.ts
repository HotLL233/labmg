export const passwordRule = '密码须为5至64字符且UTF-8不超过72字节。'

export function newPasswordProblem(password: string, confirmation: string): string {
  if (!password.trim() || password.length < 5 || password.length > 64 || new TextEncoder().encode(password).length > 72) return passwordRule
  return password === confirmation ? '' : '两次输入的新密码不一致。'
}
