<template>
  <section class="labos-workspace" :class="{ 'labos-detail': detailMode }" :data-workflow="kind" :aria-busy="loading">
    <div v-if="detailMode" class="labos-detail-toolbar">
      <ElButton :icon="ArrowLeft" @click="back">返回{{ title }}</ElButton>
      <ElButton v-if="record" type="primary" @click="openWorkbench(record)">{{ kind === 'requests' ? requestWorkbenchLabel(record) || '打开申报工作台' : issueMode ? '办理领用' : '办理本次到货' }}</ElButton>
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
        <ElButton v-if="kind === 'requests' && meta" @click="watchOpen = true">库存预警单</ElButton>
        <ElButton v-if="kind === 'requests' || issueMode" @click="openLegacyRequests">{{ issueMode ? '旧领用历史' : '旧申报历史' }}</ElButton>
        <ElButton v-if="issueMode && returning" :icon="Camera" type="primary" @click="openScanner('return')">扫码归还</ElButton>
        <ElButton v-else-if="issueMode && meta?.capabilities.adjustStock" @click="navigate({ usage: 'returnable' })">归还</ElButton>
        <ElButton v-if="issueMode && !returning && meta" type="primary" :icon="Plus" @click="router.push('/materials/issues/new/workbench')">申请领用</ElButton>
        <ElButton v-if="issueMode && !returning" @click="router.push('/materials/inventory')">去库存台账领用</ElButton>
        <ElButton v-if="issueMode && meta?.capabilities.issueStock" @click="router.push('/materials/guest-borrows')">无账号领用申请</ElButton>
        <ElButton v-if="!eventsMode && meta?.capabilities.export" :icon="Download" :disabled="loading || exporting || !loaded || Boolean(error)" :loading="exporting" @click="exportList">导出当前结果</ElButton>
        <ElTooltip content="刷新列表"><ElButton :icon="Refresh" circle aria-label="刷新列表" :loading="loading" @click="load" /></ElTooltip>
      </div>
    </div>
    <ElDialog v-if="kind === 'requests'" v-model="watchOpen" title="库存预警单" width="min(900px, calc(100% - 24px))" class="labos-fit-dialog" destroy-on-close append-to-body>
      <p class="labos-secondary">选中物资后填写采购数量，再保存到部门申报草稿。</p>
      <MaterialWatchPanel v-if="watchOpen" @apply="applyWarning" />
    </ElDialog>
    <p v-if="returning" class="labos-secondary">扫描实物标签，或从下列尚有可退数量的原单中选择。归还不需要填金额。</p>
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
        <ElTag v-if="kind !== 'requests'" :type="statusType(record.reviewState || record.status)">{{ statusLabel(record.reviewState || record.status) }}</ElTag>
      </div>
      <MaterialRequestStage v-if="kind === 'requests'" :row="record" />
      <dl class="labos-fields">
        <div v-for="field in fields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }">
          <dt>{{ field[0] }}</dt><dd>{{ field[1] || '—' }}</dd>
        </div>
      </dl>
      <div v-if="!issueMode" class="labos-table labos-record-table">
        <ArtTable :data="record.items || []" :columns="itemColumns" :show-table-header="false" :column-settings-key="`material-${kind}-detail`"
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
    <div v-else class="labos-table labos-record-table" :class="{ 'request-list': kind === 'requests' }">
      <ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false"
        :column-settings-key="eventsMode ? 'material-receipt-events' : returning ? 'material-returns' : `material-workflow-${kind}`"
        :border="true" :pagination="pagination" :pagination-options="paginationOptions"
        :empty-text="summary ? '没有符合条件的记录' : '暂无记录'" empty-height="auto" row-key="id"
        @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #title="{ row }">
          <ElButton link type="primary" class="labos-name" @click="open(row)">{{ issueMode ? row.snapshot?.name : row.title }}</ElButton>
        </template>
        <template #requestInfo="{ row }">
          <span>{{ row.no }}</span>
          <div class="labos-secondary">{{ row.creatorName }} · {{ dateText(row.createdAt) }}</div>
        </template>
        <template #requestStage="{ row }"><MaterialRequestStage :row="row" compact /></template>
        <template #status="{ row }"><ElTag size="small" :type="statusType(row.reviewState || row.status)">{{ issueMode && row.borrow && row.status === 'issued' && row.borrowedQtyM === 0 ? (row.damagedQtyM > 0 ? '损坏处理中' : row.lostQtyM > 0 ? '异常已登记' : '已归还') : statusLabel(row.reviewState || row.status) }}</ElTag></template>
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
        <template #label="{ row }"><ElButton v-if="canPrintReceipt(row)" link type="primary" :icon="Printer" @click="printReceiptLabels(row)">打印标签</ElButton><span v-else>—</span></template>
        <template #actions="{ row }"><div class="labos-row-actions"><template v-if="eventsMode"><ElButton link type="primary" @click="eventDetail = row">查看事件</ElButton>
          <ElButton link @click="openEventWorkbench(row)">来源单据</ElButton>
          <LabosRowMenu v-if="row.type === 'acceptance' && !row.reversed && meta?.capabilities.reverseReceipt"><ElDropdownItem class="labos-danger-action" @click="openEventWorkbench(row)">整笔冲正</ElDropdownItem></LabosRowMenu></template>
          <template v-else-if="kind === 'requests'">
            <ElButton v-if="canReceiveRequest(row)" link type="primary" @click="openAcceptance(row)">验收</ElButton>
            <ElButton v-else-if="requestWorkbenchLabel(row)" link type="primary" @click="openWorkbench(row)">{{ requestWorkbenchLabel(row) }}</ElButton>
            <ElButton v-if="row.canRequestReview" link type="primary" @click="selectRequestAction('send', row)">送审</ElButton>
            <ElButton v-if="row.canWithdrawReview" link type="primary" @click="selectRequestAction('withdraw', row)">撤回</ElButton>
            <ElButton v-if="row.reviewState === 'review_approved' && row.canSubmit" link type="primary" @click="selectRequestAction('submit', row)">正式提交</ElButton>
            <ElButton link type="primary" @click="openWorkbench(row)">打开</ElButton>
            <ElButton v-if="row.canDelete" link type="danger" @click="selectRequestAction('delete', row)">删除草稿</ElButton>
            <ElButton v-if="row.canCancel" link type="danger" @click="selectRequestAction('cancel', row)">作废</ElButton>
          </template>
          <template v-else><ElButton v-if="returning" link type="primary" @click="returnIssueId = String(row.id)">归还</ElButton>
            <ElButton link :type="returning ? 'default' : 'primary'" @click="openWorkbench(row)">{{ issueMode ? row.status === 'pending' ? '办理' : '查看完整记录' : '办理本次到货' }}</ElButton></template></div></template>
      </ArtTable>
      <div v-if="loaded && !loading && !rows.length" class="labos-empty-actions">
        <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
      </div>
    </div>
    <MaterialRequestActionDialog v-if="kind === 'requests'" v-model="requestAction" @applied="requestActionApplied" @reload="load" />
    <ElDialog v-if="returnIssueId" :model-value="true" title="归还原单" class="labos-fit-dialog" width="min(600px, calc(100% - 24px))" append-to-body :close-on-click-modal="false" :close-on-press-escape="false" :show-close="false">
      <MaterialReturnForm :issue-id="returnIssueId" :warehouses="meta?.warehouses" @close="returnIssueId = ''" @returned="returnApplied" />
    </ElDialog>
    <ElDialog v-model="fullTextVisible" :title="fullTextTitle" width="min(640px, calc(100% - 24px))" class="labos-note-dialog" append-to-body>
      <p class="labos-full-text">{{ fullText }}</p>
      <template #footer><ElButton @click="fullTextVisible = false">关闭</ElButton></template>
    </ElDialog>
    <ElDialog v-model="legacyDialog" :title="issueMode ? '旧领用历史' : '旧申报历史'" width="min(900px, calc(100% - 24px))" append-to-body>
      <p>仅显示有权读取的历史记录；旧库存不会自动计入当前库存。</p><p v-if="legacyError" role="alert">{{ legacyError }}</p>
      <div class="labos-table">
        <ArtTable :data="legacyRows" :columns="legacyColumns" :loading="legacyLoading" :row-key="legacyRowKey" :show-table-header="false" border empty-height="auto"
          :empty-text="issueMode ? '无可读取的旧领用。' : '无可读取的旧申报。'" :column-settings-key="issueMode ? 'material-legacy-issues' : 'material-legacy-requests'">
          <template #actions="{ row }"><ElButton link type="primary" @click="openLegacyRequest(row)">查看</ElButton></template>
        </ArtTable>
      </div>
      <ElPagination v-if="legacyTotal > 20" :current-page="legacyPage" :page-size="20" :total="legacyTotal" layout="prev, pager, next, total" @current-change="loadLegacyRequests" />
    </ElDialog>
    <MaterialReceiptEventDialog v-model="eventDetail" :warehouse-name="warehouseName" :view-amount="meta?.capabilities.viewAmount" @print="printReceiptLabels">
      <template #actions>
        <ElButton v-if="eventDetail" @click="openEventWorkbench(eventDetail)">来源单据</ElButton>
        <ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && meta?.capabilities.reverseReceipt" type="danger" plain @click="openEventWorkbench(eventDetail)">整笔冲正</ElButton>
      </template>
    </MaterialReceiptEventDialog>
    <MaterialReceiptLabels v-if="labelReceipt" :receipt="labelReceipt" :meta="meta" @close="labelReceipt = null" />
    <ElDialog v-model="quickVisible" title="单据详情" class="labos-fit-dialog workflow-preview" :width="`min(${issueMode ? 560 : 660}px, calc(100% - 24px))`" align-center append-to-body>
      <p v-if="quickLoading" role="status">正在读取详情…</p>
      <ElAlert v-else-if="quickError" type="error" :closable="false" :title="quickError" />
      <template v-else-if="quickRecord">
        <div class="labos-detail-title"><h2>{{ issueMode ? quickRecord.snapshot?.name : quickRecord.title }}</h2><span>{{ issueMode ? quickRecord.snapshot?.code : quickRecord.no }}</span></div>
        <MaterialRequestStage v-if="kind === 'requests'" :row="quickRecord" />
        <dl class="labos-fields"><div v-for="field in quickFields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }"><dt>{{ field[0] }}</dt><dd>{{ field[1] }}</dd></div></dl>
        <div v-if="!issueMode" class="labos-table workflow-preview-items">
          <ArtTable :data="quickRecord.items || []" :columns="quickItemColumns" :show-table-header="false" :column-settings-key="`material-${kind}-preview`" border empty-height="auto" empty-text="暂无申报明细" row-key="id">
            <template #name="{ row }"><strong>{{ row.name }}</strong><small v-if="row.spec" class="labos-cell-caption">{{ row.spec }}</small></template>
            <template #receiptStatus="{ row }"><ElTag size="small" :type="statusType(row.receiptStatus)">{{ statusLabel(row.receiptStatus) }}</ElTag></template>
          </ArtTable>
        </div>
      </template>
      <template #footer>
        <ElButton @click="quickVisible = false">关闭</ElButton>
        <ElButton v-if="quickRecord" type="primary" @click="openWorkbench(quickRecord)">{{ quickActionLabel }}</ElButton>
      </template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, inject, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Close, Plus, Download, Camera, Printer } from '@element-plus/icons-vue'
