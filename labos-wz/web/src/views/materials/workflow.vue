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
        <ElButton v-if="kind === 'requests' || issueMode" @click="openLegacyRequests">{{ issueMode ? '旧领用历史' : '旧申报历史' }}</ElButton>
        <ElButton v-if="issueMode && meta?.capabilities.createIssue" :icon="Plus" type="primary" @click="create">申请领用／借用</ElButton>
        <ElButton v-if="kind === 'acceptance' && meta?.capabilities.priceReceipt" @click="router.push('/materials/prices')">待补金额</ElButton>
        <ElButton v-if="issueMode && meta?.capabilities.issueStock" @click="router.push('/materials/guest-borrows')">无账号借用申请</ElButton>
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
        <ElTag :type="statusType(record.reviewState || record.status)">{{ statusLabel(record.reviewState || record.status) }}</ElTag>
      </div>
      <dl class="labos-fields">
        <div v-for="field in fields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }">
          <dt>{{ field[0] }}</dt><dd>{{ field[1] || '—' }}</dd>
        </div>
      </dl>
      <div v-if="!issueMode" class="labos-table labos-record-table">
        <ArtTable :data="record.items || []" :columns="itemColumns" :show-table-header="false"
          :border="true" empty-height="auto" empty-text="暂无申报明细" row-key="id">
          <template #name="{ row }"><strong>{{ row.name }}</strong></template>
          <template #purpose="{ row }">
            <span class="labos-note" :class="{ 'labos-note-preview': isLongText(row.purpose) }">{{ row.purpose || '—' }}</span>
            <ElButton v-if="isLongText(row.purpose)" link type="primary" class="labos-note-toggle"
              :aria-label="`查看${row.name}的完整用途`" @click="showFullText('申报用途', row.purpose)">全文</ElButton>
          </template>
          <template #receiptStatus="{ row }"><ElTag :type="statusType(row.receiptStatus)">{{ statusLabel(row.receiptStatus) }}</ElTag></template>
        </ArtTable>
      </div>
    </template>
    <div v-else class="labos-table labos-record-table">
      <ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false"
        :border="true" :pagination="pagination" :pagination-options="paginationOptions"
        :empty-text="summary ? '没有符合条件的记录' : '暂无记录'" empty-height="auto" row-key="id"
        @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #title="{ row }">
          <ElButton link type="primary" class="labos-name" @click="open(row)">{{ issueMode ? row.snapshot?.name : row.title }}</ElButton>
        </template>
        <template #status="{ row }"><ElTag size="small" :type="row.overdue ? 'danger' : statusType(row.reviewState || row.status)">{{ issueMode && row.borrow && row.status === 'issued' ? (row.borrowedQtyM > 0 ? (row.overdue ? '已逾期' : '借用中') : row.damagedQtyM > 0 ? '损坏处理中' : row.lostQtyM > 0 ? '异常已登记' : '已归还') : statusLabel(row.reviewState || row.status) }}</ElTag></template>
        <template #progress="{ row }">
          <template v-if="kind === 'acceptance' || row.status === 'submitted'">
            <ElTag size="small" :type="statusType(row.progress?.status)">{{ statusLabel(row.progress?.status) }}</ElTag>
          </template>
          <span v-else>未进入验收</span>
        </template>
        <template #purpose="{ row }">
          <span class="labos-note issue-purpose-preview" :class="{ 'labos-note-preview': isLongText(row.purpose) }">{{ row.purpose || '—' }}</span>
          <ElButton v-if="isLongText(row.purpose)" link type="primary" class="labos-note-toggle"
            :aria-label="`查看${row.snapshot?.name || '领用记录'}的完整用途`" @click="showFullText('领用用途', row.purpose)">全文</ElButton>
        </template>
        <template #eventType="{ row }"><ElTag size="small">{{ statusLabel(row.type) }}</ElTag></template>
        <template #eventAmount="{ row }">{{ meta?.capabilities.viewAmount ? (row.amountPending ? '金额待补' : formatScaled(row.amountCents, 100) + ' 元') : '无金额读取权限' }}</template>
        <template #actions="{ row }"><div class="labos-row-actions"><template v-if="eventsMode"><ElButton link type="primary" @click="eventDetail = row">查看事件</ElButton>
          <ElButton link @click="openEventWorkbench(row)">来源单据</ElButton>
          <LabosRowMenu v-if="row.type === 'acceptance' && !row.reversed && meta?.capabilities.reverseReceipt"><ElDropdownItem class="labos-danger-action" @click="openEventWorkbench(row)">整笔冲正</ElDropdownItem></LabosRowMenu></template>
          <ElButton v-else link type="primary" @click="openWorkbench(row)">{{ issueMode ? row.status === 'pending' ? '办理' : '查看完整记录' : kind === 'acceptance' ? '办理本次到货' : '申报工作台' }}</ElButton></div></template>
      </ArtTable>
      <div v-if="loaded && !loading && !rows.length" class="labos-empty-actions">
        <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
      </div>
    </div>
    <ElDialog v-model="fullTextVisible" :title="fullTextTitle" width="min(640px, calc(100% - 24px))" class="labos-note-dialog" append-to-body>
      <p class="labos-full-text">{{ fullText }}</p>
      <template #footer><ElButton @click="fullTextVisible = false">关闭</ElButton></template>
    </ElDialog>
    <ElDialog v-model="legacyDialog" :title="issueMode ? '旧领用历史' : '旧申报历史'" width="min(900px, calc(100% - 24px))" append-to-body>
      <p>仅显示有权读取的历史记录；旧库存不会自动计入当前库存。</p><p v-if="legacyError" role="alert">{{ legacyError }}</p>
      <div v-loading="legacyLoading" class="labos-table"><table class="legacy-request-table"><thead><tr><th>旧编号</th><th>主题</th><th>状态</th><th>创建日期</th><th>操作</th></tr></thead><tbody><tr v-for="item in legacyRows" :key="`${item.archiveId}-${item.id}`"><td>{{ issueMode ? `LY-${item.id}` : item.no }}</td><td>{{ issueMode ? `${item.snapshot.name} · ${formatScaled(item.qty_m)} ${item.snapshot.unit}` : item.title }}</td><td>{{ statusLabel(item.status) }}</td><td>{{ item.created_at }}</td><td><ElButton link type="primary" @click="openLegacyRequest(item)">查看</ElButton></td></tr></tbody></table><p v-if="!legacyLoading && !legacyRows.length">无可读取的旧申报。</p></div>
      <ElPagination v-if="legacyTotal > 20" :current-page="legacyPage" :page-size="20" :total="legacyTotal" layout="prev, pager, next, total" @current-change="loadLegacyRequests" />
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
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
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
const title = computed(() => eventsMode.value ? '验收历史事件' : ({ requests: '申报记录', acceptance: '验收待办', issues: '领用与借用记录' })[kind.value])
const form = reactive({ q: '', status: '', from: '', to: '' })
const searchBar = ref<InstanceType<typeof ArtSearchBar> | null>(null)
const dateError = ref('')
const fullTextVisible = ref(false), fullTextTitle = ref(''), fullText = ref('')
const rows = ref<Record<string, any>[]>([]), record = ref<Record<string, any> | null>(null)
const meta = ref<Meta | null>(null)
const total = ref(0), loading = ref(false), loaded = ref(false), error = ref('')
const legacyDialog = ref(false), legacyLoading = ref(false), legacyError = ref(''), legacyRows = ref<Record<string, any>[]>([]), legacyPage = ref(1), legacyTotal = ref(0)
const exporting = ref(false), exportError = ref(''), eventDetail = ref<Record<string, any> | null>(null)
let ticket = 0, alive = true
const labels: Record<string, string> = {
  draft: '草稿', pending_review: '待复核', review_approved: '审核通过 · 待提交', returned: '已退回', submitted: '已提交', cancelled: '已取消', pending: '待办理',
  partial: '部分验收', done: '已完成', closed: '已结案', issued: '已发放', rejected: '已驳回', acceptance: '合格验收', rejection: '拒收', close: '差缺结案', withdrawal: '验收撤销', reversal: '整笔冲正'
}
const eventLabels: Record<string, string> = { id: '事件编号', requestId: '申报单', itemId: '物资明细', requestRevision: '申报修订', arrivalId: '到货编号', type: '事件类型', date: '验收日期', createdAt: '记账时间', actorName: '办理人', qtyM: '合格量（千分位）', rejectedQtyM: '拒收量（千分位）', closedQtyM: '结案量（千分位）', amountCents: '实付金额（分）', reason: '原因', rejectedReason: '拒收原因', zeroAmountReason: '零金额原因', differenceReason: '厂家差异原因', manufacturer: '实到厂家', expectedManufacturer: '申报厂家', manufacturerStatus: '厂家核对状态', manufacturerReason: '厂家未标明原因', batch: '批次', expiryDate: '有效期', snapshot: '原始身份', note: '备注', reversed: '已冲正', unitCount: '单件数' }
const statusLabel = (value: string) => value === 'pending'
  ? issueMode.value ? '待发放' : '待验收' : labels[value] || value || '—'
