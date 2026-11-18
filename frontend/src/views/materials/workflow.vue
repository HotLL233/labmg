<template>
  <section class="labos-workspace" :class="{ 'labos-detail': detailMode }" :data-workflow="kind" :aria-busy="loading">
    <div v-if="detailMode" class="labos-detail-toolbar">
      <ElButton :icon="ArrowLeft" @click="back">返回{{ title }}</ElButton>
      <ElButton v-if="record" type="primary" @click="openWorkbench(record)">{{ issueMode ? '办理领用' : kind === 'acceptance' ? '办理本次到货' : '打开申报工作台' }}</ElButton>
      <ElTooltip content="刷新详情"><ElButton :icon="Refresh" circle aria-label="刷新详情" :loading="loading" @click="load" /></ElTooltip>
    </div>
    <ElTabs v-if="!detailMode && kind === 'acceptance'" :model-value="eventsMode ? 'events' : 'progress'" @tab-change="switchAcceptance">
      <ElTabPane label="待办／进度" name="progress" /><ElTabPane label="历史事件" name="events" />
    </ElTabs>
    <ArtSearchBar v-if="!detailMode && !eventsMode" ref="searchBar" :model-value="form" @update:model-value="Object.assign(form, $event)"
      :items="searchItems" :span="6" :gutter="16" label-position="top" :labos-compact="true"
      :show-reset="false" :disabled-search="loading" @search="search" @reset="reset" />
    <p v-if="!detailMode && dateError" id="labos-date-error" class="labos-search-error" role="alert">{{ dateError }}</p>
    <div v-if="!detailMode" class="labos-list-toolbar">
      <span class="labos-count" role="status">{{ loading ? '正在读取记录' : error ? '读取未完成' : loaded ? `共 ${total} 条记录` : '' }}</span>
      <div class="labos-list-actions">
        <ElButton v-if="kind === 'requests' && meta" :icon="Plus" type="primary" @click="create">新建申报单</ElButton>
        <ElButton v-if="issueMode && meta?.capabilities.createIssue" :icon="Plus" type="primary" @click="create">申请领用</ElButton>
        <ElButton v-if="!eventsMode && meta?.capabilities.export" :icon="Download" :disabled="loading || exporting || !loaded || Boolean(error)" :loading="exporting" @click="exportList">导出当前结果</ElButton>
        <ElTooltip content="刷新列表"><ElButton :icon="Refresh" circle aria-label="刷新列表" :loading="loading" @click="load" /></ElTooltip>
      </div>
    </div>
    <p v-if="exportError" class="labos-search-error" role="alert">{{ exportError }}</p>
    <div v-if="!detailMode && !eventsMode && activeConditions.length" class="labos-active-filters" aria-label="已生效筛选">
      <ElButton v-for="condition in activeConditions" :key="condition.key" class="labos-filter-chip" :disabled="loading"
        :aria-label="`移除${condition.label}筛选：${condition.text}`" @click="clearFilter(condition.key)">
        <span>{{ condition.label }}：{{ condition.text }}</span><ElIcon><Close /></ElIcon>
      </ElButton>
      <ElButton text :icon="Close" :disabled="loading" @click="reset">清除筛选</ElButton>
    </div>
    <div v-if="error" class="labos-error-state" role="alert">
      <p>{{ error }}</p><ElButton :icon="Refresh" @click="load">重新查询</ElButton>
    </div>
    <div v-else-if="detailMode && loading" class="labos-loading" role="status">正在读取详情…</div>
    <template v-else-if="detailMode && record">
      <div class="labos-detail-title">
        <h2>{{ issueMode ? record.snapshot?.name : record.title }}</h2>
        <span>{{ issueMode ? record.snapshot?.code : record.no }}</span>
        <ElTag :type="statusType(record.status)">{{ statusLabel(record.status) }}</ElTag>
      </div>
      <dl class="labos-fields">
        <div v-for="field in fields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }">
          <dt>{{ field[0] }}</dt><dd>{{ field[1] || '—' }}</dd>
        </div>
      </dl>
      <div v-if="!issueMode" class="labos-table">
        <ArtTable :data="record.items || []" :columns="itemColumns" :show-table-header="false"
          :border="true" empty-height="auto" empty-text="暂无申报明细" row-key="id">
          <template #name="{ row }"><strong>{{ row.name }}</strong><small class="labos-secondary">{{ row.code }}</small></template>
          <template #qtyM="{ row }">{{ formatScaled(row.qtyM) }} {{ row.unit }}</template>
          <template #remainingQtyM="{ row }">{{ formatScaled(row.remainingQtyM) }} {{ row.unit }}</template>
          <template #warehouse="{ row }">{{ warehouseName(row.warehouse) }}</template>
          <template #purpose="{ row }">
            <span class="labos-note" :class="{ 'labos-note-preview': isLongText(row.purpose) }">{{ row.purpose || '—' }}</span>
            <ElButton v-if="isLongText(row.purpose)" link type="primary" class="labos-note-toggle"
              :aria-label="`查看${row.name}的完整用途`" @click="showFullText('申报用途', row.purpose)">全文</ElButton>
          </template>
          <template #receiptStatus="{ row }"><ElTag :type="statusType(row.receiptStatus)">{{ statusLabel(row.receiptStatus) }}</ElTag></template>
        </ArtTable>
      </div>
    </template>
    <div v-else class="labos-table">
      <ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false"
        :border="true" :pagination="pagination" :pagination-options="paginationOptions"
        :empty-text="summary ? '没有符合条件的记录' : '暂无记录'" empty-height="auto" row-key="id"
        @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #title="{ row }">
          <ElButton link type="primary" class="labos-name" @click="open(row)">{{ issueMode ? row.snapshot?.name : row.title }}</ElButton>
          <small class="labos-secondary">{{ issueMode ? row.snapshot?.code : row.no }}</small>
        </template>
        <template #status="{ row }"><ElTag :type="statusType(row.status)">{{ statusLabel(row.status) }}</ElTag></template>
        <template #progress="{ row }">
          <template v-if="kind === 'acceptance' || row.status === 'submitted'">
            <ElTag :type="statusType(row.progress?.status)">{{ statusLabel(row.progress?.status) }}</ElTag>
            <small class="labos-secondary">待办 {{ row.progress?.pendingItems ?? '—' }} 项</small>
          </template>
          <span v-else class="labos-secondary">未进入验收</span>
        </template>
        <template #qtyM="{ row }">{{ formatScaled(row.qtyM) }} {{ row.snapshot?.unit }}</template>
        <template #createdAt="{ row }">{{ dateText(row.createdAt) }}</template>
        <template #purpose="{ row }">
          <span class="labos-note" :class="{ 'labos-note-preview': isLongText(row.purpose) }">{{ row.purpose || '—' }}</span>
          <ElButton v-if="isLongText(row.purpose)" link type="primary" class="labos-note-toggle"
            :aria-label="`查看${row.snapshot?.name || '领用记录'}的完整用途`" @click="showFullText('领用用途', row.purpose)">全文</ElButton>
        </template>
        <template #eventDate="{ row }">{{ row.date || '—' }}<small class="labos-secondary">{{ dateText(row.createdAt) }}</small></template>
        <template #eventMaterial="{ row }"><strong>{{ row.snapshot?.name }}</strong><small class="labos-secondary">{{ row.snapshot?.code }} · 申报 #{{ row.requestId }} / r{{ row.requestRevision }}</small></template>
        <template #eventType="{ row }"><ElTag>{{ statusLabel(row.type) }}</ElTag><small v-if="row.reversed" class="labos-secondary">已冲正</small></template>
        <template #eventQuantities="{ row }">{{ formatScaled(row.qtyM || 0) }} / {{ formatScaled(row.rejectedQtyM || 0) }} / {{ formatScaled(row.closedQtyM || 0) }}</template>
        <template #eventAmount="{ row }">{{ meta?.capabilities.viewAmount ? formatScaled(row.amountCents, 100) + ' 元' : '无金额读取权限' }}</template>
        <template #actions="{ row }"><template v-if="eventsMode"><ElButton link type="primary" @click="eventDetail = row">查看事件</ElButton>
          <ElButton link @click="openEventWorkbench(row)">来源单据</ElButton><ElButton v-if="row.type === 'acceptance' && !row.reversed && meta?.capabilities.reverseReceipt" link type="danger" @click="openEventWorkbench(row)">整笔冲正</ElButton></template>
          <ElButton v-else link type="primary" @click="openWorkbench(row)">{{ issueMode ? row.status === 'pending' ? '办理' : '查看完整记录' : kind === 'acceptance' ? '办理本次到货' : '申报工作台' }}</ElButton></template>
      </ArtTable>
      <div v-if="loaded && !loading && !rows.length" class="labos-empty-actions">
        <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
      </div>
    </div>
    <ElDialog v-model="fullTextVisible" :title="fullTextTitle" width="min(640px, calc(100% - 24px))" class="labos-note-dialog" append-to-body>
      <p class="labos-full-text">{{ fullText }}</p>
      <template #footer><ElButton @click="fullTextVisible = false">关闭</ElButton></template>
    </ElDialog>
    <ElDialog :model-value="Boolean(eventDetail)" :title="`验收事件 #${eventDetail?.id || ''}`" width="min(920px, calc(100% - 24px))" append-to-body @close="eventDetail = null">
      <dl v-if="eventDetail" class="labos-fields"><div v-for="[key, value] in Object.entries(eventDetail)" :key="key" :class="{ 'labos-field-wide': typeof value === 'object' }"><dt>{{ eventLabels[key] || key }}</dt><dd>{{ typeof value === 'object' ? JSON.stringify(value, null, 2) : value ?? '—' }}</dd></div></dl>
      <template #footer><ElButton v-if="eventDetail" @click="openEventWorkbench(eventDetail)">来源单据</ElButton><ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && meta?.capabilities.reverseReceipt" type="danger" @click="openEventWorkbench(eventDetail)">整笔冲正</ElButton><ElButton @click="eventDetail = null">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Close, Plus, Download } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import ArtSearchBar, { type SearchFormItem } from '@/components/core/forms/art-search-bar/index.vue'
