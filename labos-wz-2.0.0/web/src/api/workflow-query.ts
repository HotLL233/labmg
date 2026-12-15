import { requestStates } from './material-request'
import { materialId } from './material-workbench'

export type WorkflowKind = 'requests' | 'acceptance' | 'issues'
export const issueUsages = [['', '全部'], ['returned', '有归还记录'], ['returnable', '可办理归还']]

export const workflowStatuses: Record<WorkflowKind, [string, string][]> = {
  requests: [['', '全部状态'], ['draft', '全部未提交'], ['pending_review', requestStates.pending_review], ['review_approved', `${requestStates.review_approved} · 待提交`], ['returned', requestStates.returned], ['submitted', requestStates.submitted], ['cancelled', requestStates.cancelled]],
  acceptance: [['open', '待办理'], ['pending', '待验收'], ['partial', '部分验收'], ['done', '已完成'], ['closed', '已结案'], ['all', '全部']],
  issues: [['', '全部状态'], ['pending', '待发放'], ['pending_review', '待复核'], ['issued', '已发放'], ['rejected', '已驳回'], ['cancelled', '已取消']]
}

export function workflowQuery(kind: WorkflowKind, input: Record<string, unknown>): Record<string, string> {
  if (!Object.hasOwn(workflowStatuses, kind)) throw new Error('业务类型无效。')
  const status = kind === 'issues' && input.status === 'overdue' ? '' :
    typeof input.status === 'string' ? input.status : kind === 'acceptance' ? 'open' : ''
  if (!workflowStatuses[kind].some(option => option[0] === status)) throw new Error('筛选状态无效，请清除条件后重试。')
  const page = typeof input.page === 'string' && /^[1-9]\d*$/.test(input.page) &&
    Number.isSafeInteger(Number(input.page)) ? input.page : '1'
  const query: Record<string, string> = {
    q: typeof input.q === 'string' ? input.q.trim() : '',
    status, page,
    pageSize: ['10', '20', '50'].includes(String(input.pageSize)) ? String(input.pageSize) : '10'
  }
  if (kind === 'issues' && typeof input.usage === 'string' && input.usage && !['issue', 'borrow'].includes(input.usage)) {
    if (!issueUsages.some(([value]) => value === input.usage)) throw new Error('归还筛选条件无效。')
    query.usage = input.usage
  }
  if (kind !== 'issues') for (const key of ['from', 'to']) {
    if (typeof input[key] === 'string' && input[key]) {
      if (!/^\d{4}-\d{2}-\d{2}$/.test(input[key])) throw new Error('日期格式无效。')
      query[key] = input[key]
    }
  }
  return query
}

export function workflowListPath(kind: WorkflowKind, input: Record<string, unknown>): string {
  const query = workflowQuery(kind, input)
  if (kind === 'acceptance') {
    query.acceptanceStatus = query.status
    query.status = 'submitted'
  }
  const params = new URLSearchParams(Object.entries(query).filter(([, value]) => value !== ''))
  return `/api/lab/materials/${kind === 'issues' ? 'issues' : 'requests'}?${params}`
}

export function workflowDetailPath(kind: WorkflowKind, value: unknown): string {
  if (!Object.hasOwn(workflowStatuses, kind)) throw new Error('业务类型无效。')
  return `/api/lab/materials/${kind === 'issues' ? 'issues' : 'requests'}/${materialId(value)}`
}
