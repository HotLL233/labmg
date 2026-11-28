export type WorkflowKind = 'requests' | 'acceptance' | 'issues'

export const workflowStatuses: Record<WorkflowKind, [string, string][]> = {
  requests: [['', '全部状态'], ['draft', '全部未提交'], ['pending_review', '待复核'], ['review_approved', '审核通过 · 待提交'], ['returned', '已退回'], ['submitted', '已提交'], ['cancelled', '已取消']],
  acceptance: [['open', '待办理'], ['pending', '待验收'], ['partial', '部分验收'], ['done', '已完成'], ['closed', '已结案'], ['all', '全部']],
  issues: [['', '全部状态'], ['pending', '待发放'], ['pending_review', '待复核'], ['issued', '已发放'], ['overdue', '借用已逾期'], ['rejected', '已驳回'], ['cancelled', '已取消']]
}

export function workflowQuery(kind: WorkflowKind, input: Record<string, unknown>): Record<string, string> {
  if (!Object.hasOwn(workflowStatuses, kind)) throw new Error('业务类型无效。')
  const status = typeof input.status === 'string' ? input.status : kind === 'acceptance' ? 'open' : ''
  if (!workflowStatuses[kind].some(option => option[0] === status)) throw new Error('筛选状态无效，请清除条件后重试。')
  const page = typeof input.page === 'string' && /^[1-9]\d*$/.test(input.page) &&
    Number.isSafeInteger(Number(input.page)) ? input.page : '1'
  const query: Record<string, string> = {
    q: typeof input.q === 'string' ? input.q.trim() : '',
    status, page,
    pageSize: ['10', '20', '50'].includes(String(input.pageSize)) ? String(input.pageSize) : '10'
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
  if (!Object.hasOwn(workflowStatuses, kind) || typeof value !== 'string' ||
      !/^[1-9]\d*$/.test(value) || !Number.isSafeInteger(Number(value))) {
    throw new Error('业务编号无效。')
  }
  return `/api/lab/materials/${kind === 'issues' ? 'issues' : 'requests'}/${value}`
}