import { request, formatScaled } from '@/api/labos-client'
import { getMeta, type Meta } from '@/api/materials'
import { materialId, materialReportPath, materialDownload } from '@/api/material-workbench'
import { workflowQuery, workflowListPath, workflowDetailPath, workflowStatuses, type WorkflowKind } from '@/api/workflow-query'
import type { ColumnOption } from '@/types/component'

const route = useRoute(), router = useRouter()
const kind = computed<WorkflowKind>(() => String(route.name).startsWith('Issue') ? 'issues' :
  String(route.name).startsWith('Acceptance') ? 'acceptance' : 'requests')
const issueMode = computed(() => kind.value === 'issues')
const detailMode = computed(() => route.params.id !== undefined)
const eventsMode = computed(() => !detailMode.value && kind.value === 'acceptance' && route.query.view === 'events')
const title = computed(() => eventsMode.value ? '验收历史事件' : ({ requests: '申报记录', acceptance: '验收待办', issues: '领用记录' })[kind.value])
const form = reactive({ q: '', status: '', from: '', to: '' })
const searchBar = ref<InstanceType<typeof ArtSearchBar> | null>(null)
const dateError = ref('')
const fullTextVisible = ref(false), fullTextTitle = ref(''), fullText = ref('')
const rows = ref<Record<string, any>[]>([]), record = ref<Record<string, any> | null>(null)
const meta = ref<Meta | null>(null)
const total = ref(0), loading = ref(false), loaded = ref(false), error = ref('')
const exporting = ref(false), exportError = ref(''), eventDetail = ref<Record<string, any> | null>(null)
let ticket = 0, alive = true
const labels: Record<string, string> = {
  draft: '草稿', submitted: '已提交', cancelled: '已取消', pending: '待办理',
  partial: '部分验收', done: '已完成', closed: '已结案', issued: '已发放', rejected: '已驳回', acceptance: '合格验收', rejection: '拒收', close: '差缺结案', reversal: '整笔冲正'
}
const eventLabels: Record<string, string> = { id: '事件编号', requestId: '申报单', itemId: '物资明细', requestRevision: '申报修订', arrivalId: '到货编号', type: '事件类型', date: '验收日期', createdAt: '记账时间', actorName: '办理人', qtyM: '合格量（千分位）', rejectedQtyM: '拒收量（千分位）', closedQtyM: '结案量（千分位）', amountCents: '实付金额（分）', reason: '原因', rejectedReason: '拒收原因', zeroAmountReason: '零金额原因', differenceReason: '厂家差异原因', manufacturer: '实到厂家', expectedManufacturer: '申报厂家', manufacturerStatus: '厂家核对状态', manufacturerReason: '厂家未标明原因', batch: '批次', expiryDate: '有效期', snapshot: '原始身份', note: '备注', reversed: '已冲正', unitCount: '单件数' }
const statusLabel = (value: string) => value === 'pending'
  ? issueMode.value ? '待发放' : '待验收' : labels[value] || value || '—'