const statusType = (value: string): 'primary' | 'success' | 'warning' | 'danger' | 'info' =>
  value === 'submitted' || value === 'partial' ? 'primary' : value === 'done' || value === 'issued' || value === 'review_approved' ? 'success' :
    value === 'pending' || value === 'pending_review' || value === 'open' ? 'warning' : value === 'rejected' || value === 'returned' ? 'danger' : 'info'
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
  { prop: 'snapshot.name', label: '物资名称', minWidth: 100, className: 'labos-name-cell' },
  { prop: 'snapshot.code', label: '物资编码', minWidth: 108 },
  { prop: 'requestId', label: '申报号', width: 64 }, { prop: 'requestRevision', label: '修订', width: 48 },
  { prop: 'date', label: '日期', width: 96 }, { prop: 'actorName', label: '办理人', minWidth: 64 },
  { prop: 'eventType', label: '事件', minWidth: 86, useSlot: true },
  { prop: 'reversed', label: '冲正', width: 50, formatter: row => row.reversed ? '已冲正' : '—' },
  ...[['qtyM', '合格量'], ['rejectedQtyM', '拒收量'], ['closedQtyM', '结案量']].map(([prop, label]) =>
    ({ prop, label, width: 58, align: 'right', formatter: (row: Record<string, any>) => formatScaled(row[prop] || 0) })),
  { prop: 'eventAmount', label: '实付总额', minWidth: 76, useSlot: true },
  { prop: 'actions', label: '操作', width: 184, useSlot: true, className: 'labos-action-cell' }
] : [
  { prop: 'title', label: issueMode.value ? '物资名称' : '申报主题', minWidth: 108, useSlot: true, className: 'labos-name-cell' },
  { prop: 'no', label: '单号', minWidth: 105 },
  { prop: 'creatorName', label: issueMode.value ? '申请人' : '申报人', minWidth: 66 },
  { prop: 'createdAt', label: issueMode.value ? '申请时间' : '申报时间', minWidth: 96, formatter: row => dateText(row.createdAt) },
  ...(issueMode.value ? [
    { prop: 'snapshot.code', label: '物资编码', minWidth: 96 },
    { prop: 'snapshot.spec', label: '规格', minWidth: 76, showOverflowTooltip: true },
    { prop: 'qtyM', label: '申请量', width: 58, align: 'right', formatter: (row: Record<string, any>) => formatScaled(row.qtyM) },
    { prop: 'snapshot.unit', label: '单位', width: 44 },
    { prop: 'borrow', label: '类型', minWidth: 54, formatter: (row: Record<string, any>) => row.stockIncident ? '库内隔离' : row.borrow ? '借用' : '领用' },
    { prop: 'expectedReturnDate', label: '应还日期', width: 95, formatter: (row: Record<string, any>) => row.expectedReturnDate || '—' },
    { prop: 'purpose', label: '用途', minWidth: 84, useSlot: true, className: 'labos-card-wide' }
  ] : [
    { prop: 'collaborativeOpen', label: '共同申报', minWidth: 77, formatter: (row: Record<string, any>) => row.collaborativeDeadline ? row.collaborativeOpen ? '填报中' : '已截止' : '—' },
    { prop: 'itemCount', label: '明细数', width: 62, align: 'right' },
    { prop: 'progress.pendingItems', label: '待办数', width: 62, align: 'right', formatter: (row: Record<string, any>) => row.progress?.pendingItems ?? '—' },
    { prop: 'progress', label: '验收进度', minWidth: 95, useSlot: true }
  ]),
  { prop: 'status', label: '状态', minWidth: 84, useSlot: true },
  { prop: 'actions', label: '办理', width: 110, useSlot: true, className: 'labos-action-cell' }
])
const itemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 100, useSlot: true, className: 'labos-name-cell' },
  { prop: 'code', label: '物资编码', minWidth: 106 }, { prop: 'spec', label: '规格', minWidth: 82, showOverflowTooltip: true },
  { prop: 'manufacturer', label: '厂家', minWidth: 72 }, { prop: 'unit', label: '单位', width: 44 },
  { prop: 'qtyM', label: '申报量', width: 66, align: 'right', formatter: row => formatScaled(row.qtyM) },
  { prop: 'remainingQtyM', label: '剩余量', width: 66, align: 'right', formatter: row => formatScaled(row.remainingQtyM) },
  { prop: 'regionName', label: '区域', minWidth: 70 },
  { prop: 'warehouse', label: '仓库', minWidth: 70, formatter: row => warehouseName(row.warehouse) },
  { prop: 'purpose', label: '用途', minWidth: 100, useSlot: true, className: 'labos-card-wide' }, { prop: 'receiptStatus', label: '验收状态', width: 94, useSlot: true }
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
    ...(meta.value?.capabilities.viewAmount
      ? [['领用金额', row.status === 'issued' ? (row.amountPending ? '金额待补' : formatScaled(row.amountCents, 100) + ' 元') : '未记账']] : []),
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
async function loadLegacyRequests(page = 1) { legacyLoading.value = true; legacyError.value = ''; try { const data = await request<{items: Record<string, any>[], total: number}>(`/api/materials/legacy-archives/${issueMode.value ? 'issues' : 'requests'}?page=${page}&pageSize=20`); legacyRows.value = data.items; legacyTotal.value = data.total; legacyPage.value = page } catch (caught) { legacyError.value = caught instanceof Error ? caught.message : '读取历史失败。' } finally { legacyLoading.value = false } }
function openLegacyRequests() { legacyDialog.value = true; void loadLegacyRequests() }
function openLegacyRequest(item: Record<string, any>) { legacyDialog.value = false; void router.push({ path: `/materials/${issueMode.value ? 'issues' : 'requests'}/${materialId(item.id)}/workbench`, query: { archiveId: materialId(item.archiveId) } }) }
watch(() => route.fullPath, load, { immediate: true })
watch(() => [form.from, form.to], () => { dateError.value = '' })
onBeforeUnmount(() => { alive = false; ticket++ })
</script>
<style scoped>
.issue-purpose-preview.labos-note-preview { -webkit-line-clamp: 2; }
</style>
