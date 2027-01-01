import { materialId, requiredText, workOperation, type MaterialRecord } from './material-workbench'

export const requestStates: Record<string, string> = {
  draft: '草稿', pending_review: '待主任审核', review_approved: '主任审核通过',
  returned: '已退回', submitted: '已提交', cancelled: '已作废'
}

type RequestActionDetails = {
  label: string
  permission: string
  path: string
  description: string
  reason?: string
  danger?: boolean
}

export const requestActions = {
  send: { label: '送主任审核', permission: 'canRequestReview', path: '/review/request', description: '送审后草稿锁定。主任审核通过后，由物资管理员正式提交。' },
  withdraw: { label: '撤回送审', permission: 'canWithdrawReview', path: '/review/withdraw', description: '撤回后可按权限修改或删除草稿。正式提交前须重新送审。' },
  approve: { label: '审核通过', permission: 'canApproveReview', path: '/review/approve', description: '请先核对申报明细。审核通过后，由物资管理员正式提交，不会入库。' },
  return: { label: '退回修改', permission: 'canReturnReview', path: '/review/return', description: '退回后可修改申报，正式提交前须重新送审。', reason: '退回原因' },
  submit: { label: '正式提交申报', permission: 'canSubmit', path: '/submit', description: '提交后固定原单并进入待验收。后续修订需要记录原因。' },
  cancel: { label: '作废申报单', permission: 'canCancel', path: '/cancel', description: '作废后保留单据与原因，不能再办理验收。', reason: '作废原因', danger: true },
  delete: { label: '删除草稿', permission: 'canDelete', path: '', description: '将删除整张草稿及其明细、附件，无法恢复。', reason: '删除原因', danger: true }
} satisfies Record<string, RequestActionDetails>

export type RequestAction = keyof typeof requestActions
export type RequestActionTarget = { action: RequestAction; row: MaterialRecord }

export function requestActionDetails(action: RequestAction): RequestActionDetails {
  return requestActions[action]
}

export function requestActionOperation({ action, row }: RequestActionTarget, reason: string) {
  const details = requestActionDetails(action)
  if (row[details.permission] !== true) throw new Error('当前单据不可办理此操作，请刷新后核对。')
  return workOperation(`/api/materials/requests/${materialId(row.id)}${details.path}`, {
    requestVersion: row.version,
    ...(details.reason ? { reason: requiredText(reason, details.reason, 1000) } : {})
  }, details.path.startsWith('/review/'), action === 'delete' ? 'DELETE' : 'POST')
}

export function isDepartmentRequest(row: MaterialRecord): boolean {
  return Boolean(row.collaborativeDepartmentId || row.collaborativeDeadline)
}

export function departmentFillState(row: MaterialRecord): string {
  if (!isDepartmentRequest(row)) return '—'
  if (!row.collaborativeDepartmentId) return '归属待核对'
  if (row.status !== 'draft') return '已结束'
  if (row.reviewRequestedAt) return '送审锁定'
  if (!row.collaborativeDeadline) return '不限时'
  return row.collaborativeOpen ? '填报中' : '已截止'
}

export function requestNextStep(row: MaterialRecord): string {
  const department = isDepartmentRequest(row)
  switch (row.reviewState || row.status) {
    case 'pending_review': return '实验室主任 · 审核申报'
    case 'review_approved': return '物资管理员 · 正式提交'
    case 'returned': return `${department ? '物资管理员' : '填报人'} · 核对明细后重新送审`
    case 'submitted':
      if (row.progress?.status === 'done') return '验收完毕'
      if (row.progress?.status === 'closed') return '已差缺结案'
      return row.progress?.status === 'partial' ? '部分验收 · 验收人员办理剩余到货' : '待验收 · 验收人员办理到货'
    case 'draft':
      if (department && !row.itemCount) return row.collaborativeDeadline && !row.collaborativeOpen ? '物资管理员 · 补充明细' : '部门成员 · 填写申报明细'
      if (row.reviewRequired) return `${department ? '物资管理员' : '填报人'} · 重新送审`
      if (department) return '物资管理员 · 可送主任审核或正式提交'
      return row.itemCount ? '可送主任审核，物资管理员也可直接提交' : '填报人 · 完善明细'
    default: return ''
  }
}