const statusType = (value: string): 'primary' | 'success' | 'warning' | 'danger' | 'info' =>
  value === 'submitted' || value === 'partial' ? 'primary' : value === 'done' || value === 'issued' ? 'success' :
    value === 'pending' || value === 'open' ? 'warning' : value === 'rejected' ? 'danger' : 'info'
const dateText = (value: string) => {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '—' : date.toLocaleString('zh-CN', { hour12: false })
}
const warehouseName = (code: string) => meta.value?.warehouses.find(row => row.code === code)?.name || code
const pagination = computed(() => {
  const page = Number(route.query.page), size = Number(route.query.pageSize)
  return { current: Number.isSafeInteger(page) && page > 0 ? page : 1,
    size: [10, 20, 50].includes(size) ? size : 10, total: total.value }
})
const paginationOptions = { align: 'right' as const, layout: 'total, prev, pager, next, sizes', pageSizes: [10, 20, 50], pagerCount: 5 }
const activeConditions = computed(() => {
  const keys = eventsMode.value ? [] : issueMode.value ? ['q', 'status'] : ['q', 'status', 'from', 'to']
  const fieldLabels: Record<string, string> = {
    q: '关键词', status: kind.value === 'acceptance' ? '验收进度' : '单据状态', from: '开始日期', to: '结束日期'
  }
  return keys.filter(key => typeof route.query[key] === 'string' && route.query[key]).map(key => ({
    key, label: fieldLabels[key], text: key === 'status'
      ? workflowStatuses[kind.value].find(row => row[0] === route.query.status)?.[1] || String(route.query[key])
      : String(route.query[key])
  }))
})
const summary = computed(() => activeConditions.value.map(condition => `${condition.label}：${condition.text}`).join(' · '))
const searchItems = computed<SearchFormItem[]>(() => [
  { key: 'q', label: '搜索记录', semantic: 'keyword', type: 'input', props: { placeholder: issueMode.value ? '物资、申请人、用途' : '单号、主题、物资、申报人', maxlength: 200, clearable: true, 'aria-label': '搜索业务记录' } },
  { key: 'status', label: kind.value === 'acceptance' ? '验收进度' : '状态', semantic: 'status', type: 'select', props: { options: workflowStatuses[kind.value].map(([value, label]) => ({ value, label })), 'aria-label': '业务状态' } },
  ...(!issueMode.value ? [
    { key: 'from', label: '开始日期', semantic: 'date' as const, type: 'date', props: { name: 'from', popperClass: 'labos-date-picker', valueFormat: 'YYYY-MM-DD', 'aria-label': '开始日期' } },
    { key: 'to', label: '结束日期', semantic: 'date' as const, type: 'date', props: { name: 'to', popperClass: 'labos-date-picker', valueFormat: 'YYYY-MM-DD', 'aria-label': '结束日期', 'aria-invalid': Boolean(dateError.value), 'aria-describedby': dateError.value ? 'labos-date-error' : undefined } }
  ] : [])
])
const columns = computed<ColumnOption[]>(() => eventsMode.value ? [
  { prop: 'eventDate', label: '验收日期', minWidth: 180, useSlot: true },
  { prop: 'eventMaterial', label: '物资名称／来源', minWidth: 220, useSlot: true },
  { prop: 'eventType', label: '事件', width: 110, useSlot: true },
  { prop: 'eventQuantities', label: '合格／拒收／结案', minWidth: 180, useSlot: true },
  { prop: 'eventAmount', label: '实付总额', minWidth: 140, useSlot: true },
  { prop: 'actorName', label: '办理人', width: 120 },
  { prop: 'actions', label: '操作', minWidth: 250, useSlot: true }
] : [
  { prop: 'title', label: issueMode.value ? '物资名称 / 编码' : '申报主题 / 单号', minWidth: 240, useSlot: true, className: 'labos-name-cell' },
  { prop: 'creatorName', label: issueMode.value ? '申请人' : '申报人', width: 130 },
  ...(issueMode.value ? [
    { prop: 'qtyM', label: '申请数量', width: 120, useSlot: true },
    { prop: 'purpose', label: '用途', minWidth: 200, useSlot: true, className: 'labos-workflow-purpose-cell' }
  ] : [
    { prop: 'itemCount', label: '明细项数', width: 100 },
    { prop: 'progress', label: '验收进度', minWidth: 180, useSlot: true }
  ]),
  { prop: 'createdAt', label: '创建时间', width: 180, useSlot: true },
  { prop: 'status', label: '状态', width: 100, useSlot: true },
  { prop: 'actions', label: '办理', minWidth: 150, useSlot: true }
])
const itemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称 / 编码', minWidth: 220, useSlot: true, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 130 }, { prop: 'qtyM', label: '申报数量', width: 120, useSlot: true },
  { prop: 'remainingQtyM', label: '剩余数量', width: 120, useSlot: true },
  { prop: 'manufacturer', label: '申报厂家', minWidth: 140 }, { prop: 'regionName', label: '归属区域', minWidth: 120 },
  { prop: 'warehouse', label: '仓库', width: 110, useSlot: true },
  { prop: 'purpose', label: '用途', minWidth: 160, useSlot: true }, { prop: 'receiptStatus', label: '验收状态', width: 110, useSlot: true }
]
const fields = computed(() => {
  const row = record.value
  if (!row) return []
  if (!issueMode.value) return [
    ['申报人', row.creatorName], ['创建时间', dateText(row.createdAt)], ['修订版本', String(row.revision)],
    ['说明', row.description, 'wide'],
    ...(row.cancelReason ? [['取消原因', row.cancelReason, 'wide']] : [])
  ]
  const snapshot = row.snapshot || {}
  return [
    ['申请人', row.creatorName], ['申请时间', dateText(row.createdAt)], ['规格', snapshot.spec],
    ['申请数量', formatScaled(row.qtyM) + ' ' + snapshot.unit], ['归属区域', snapshot.regionName],
    ['仓库', warehouseName(row.warehouse)], ['批号', row.batch], ['有效期', row.expiryDate],
    ['办理人', row.processorName], ['办理时间', row.processedAt ? dateText(row.processedAt) : '待办理'],
    ...(meta.value?.capabilities.viewAmount && row.amountCents != null
      ? [['领用金额', row.status === 'issued' ? formatScaled(row.amountCents, 100) + ' 元' : '未记账']] : []),
    ['存放位置', row.location, 'wide'], ['领用用途', row.purpose, 'wide'], ['办理原因', row.reason, 'wide']
  ]
})