import { ElMessage } from 'element-plus'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
import MaterialRequestActionDialog from '@/components/labos/MaterialRequestActionDialog.vue'
import MaterialRequestStage from '@/components/labos/MaterialRequestStage.vue'
import MaterialReceiptEventDialog from '@/components/labos/MaterialReceiptEventDialog.vue'
const MaterialReceiptLabels = defineAsyncComponent(() => import('@/components/labos/MaterialReceiptLabels.vue'))
const MaterialReturnForm = defineAsyncComponent(() => import('@/components/labos/MaterialReturnForm.vue'))
import ArtSearchBar, { type SearchFormItem } from '@/components/core/forms/art-search-bar/index.vue'
import { request, formatScaled } from '@/api/labos-client'
const MaterialWatchPanel = defineAsyncComponent(() => import('@/components/labos/MaterialWatchPanel.vue'))
import { getMeta, type Meta } from '@/api/materials'
import { materialId, materialReportPath, materialDownload, canPrintReceipt, type MaterialRecord } from '@/api/material-workbench'
import { departmentFillState, requestActionDetails, type RequestAction, type RequestActionTarget } from '@/api/material-request'
import { issueUsages, workflowQuery, workflowListPath, workflowDetailPath, workflowStatuses, type WorkflowKind } from '@/api/workflow-query'
import type { ColumnOption } from '@/types/component'

