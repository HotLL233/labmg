<template>
  <section class="labos-workspace" :aria-busy="loading || busy">
    <ElTabs v-model="logType" @tab-change="changeLogType"><ElTabPane label="业务审计" name="business" :disabled="loading || busy || uncertain" /><ElTabPane label="操作记录" name="operations" :disabled="loading || busy || uncertain" /><ElTabPane label="登录记录" name="logins" :disabled="loading || busy || uncertain" /></ElTabs>
    <template v-if="logType === 'business'">
    <div class="native-toolbar">
      <div class="audit-filters">
        <label>对象模块<ElSelect v-model="entity" :disabled="busy || uncertain || loading" @change="load(1)"><ElOption v-for="(label, key) in modules" :key="key" :label="label" :value="key" /></ElSelect></label>
        <span class="labos-count">共 {{ total }} 条，当前页 {{ rows.length }} 条</span>
      </div>
      <div><ElButton :icon="Refresh" circle title="刷新日志" aria-label="刷新日志" :loading="loading" @click="load(page)" /><ElButton v-if="can('export.read')" :icon="Download" :disabled="loading || !rows.length" @click="exportRows">导出当前页</ElButton></div>
    </div>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p><p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <div class="labos-table labos-record-table"><ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false" row-key="id" border empty-height="auto" empty-text="暂无审计日志" column-settings-key="audit-business" :pagination="pagination" :pagination-options="paginationOptions" @pagination:current-change="load">
      <template #action="{ row }"><span :title="row.action">{{ actionText(row.action) }}</span></template>
      <template #entity="{ row }"><span :title="row.entity">{{ entityText(row.entity) }}</span></template>
      <template #detail="{ row }"><span class="labos-note">{{ row.detail || '—' }}</span></template>
      <template #actions="{ row }"><ElButton v-if="can('audit.delete')" type="danger" link :icon="Delete" :disabled="busy || uncertain" @click="remove(row.id)">删除</ElButton></template>
    </ArtTable></div>
    <details v-if="can('audit.delete')" class="native-section"><summary class="audit-cleanup">日志清理</summary><div class="native-toolbar"><label>截止日期（含当天）<ElInput v-model="before" type="date" :disabled="busy || uncertain" /></label><ElButton type="danger" :icon="Delete" :disabled="busy || uncertain || loading" @click="clear">清理当前筛选日志</ElButton></div></details>
    </template>
    <template v-else>
      <div class="native-toolbar"><span class="labos-count">{{ logType === 'operations' ? '系统记录的后台操作；不显示请求正文及响应内容。' : '系统登录记录；不显示密码和验证码。' }}</span><div><ElButton :icon="Refresh" circle title="刷新日志" aria-label="刷新日志" :loading="loading" @click="loadOther" /><ElButton v-if="can('export.read')" :icon="Download" :disabled="loading || !otherRows.length" @click="exportOther">导出当前页</ElButton></div></div>
      <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
      <div class="labos-table"><ArtTable :data="otherRows" :columns="otherColumns" :loading="loading" :show-table-header="false" row-key="id" border empty-height="auto" empty-text="暂无记录" :column-settings-key="`audit-${logType}`" :pagination="otherPagination" :pagination-options="paginationOptions" @pagination:current-change="changeOtherPage"><template #result="{ row }"><ElTag :type="String(row.status) === '0' ? 'success' : 'danger'">{{ String(row.status) === '0' ? (logType === 'operations' ? '正常返回' : '成功') : '异常' }}</ElTag></template></ArtTable></div>
      <p class="labos-count">{{ logType === 'operations' ? '操作记录由系统异步记录，显示结果为接口返回状态；未覆盖的历史操作无法补录。' : '登录记录由系统异步记录。' }}</p>
    </template>
  </section>
</template>
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { Delete, Download, Refresh } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { adminError, downloadCsv, getAudit, writeAdmin, type AuditRow } from '@/api/native-admin'
import { LabosError, request } from '@/api/labos-client'
import { hasPermission } from '@/api/native-navigation'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
const user = useUserStore(), can = (permission: string) => hasPermission(user.info.buttons || [], permission)
const modules = { '': '全部日志', records: '业务记录', files: '文件附件', users: '人员账号', role_permissions: '角色权限', nav_items: '侧边栏配置', dashboard_items: '工作台配置', material_backup: '物资备份', material_request: '物资申报', legacy: '历史迁移' }
const actionLabels: Record<string, string> = { CREATE: '新增', UPDATE: '修改', DELETE: '删除', RESTORE: '恢复', IMPORT: '导入', EXPORT: '导出', RECOVER: '恢复', REQUEST_REVIEW: '送主任审核', WITHDRAW_REVIEW: '撤回送审', APPROVE_REVIEW: '主任审核通过', RETURN_REVIEW: '退回修改', DELETE_DRAFT: '删除草稿', CHANGE_PASSWORD: '本人改密' }
const actionText = (value: string) => actionLabels[value] || `其他操作（${value}）`
const entityText = (value: string) => modules[value as keyof typeof modules] || `其他对象（${value}）`
const rows = ref<AuditRow[]>([]), entity = ref(''), before = ref(''), loading = ref(false), busy = ref(false), uncertain = ref(false), error = ref(''), notice = ref(''), page = ref(1), total = ref(0)
type OtherRow = { id: number; created_at: string; username: string; status: string | number; title?: string; method?: string; path?: string; ip?: string }
const logType = ref('business'), otherRows = ref<OtherRow[]>([]), otherPage = ref(1), otherTotal = ref(0)
const otherColumns = computed<ColumnOption[]>(() => logType.value === 'operations'
  ? [{ prop: 'created_at', label: '时间', minWidth: 160 }, { prop: 'username', label: '账号', minWidth: 120 }, { prop: 'title', label: '操作', minWidth: 180 }, { prop: 'method', label: '请求', minWidth: 88, align: 'center' }, { prop: 'path', label: '操作对象', minWidth: 240 }, { prop: 'result', label: '结果', minWidth: 108, align: 'center', useSlot: true }]
  : [{ prop: 'created_at', label: '时间', minWidth: 160 }, { prop: 'username', label: '账号', minWidth: 160 }, { prop: 'ip', label: '来源地址', minWidth: 150 }, { prop: 'result', label: '结果', minWidth: 108, align: 'center', useSlot: true }])