async function load() {
  const current = ++ticket
  loading.value = true; loaded.value = false; error.value = ''; exportError.value = ''; dateError.value = ''; rows.value = []; record.value = null; eventDetail.value = null
  try {
    const query = currentListQuery()
    Object.assign(form, { q: '', status: '', from: '', to: '' }, query)
    const [data, newMeta] = await Promise.all([
      request<Record<string, any>>(detailMode.value ? workflowDetailPath(kind.value, route.params.id)
        : eventsMode.value ? '/api/materials/receipts?' + new URLSearchParams({ page: query.page, pageSize: query.pageSize }) : workflowListPath(kind.value, route.query)),
      getMeta()
    ])
    if (!alive || current !== ticket) return
    meta.value = newMeta
    if (detailMode.value) {
      const value = issueMode.value ? data.issue : data
      if (!value || !Number.isSafeInteger(value.id) || (!issueMode.value && !Array.isArray(value.items))) throw new Error('详情响应格式无效。')
      record.value = value
    } else {
      if (!Array.isArray(data.items) || !Number.isSafeInteger(data.total) || data.total < 0) throw new Error('列表响应格式无效。')
      rows.value = data.items; total.value = data.total
    }
    loaded.value = true
  } catch (caught) {
    if (alive && current === ticket) {
      error.value = caught instanceof Error ? caught.message : '读取失败，请重试。'
      total.value = 0
    }
  } finally {
    if (alive && current === ticket) loading.value = false
  }
}
function navigate(query: Record<string, string>) {
  const target = { path: route.path, query }
  if (router.resolve(target).fullPath === route.fullPath) load()
  else router.push(target)
}
function currentListQuery(): Record<string, string> { return eventsMode.value ? { view: 'events', page: String(pagination.value.current), pageSize: String(pagination.value.size) } : workflowQuery(kind.value, route.query) }
function switchAcceptance(value: string | number) { if (!loading.value) navigate(value === 'events' ? { view: 'events', page: '1', pageSize: String(pagination.value.size) } : { page: '1', pageSize: String(pagination.value.size) }) }
async function exportList() {
  if (eventsMode.value || loading.value || exporting.value || !loaded.value || error.value || !meta.value?.capabilities.export) return
  exporting.value = true; exportError.value = ''
  try {
    const query = workflowQuery(kind.value, route.query)
    if (kind.value === 'acceptance') { query.acceptanceStatus = query.status; query.status = 'submitted' }
    await materialDownload(materialReportPath(issueMode.value ? 'issues' : 'requests', { ...query, version: 'current' }), `${title.value}-当前筛选.xlsx`)
  } catch (caught) { exportError.value = caught instanceof Error ? caught.message : '导出失败。' } finally { exporting.value = false }
}
async function search() {
  if (loading.value) return
  if (!issueMode.value && form.from && form.to && form.from > form.to) {
    dateError.value = '结束日期不能早于开始日期。'
    await searchBar.value?.expand()
    const searchRoot = searchBar.value?.$el as HTMLElement | undefined
    searchRoot?.querySelector<HTMLInputElement>('[data-search-field="to"] input')?.focus()
    return
  }
  dateError.value = ''
  const query = Object.fromEntries(Object.entries(form).filter(([, value]) => value))
  navigate({ ...query, page: '1', pageSize: String(pagination.value.size) })
}
function reset() { dateError.value = ''; navigate({ page: '1', pageSize: String(pagination.value.size) }) }
function clearFilter(key: string) {
  const query = Object.fromEntries(activeConditions.value.filter(condition => condition.key !== key)
    .map(condition => [condition.key, String(route.query[condition.key])]))
  navigate({ ...query, page: '1', pageSize: String(pagination.value.size) })
}
const isLongText = (value: unknown) => typeof value === 'string' && (value.length > 40 || value.includes('\n'))
function showFullText(title: string, value: string) {
  fullTextTitle.value = title
  fullText.value = value
  fullTextVisible.value = true
}
function changePage(page: number) { navigate({ ...currentListQuery(), page: String(page) }) }
function changeSize(size: number) { navigate({ ...currentListQuery(), page: '1', pageSize: String(size) }) }
function open(row: Record<string, any>) {
  const name = { requests: 'RequestDetail', acceptance: 'AcceptanceDetail', issues: 'IssueDetail' }[kind.value]
  router.push({ name, params: { id: row.id }, query: workflowQuery(kind.value, route.query) })
}
function openWorkbench(row: Record<string, any>) {
  router.push({ path: `/materials/${kind.value}/${row.id}/workbench`, query: workflowQuery(kind.value, route.query) })
}
function openEventWorkbench(row: Record<string, any>) {
  router.push({ path: `/materials/acceptance/${materialId(row.requestId)}/workbench`, query: { ...currentListQuery(), eventId: materialId(row.id), eventItemId: materialId(row.itemId) } })
}
function create() { router.push({ path: `/materials/${issueMode.value ? 'issues' : 'requests'}/new/workbench`, query: workflowQuery(kind.value, route.query) }) }
function back() { router.push({ path: '/materials/' + kind.value, query: route.query }) }
watch(() => route.fullPath, load, { immediate: true })
watch(() => [form.from, form.to], () => { dateError.value = '' })
onBeforeUnmount(() => { alive = false; ticket++ })
</script>