const route = useRoute(), router = useRouter()
const kind = computed<WorkflowKind>(() => String(route.name).startsWith('Issue') ? 'issues' :
  String(route.name).startsWith('Acceptance') ? 'acceptance' : 'requests')
const issueMode = computed(() => kind.value === 'issues')
const detailMode = computed(() => route.params.id !== undefined)
const eventsMode = computed(() => !detailMode.value && kind.value === 'acceptance' && route.query.view === 'events')
const title = computed(() => eventsMode.value ? '验收历史事件' : ({ requests: '申报记录', acceptance: '验收待办', issues: '领用记录' })[kind.value])
const openScanner = inject<(action?: 'return') => void>('labos-open-scanner', () => {})
const returning = computed(() => issueMode.value && route.query.usage === 'returnable' && Boolean(meta.value?.capabilities.adjustStock))
const returnIssueId = ref('')
const form = reactive({ q: '', status: '', usage: '', from: '', to: '' })
const searchBar = ref<InstanceType<typeof ArtSearchBar> | null>(null)
const dateError = ref('')
const fullTextVisible = ref(false), fullTextTitle = ref(''), fullText = ref('')
const rows = shallowRef<Record<string, any>[]>([]), record = ref<Record<string, any> | null>(null)
const requestAction = ref<RequestActionTarget | null>(null)
const meta = ref<Meta | null>(null)
const total = ref(0), loading = ref(false), loaded = ref(false), error = ref('')
const legacyDialog = ref(false), legacyLoading = ref(false), legacyError = ref(''), legacyRows = shallowRef<Record<string, any>[]>([]), legacyPage = ref(1), legacyTotal = ref(0)
const exporting = ref(false), exportError = ref(''), eventDetail = ref<Record<string, any> | null>(null)
const labelReceipt = ref<MaterialRecord | null>(null)
const quickVisible = ref(false), quickLoading = ref(false), quickError = ref(''), quickRecord = ref<MaterialRecord | null>(null)
let quickTicket = 0
let ticket = 0, alive = true
let listAbortCtrl: AbortController | undefined
const cnDateTimeFmt = new Intl.DateTimeFormat('zh-CN', { hour12: false, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit' })
const labels: Record<string, string> = {
  draft: '草稿', pending_review: '待复核', review_approved: '审核通过 · 待提交', returned: '已退回', submitted: '已提交', cancelled: '已取消', pending: '待办理',
  partial: '部分验收', done: '已完成', closed: '已结案', issued: '已发放', rejected: '已驳回', acceptance: '合格验收', rejection: '拒收', close: '差缺结案', withdrawal: '验收撤销', reversal: '整笔冲正'
}
const statusLabel = (value: string) => value === 'pending'
  ? issueMode.value ? '待发放' : '待验收' : labels[value] || value || '—'
const statusType = (value: string): 'primary' | 'success' | 'warning' | 'danger' | 'info' =>
  value === 'submitted' || value === 'partial' ? 'primary' : value === 'done' || value === 'issued' || value === 'review_approved' ? 'success' :
    value === 'pending' || value === 'pending_review' || value === 'open' ? 'warning' : value === 'rejected' || value === 'returned' ? 'danger' : 'info'
const dateText = (value: string) => {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '—' : cnDateTimeFmt.format(date)
}
const warehouseName = (code: string) => meta.value?.warehouses.find(row => row.code === code)?.name || code
const pagination = computed(() => {
  const page = Number(route.query.page), size = Number(route.query.pageSize)
  return { current: Number.isSafeInteger(page) && page > 0 ? page : 1,
    size: [10, 20, 50].includes(size) ? size : 10, total: total.value }
})
const paginationOptions = { align: 'right' as const, layout: 'total, prev, pager, next, sizes', pageSizes: [10, 20, 50], pagerCount: 5 }
const activeConditions = computed(() => {
  const keys = eventsMode.value ? [] : issueMode.value ? ['q', 'status', 'usage'] : ['q', 'status', 'from', 'to']
  const fieldLabels: Record<string, string> = {
    q: '关键词', status: kind.value === 'acceptance' ? '验收进度' : '单据状态', usage: '归还', from: '开始日期', to: '结束日期'
  }
  return keys.filter(key => typeof route.query[key] === 'string' && route.query[key] &&
    (key !== 'usage' || issueUsages.some(([value]) => value === route.query[key])) &&
    (!issueMode.value || key !== 'status' || workflowStatuses.issues.some(([value]) => value === route.query[key]))).map(key => ({
    key, label: fieldLabels[key], text: (key === 'status' ? workflowStatuses[kind.value] : key === 'usage' ? issueUsages : [])
      .find(row => row[0] === route.query[key])?.[1] || String(route.query[key])
  }))
})
const summary = computed(() => activeConditions.value.map(condition => `${condition.label}：${condition.text}`).join(' · '))
const searchItems = computed<SearchFormItem[]>(() => [
  { key: 'q', label: '搜索记录', semantic: 'keyword', type: 'input', props: { placeholder: issueMode.value ? '单号、物资、申请人、用途' : '单号、主题、物资、申报人', maxlength: 200, clearable: true, 'aria-label': '搜索业务记录' } },
  { key: 'status', label: kind.value === 'acceptance' ? '验收进度' : '状态', semantic: 'status', type: 'select', props: { placeholder: kind.value === 'acceptance' ? '全部进度' : '全部状态', options: workflowStatuses[kind.value].map(([value, label]) => ({ value, label })), 'aria-label': '业务状态' } },
  ...(!issueMode.value ? [
    { key: 'from', label: '开始日期', semantic: 'date' as const, type: 'date', props: { name: 'from', placeholder: '开始日期', popperClass: 'labos-date-picker', valueFormat: 'YYYY-MM-DD', 'aria-label': '开始日期' } },
    { key: 'to', label: '结束日期', semantic: 'date' as const, type: 'date', props: { name: 'to', placeholder: '结束日期', popperClass: 'labos-date-picker', valueFormat: 'YYYY-MM-DD', 'aria-label': '结束日期', 'aria-invalid': Boolean(dateError.value), 'aria-describedby': dateError.value ? 'labos-date-error' : undefined } }
  ] : [{ key: 'usage', label: '归还', type: 'select', props: { placeholder: '全部记录', options: issueUsages.filter(([value]) => value !== 'returnable' || meta.value?.capabilities.adjustStock).map(([value, label]) => ({ value, label })), 'aria-label': '归还筛选' } }])
])
const columns = computed<ColumnOption[]>(() => eventsMode.value ? [
  { prop: 'snapshot.name', label: '物资名称', minWidth: 96, className: 'labos-name-cell', showOverflowTooltip: true },
  { prop: 'label', label: '标签', width: 88, useSlot: true, disabled: true },
  { prop: 'snapshot.code', label: '物资编码', minWidth: 96 },
  { prop: 'requestId', label: '申报单', width: 84, formatter: (row: Record<string, any>) => `#${row.requestId ?? '—'} r${row.requestRevision ?? 0}` },
  { prop: 'date', label: '日期', width: 94 }, { prop: 'actorName', label: '办理人', minWidth: 74 },
  { prop: 'eventType', label: '事件', minWidth: 82, useSlot: true },
  { prop: 'reversed', label: '冲正', width: 58, formatter: row => row.reversed ? '已冲正' : '—' },
  ...[['qtyM', '合格量'], ['rejectedQtyM', '拒收量'], ['closedQtyM', '结案量']].map(([prop, label]) =>
    ({ prop, label, width: 66, align: 'right', formatter: (row: Record<string, any>) => formatScaled(row[prop] || 0) })),
  { prop: 'eventAmount', label: '实付总额', minWidth: 84, useSlot: true },
  { prop: 'actions', label: '操作', width: 148, useSlot: true, className: 'labos-action-cell' }
] : kind.value === 'requests' ? [
  { prop: 'title', label: '申报主题', minWidth: 170, useSlot: true, disabled: true, className: 'labos-name-cell' },
  { prop: 'requestInfo', label: '申报信息', minWidth: 210, useSlot: true, className: 'labos-card-wide request-info-cell' },
  { prop: 'requestStage', label: '状态与下一步', minWidth: 340, useSlot: true, className: 'labos-card-wide request-stage-cell' },
  { prop: 'actions', label: '办理', minWidth: 190, useSlot: true, className: 'labos-action-cell' }
] : [
  { prop: 'title', label: issueMode.value ? '物资名称' : '申报主题', minWidth: 126, useSlot: true, className: 'labos-name-cell' },
  { prop: 'no', label: '单号', minWidth: 112 },
  { prop: 'creatorName', label: issueMode.value ? '申请人' : '申报人', minWidth: 78 },
  { prop: 'createdAt', label: issueMode.value ? '申请时间' : '申报时间', minWidth: 116, formatter: row => dateText(row.createdAt) },
  ...(issueMode.value ? [
    { prop: 'snapshot.code', label: '物资编码', minWidth: 96 },
    { prop: 'snapshot.spec', label: '规格', minWidth: 96, showOverflowTooltip: true },
    { prop: 'qtyM', label: '申请量', minWidth: 88, align: 'center' as const, formatter: (row: Record<string, any>) => `${formatScaled(row.qtyM)} ${row.snapshot?.unit || ''}`.trim() },
    { prop: 'purpose', label: '用途', minWidth: 100, useSlot: true, className: 'labos-card-wide' }
  ] : [
    { prop: 'collaborativeOpen', label: '协作填报', minWidth: 86, formatter: departmentFillState },
    { prop: 'itemCount', label: '明细', minWidth: 70, align: 'center' as const },
    { prop: 'progress.pendingItems', label: '待办', minWidth: 70, align: 'center' as const, formatter: (row: Record<string, any>) => row.progress?.pendingItems ?? '—' },
    { prop: 'progress', label: '验收进度', minWidth: 108, align: 'center' as const, useSlot: true }
  ]),
  { prop: 'status', label: '状态', minWidth: 88, align: 'center' as const, useSlot: true },
  { prop: 'actions', label: '办理', minWidth: 116, useSlot: true, className: 'labos-action-cell' }
])
const itemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 100, useSlot: true, className: 'labos-name-cell' },
  { prop: 'code', label: '物资编码', minWidth: 106 }, { prop: 'spec', label: '规格', minWidth: 82, showOverflowTooltip: true },
  { prop: 'manufacturer', label: '厂家', minWidth: 72 }, { prop: 'unit', label: '单位', width: 44 },
  { prop: 'qtyM', label: '申报量', width: 66, align: 'right', formatter: row => formatScaled(row.qtyM) },
  { prop: 'remainingQtyM', label: '剩余量', width: 66, align: 'right', formatter: row => formatScaled(row.remainingQtyM) },
  { prop: 'regionName', label: '区域', minWidth: 70 },
  { prop: 'purpose', label: '用途', minWidth: 100, useSlot: true, className: 'labos-card-wide' }, { prop: 'receiptStatus', label: '验收状态', width: 94, useSlot: true }
]
const quickItemColumns: ColumnOption[] = [
  itemColumns[0],
  { prop: 'qtyM', label: '申报量', width: 84, align: 'right', formatter: row => `${formatScaled(row.qtyM)} ${row.unit || ''}`.trim() },
  { prop: 'remainingQtyM', label: '待验量', width: 84, align: 'right', formatter: row => `${formatScaled(row.remainingQtyM)} ${row.unit || ''}`.trim() },
  itemColumns[itemColumns.length - 1]
]
const legacyRowKey = (row: Record<string, any>) => `${row.archiveId}-${row.id}`
const legacyColumns: ColumnOption[] = [
  { prop: 'no', label: '旧编号', minWidth: 92, formatter: row => issueMode.value ? `LY-${row.id}` : row.no },
  { prop: 'title', label: '主题', minWidth: 150, formatter: row => issueMode.value ? `${row.snapshot.name} · ${formatScaled(row.qty_m)} ${row.snapshot.unit}` : row.title },
  { prop: 'status', label: '状态', minWidth: 86, formatter: row => statusLabel(row.status) },
  { prop: 'created_at', label: '创建日期', minWidth: 142 },
  { prop: 'actions', label: '操作', width: 108, useSlot: true, className: 'labos-action-cell' }
]
const fields = computed(() => {
  const row = detailMode.value ? record.value : quickRecord.value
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
const quickFields = computed(() => fields.value.filter(([label, value]) => value && label !== '修订版本'))
const quickActionLabel = computed(() => {
  const row = quickRecord.value
  if (issueMode.value) return row?.status === 'pending' ? '办理领用' : '查看完整记录'
  if (kind.value === 'acceptance') return row && canReceiveRequest(row) ? '办理本次到货' : '查看验收记录'
  return '打开申报工作台'
})

async function load() {
  const current = ++ticket
  listAbortCtrl?.abort()
  const ctrl = new AbortController()
  listAbortCtrl = ctrl
  loading.value = true; loaded.value = false; error.value = ''; exportError.value = ''; dateError.value = ''; rows.value = []; record.value = null; eventDetail.value = null
  try {
    const query = currentListQuery()
    Object.assign(form, { q: '', status: '', usage: '', from: '', to: '' }, query)
    const [data, newMeta] = await Promise.all([
      request<Record<string, any>>(detailMode.value ? workflowDetailPath(kind.value, route.params.id)
        : eventsMode.value ? '/api/materials/receipts?' + new URLSearchParams({ page: query.page, pageSize: query.pageSize }) : workflowListPath(kind.value, route.query), { signal: ctrl.signal }),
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
    if (alive && current === ticket && !ctrl.signal.aborted) {
      error.value = caught instanceof Error ? caught.message : '读取失败，请重试。'
      total.value = 0
    }
  } finally {
    if (listAbortCtrl === ctrl) listAbortCtrl = undefined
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
async function open(row: Record<string, any>) {
  const current = ++quickTicket
  quickVisible.value = true; quickLoading.value = true; quickError.value = ''; quickRecord.value = null
  try {
    const data = await request<MaterialRecord>(workflowDetailPath(kind.value, row.id))
    if (current === quickTicket) quickRecord.value = issueMode.value ? data.issue : data
  } catch (caught) { if (current === quickTicket) quickError.value = caught instanceof Error ? caught.message : '读取详情失败。' }
  finally { if (current === quickTicket) quickLoading.value = false }
}
function openWorkbench(row: Record<string, any>) {
  router.push({ path: `/materials/${kind.value}/${row.id}/workbench`, query: workflowQuery(kind.value, route.query) })
}
function openAcceptance(row: Record<string, any>) { router.push(`/materials/acceptance/${materialId(row.id)}/workbench`) }
function requestWorkbenchLabel(row: Record<string, any>) {
  if (row.canApproveReview || row.canReturnReview) return '审核'
  if (row.canAddItem) return '继续填报'
  return ''
}
const canReceiveRequest = (row: Record<string, any>) => ['submitted', 'partial'].includes(row.status) && row.progress?.pendingItems > 0 && meta.value?.capabilities.receive
function returnApplied(_row: Record<string, any>, notice: string) { ElMessage.success(notice); void load() }
function selectRequestAction(action: RequestAction, row: Record<string, any>) { requestAction.value = { action, row } }
async function requestActionApplied(target: RequestActionTarget) {
  ElMessage.success(`${requestActionDetails(target.action).label}成功`)
  await load()
  if (loaded.value && !rows.value.length && pagination.value.current > 1) changePage(pagination.value.current - 1)
}
function openEventWorkbench(row: Record<string, any>) {
  try {
    const query = { ...currentListQuery(), eventId: materialId(row.id), eventItemId: row.itemId == null ? undefined : materialId(row.itemId) }
    eventDetail.value = null
    void router.push({ path: `/materials/acceptance/${materialId(row.requestId)}/workbench`, query })
  } catch {
    ElMessage.error('此验收记录未关联有效的申报单。')
  }
}
function printReceiptLabels(row: MaterialRecord) {
  if (canPrintReceipt(row)) { eventDetail.value = null; labelReceipt.value = row }
}
function create() { router.push({ path: `/materials/${issueMode.value ? 'issues' : 'requests'}/new/workbench`, query: workflowQuery(kind.value, route.query) }) }
const watchOpen = ref(false)
function applyWarning(row: MaterialRecord) {
  watchOpen.value = false
  router.push({ path: '/materials/requests/new/workbench', query: { warning: row.id } })
}
function back() { router.push({ path: '/materials/' + kind.value, query: route.query }) }
async function loadLegacyRequests(page = 1) { legacyLoading.value = true; legacyError.value = ''; try { const data = await request<{items: Record<string, any>[], total: number}>(`/api/materials/legacy-archives/${issueMode.value ? 'issues' : 'requests'}?page=${page}&pageSize=20`); legacyRows.value = data.items; legacyTotal.value = data.total; legacyPage.value = page } catch (caught) { legacyError.value = caught instanceof Error ? caught.message : '读取历史失败。' } finally { legacyLoading.value = false } }
function openLegacyRequests() { legacyDialog.value = true; void loadLegacyRequests() }
function openLegacyRequest(item: Record<string, any>) { legacyDialog.value = false; void router.push({ path: `/materials/${issueMode.value ? 'issues' : 'requests'}/${materialId(item.id)}/workbench`, query: { archiveId: materialId(item.archiveId) } }) }
watch(() => route.fullPath, load, { immediate: true })
watch(() => [form.from, form.to], () => { dateError.value = '' })
onBeforeUnmount(() => { alive = false; ticket++; listAbortCtrl?.abort() })
</script>
<style scoped>
.issue-purpose-preview.labos-note-preview { -webkit-line-clamp: 2; }
.workflow-preview .labos-detail-title { gap: 4px 12px; padding-bottom: 8px; }
.workflow-preview .labos-detail-title h2 { font-size: 18px; }
.workflow-preview .labos-fields { gap: 8px 16px; margin: 12px 0; }
.workflow-preview-items :deep(.el-table--scrollable-x .el-table__body tr) { --labos-field-count: 3; }
@media (max-width: 767px) {
  .workflow-preview .labos-fields { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
.request-list .labos-row-actions { flex-wrap: wrap; }
.request-list :deep(.el-table--scrollable-x .el-table__body td:is(.request-info-cell, .request-stage-cell)::before) { content: none !important; }
.request-list :deep(.el-table--scrollable-x .el-table__body td.labos-action-cell) { position: static !important; }
.request-list :deep(.el-table--scrollable-x .el-table__body td.labos-action-cell::after) { display: none; }
@media (min-width: 450px) {
  .request-list :deep(.el-table--scrollable-x .el-table__body tr:has(.labos-action-cell button)) { grid-template-columns: minmax(0, 1fr) auto; }
  .request-list :deep(.el-table--scrollable-x .el-table__body tr:has(.labos-action-cell button) td.labos-name-cell) { grid-column: 1; }
  .request-list :deep(.el-table--scrollable-x .el-table__body td.labos-action-cell:has(button)) { grid-column: 2; grid-row: 1; align-self: center; }
}
</style>