const otherPagination = computed(() => ({ current: otherPage.value, size: 20, total: otherTotal.value }))
async function loadOther() {
  if (loading.value) return
  loading.value = true; error.value = ''
  try { const result = await request<{ items: OtherRow[]; total: number }>(`/api/audit/${logType.value}?page=${otherPage.value}&pageSize=20`); if (!Array.isArray(result.items) || !Number.isSafeInteger(result.total) || result.total < 0) throw new Error('日志响应格式无效。'); otherRows.value = result.items; otherTotal.value = result.total }
  catch (caught) { otherRows.value = []; otherTotal.value = 0; error.value = adminError(caught) } finally { loading.value = false }
}
function changeLogType() { if (uncertain.value || busy.value) { logType.value = 'business'; return }; otherPage.value = 1; otherRows.value = []; error.value = ''; if (logType.value === 'business') void load(); else void loadOther() }
function changeOtherPage(value: number) { otherPage.value = value; void loadOther() }
function exportOther() { const operations = logType.value === 'operations'; downloadCsv([operations ? ['时间','账号','操作','请求','对象','结果'] : ['时间','账号','来源地址','结果'], ...otherRows.value.map(row => operations ? [row.created_at,row.username,row.title,row.method,row.path,String(row.status)==='0'?'正常返回':'异常'] : [row.created_at,row.username,row.ip,String(row.status)==='0'?'成功':'异常'])], operations ? '操作记录-当前页.csv' : '登录记录-当前页.csv') }

useUnsavedChanges({ dirty: false, busy, uncertain, onBlocked: message => { error.value = message } })
const columns: ColumnOption[] = [
  { prop: 'created_at', label: '时间', minWidth: 156 },
  { prop: 'display_name', label: '用户', minWidth: 96, formatter: row => row.display_name || '—' },
  { prop: 'action', label: '操作', minWidth: 116, useSlot: true },
  { prop: 'entity', label: '对象模块', minWidth: 104, useSlot: true },
  { prop: 'entity_id', label: '对象编号', minWidth: 92, align: 'center', formatter: row => row.entity_id ?? '—' },
  { prop: 'detail', label: '详情', minWidth: 200, useSlot: true, className: 'labos-card-wide' },
  { prop: 'actions', label: '处理', minWidth: 90, useSlot: true, className: 'labos-action-cell' }
]
const pagination = computed(() => ({ current: page.value, size: 20, total: total.value }))
const paginationOptions = { layout: 'total, prev, pager, next', pagerCount: 5 }
async function load(nextPage = 1) { if (loading.value) return; loading.value = true; try { const result = await getAudit(entity.value, nextPage); if (!Array.isArray(result.items) || !Number.isSafeInteger(result.total) || result.total < 0) throw new Error('日志响应格式无效。'); rows.value = result.items; total.value = result.total; page.value = nextPage; if (!uncertain.value) error.value = '' } catch (caught) { rows.value = []; total.value = 0; error.value = adminError(caught) } finally { loading.value = false } }
async function mutate(url: string) {
  if (busy.value || uncertain.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try { const result = await writeAdmin<{ deleted?: number }>(url, 'DELETE'); notice.value = result.deleted === undefined ? '日志已删除。' : `已删除 ${result.deleted} 条日志。`; await load() }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = adminError(caught) }
  finally { busy.value = false }
}
function remove(id: number) { if (window.confirm('确定永久删除此条审计日志？此操作不可恢复。')) void mutate('/api/audit/' + id) }
function clear() {
  if (before.value && !/^\d{4}-\d{2}-\d{2}$/.test(before.value)) { error.value = '请选择有效的截止日期。'; return }
  if (!window.confirm(`永久删除${modules[entity.value as keyof typeof modules]}${before.value ? '截至 ' + before.value : '全部日期'}的全部日志？范围可能超过当前页，删除后不可恢复。`)) return
  const params = new URLSearchParams(); if (entity.value) params.set('entity', entity.value); if (before.value) params.set('before', before.value)
  void mutate('/api/audit' + (params.size ? '?' + params : ''))
}
function exportRows() { downloadCsv([['时间', '用户', '操作', '操作代码', '对象模块', '对象代码', '对象编号', '详情'], ...rows.value.map(row => [row.created_at, row.display_name, actionText(row.action), row.action, entityText(row.entity), row.entity, row.entity_id, row.detail])], '审计日志-当前页.csv') }
onMounted(load)
</script>
<style scoped>
.audit-filters { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.audit-filters :deep(.el-select__wrapper) { border-radius: 9999px; background: var(--labos-surface-soft); }
.audit-cleanup { padding: 8px 0; cursor: pointer; }
</style>
