<template>
  <section class="labos-workspace" :class="{ 'wz-multi-card': inventory }" :aria-busy="loading">
    <div v-if="inventory" class="wz-kpi-grid">
      <div class="wz-kpi-card">
        <div class="wz-kpi-label">{{ kpiKindLabel }}</div>
        <div class="wz-kpi-val">{{ stockSummary?.specCount ?? total }}</div>
        <div class="wz-kpi-sub">独立库别自动隔离 · 全部筛选结果</div>
      </div>
      <div class="wz-kpi-card">
        <div class="wz-kpi-label">在库总数量</div>
        <div class="wz-kpi-val">{{ totalQtyText }}</div>
        <div class="wz-kpi-sub">全库汇总（{{ stockSummary?.batchCount ?? 0 }} 条明细），刷新即更新</div>
      </div>
      <div class="wz-kpi-card" :class="{ 'is-warn': warningCount > 0 }">
        <div class="wz-kpi-label">低库存 / 近效期预警</div>
        <div class="wz-kpi-val" :style="{ color: warningCount > 0 ? 'var(--el-color-warning)' : undefined }">{{ warningCount }}</div>
        <div class="wz-kpi-sub">{{ warningSubText }}</div>
      </div>
      <div class="wz-kpi-card">
        <div class="wz-kpi-label">库存总值</div>
        <div class="wz-kpi-val" :class="{ 'wz-kpi-val-sm': !meta?.capabilities.viewAmount }">{{ totalAmountText }}</div>
        <div class="wz-kpi-sub">需金额查看权限</div>
      </div>
    </div>
    <div :class="{ 'wz-panel-card': inventory }">
    <ArtSearchBar :model-value="form" @update:model-value="Object.assign(form, $event)" :items="searchItems" :span="6" :gutter="16"
      :labos-compact="true" :show-reset="false" label-position="top" :disabled-search="loading"
      @search="search" @reset="reset" />
    <div class="labos-list-toolbar">
      <span class="labos-count" role="status">{{ loading ? '正在读取记录' : error ? '读取未完成' : loaded ? `共 ${total} 条记录` : '' }}</span>
      <div class="labos-list-actions">
        <ElButton v-if="inventory && meta?.capabilities.adjustStock" :icon="Back" @click="router.push({ path: '/materials/issues', query: { usage: 'returnable' } })">归还</ElButton>
        <ElButton v-if="inventory && canOpenStock && !narrow" type="primary" :icon="Plus" @click="openStockAction('opening')">{{ openingLabel }}</ElButton>
        <ElButton v-if="inventory && canOpenStock && !narrow" @click="openStockAction('import')">{{ importLabel }}</ElButton>
        <ElButton v-if="inventory && meta?.capabilities.manageCatalog" @click="editMaterial()">维护物资信息</ElButton>
        <ElButton v-if="inventory && meta?.capabilities.priceReceipt" @click="openPrices()">维护金额</ElButton>
        <ElDropdown v-if="inventory && meta?.capabilities.createIssue" trigger="click" @command="openStockAction">
          <ElButton>库存管理<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton>
          <template #dropdown><ElDropdownMenu>
            <ElDropdownItem v-if="narrow && canOpenStock" command="opening">{{ openingLabel }}</ElDropdownItem>
            <ElDropdownItem v-if="narrow && canOpenStock" command="import">{{ importLabel }}</ElDropdownItem>
            <ElDropdownItem command="families">按品种汇总</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.adjustStock && meta?.capabilities.viewAmount" command="count">库存盘点</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.adjustStock && meta?.capabilities.issueStock && meta?.capabilities.advancedRead" command="incident">物资异常</ElDropdownItem>
            <ElDropdownItem command="catalog">物资档案</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.advancedRead" command="batch">批次维护</ElDropdownItem>
          </ElDropdownMenu></template>
        </ElDropdown>
        <ElButton v-else-if="meta?.capabilities.advancedRead" :icon="Setting" @click="router.push({ path: '/materials/tools', query: { mode: 'catalog' } })">物资维护</ElButton>
        <ElTooltip content="刷新列表"><ElButton :icon="Refresh" circle aria-label="刷新列表" :loading="loading" @click="load" /></ElTooltip>
      </div>
    </div>
    <div v-if="activeConditions.length" class="labos-active-filters" aria-label="已生效筛选">
      <ElButton v-for="condition in activeConditions" :key="condition.key" class="labos-filter-chip" :disabled="loading"
        :aria-label="`移除${condition.label}筛选：${condition.text}`" @click="clearFilter(condition.key)">
        <span>{{ condition.label }}：{{ condition.text }}</span><ElIcon><Close /></ElIcon>
      </ElButton>
      <ElButton text :icon="Close" :disabled="loading" @click="reset">清除筛选</ElButton>
    </div>
    <div v-if="error" class="labos-error-state" role="alert">
      <p>{{ error }}</p><ElButton :icon="Refresh" @click="load">重新查询</ElButton>
      <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
    </div>
    <div v-else class="labos-table labos-record-table" :class="{ 'stock-list': inventory }">
      <ArtTable :data="rows" :columns="columns" :loading="loading" row-key="id" :column-settings-key="inventory ? 'material-inventory-specifications' : 'material-catalog'"
        :show-table-header="false" :pagination="pagination" :pagination-options="paginationOptions"
        :empty-text="emptyText" :border="true" empty-height="auto"
        @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #name="{ row }">
          <ElButton link type="primary" class="labos-name" @click="openRow(row)">{{ row.name }}</ElButton>
        </template>
        <template #qtyM="{ row }"><strong>{{ formatScaled(row.qtyM) }}</strong><span class="stock-card-unit"> {{ row.unit }}</span></template>
        <template #batchCount="{ row }"><ElButton link type="primary" @click="openRow(row)">{{ row.batchCount }} 条明细</ElButton></template>
        <template #stockQtyM="{ row }"><span class="labos-number">{{ formatScaled(row.stockQtyM) }}</span></template>
        <template #trackingMode="{ row }">{{ trackingLabels[row.trackingMode] || row.trackingMode || '—' }}</template>
        <template #remark="{ row }">
          <span class="labos-note" :class="{ 'labos-note-preview': isLongText(row.remark) }">{{ row.remark || '—' }}</span>
          <ElButton v-if="isLongText(row.remark)" link type="primary" class="labos-note-toggle"
            :aria-label="`查看${row.name}的完整物资备注`" @click="showFullText('物资备注', row.remark)">全文</ElButton>
        </template>
      </ArtTable>
      <div v-if="loaded && !loading && !rows.length" class="labos-empty-actions">
        <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
      </div>
    </div>
    </div>
    <ElDialog v-model="fullTextVisible" :title="fullTextTitle" width="min(640px, calc(100% - 24px))" class="labos-note-dialog" append-to-body>
      <p class="labos-full-text">{{ fullText }}</p>
      <template #footer><ElButton @click="fullTextVisible = false">关闭</ElButton></template>
    </ElDialog>
    <MaterialIssueDialog v-if="issueStock" :stock="issueStock" @close="issueStock = null" @applied="issueApplied" />
    <ElDialog v-model="batchVisible" :title="batchGroup ? `${batchGroup.name} · ${batchGroup.spec || '未填规格'}` : '库存明细'" class="labos-fit-dialog" width="min(1360px, calc(100% - 24px))" align-center append-to-body>
      <MaterialImagePanel
        v-if="batchVisible && batchGroup"
        :catalog-id="batchRows[0]?.catalogId ?? batchGroup.id"
        :name="batchGroup.name"
        :spec="batchGroup.spec"
        :material-type="batchRows[0]?.materialType || ''"
        :editable="Boolean(meta?.capabilities.manageCatalog)"
        compact
        :title="meta?.capabilities.manageCatalog ? '同品名规格物资照片' : '同品名规格参考图'"
        @changed="refreshBatchImages"
      />
      <ElAlert v-if="batchError" type="error" :title="batchError" :closable="false" />
      <div class="labos-table labos-record-table">
      <ArtTable :data="batchRows" :columns="batchColumns" :loading="batchLoading" row-key="id"
        :show-table-header="false" :pagination="{ current: batchPage, size: 10, total: batchTotal }" :pagination-options="{ layout: 'total, prev, pager, next', pagerCount: 5 }"
        border empty-height="auto" empty-text="暂无库存明细" class="wz-batch-table" @pagination:current-change="loadBatches">
        <template #photo="{ row }">
          <div class="wz-row-photo">
            <MaterialAuthThumb
              v-if="batchImgMap[batchRowKey(row)]"
              :thumb-url="batchImgMap[batchRowKey(row)].thumbUrl"
              :preview-url="batchImgMap[batchRowKey(row)].previewUrl"
              :size="40"
            />
            <span v-else class="labos-count">—</span>
            <small v-if="batchImgMap[batchRowKey(row)] && batchImgMap[batchRowKey(row)].matchLevel !== 'exact'" class="wz-photo-tag">
              {{ batchImgMap[batchRowKey(row)].matchLabel }}
            </small>
          </div>
        </template>
        <template #actions="{ row }"><div class="labos-row-actions wz-batch-actions">
          <ElButton v-if="meta?.capabilities.createIssue && row.active && row.qtyM > 0" link type="primary" @click="openIssue(row)">领用</ElButton>
          <ElButton v-if="meta?.capabilities.manageCatalog" link @click="editMaterial(row.catalogId)">编辑</ElButton>
          <ElButton v-if="meta?.capabilities.manageLocation && row.regionId" link @click="editLocation(row)">位置</ElButton>
          <ElButton v-if="meta?.capabilities.priceReceipt" link @click="openPrices(row.id)">{{ row.amountPending ? '补金额' : '金额' }}</ElButton>
          <ElButton v-if="meta?.capabilities.advancedRead" link @click="openHistory(row)">履历</ElButton>
        </div></template>
      </ArtTable>
      </div>
    </ElDialog>
    <ElDialog v-model="historyOpen" :title="historyTitle" width="min(850px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body>
      <ElAlert v-if="historyError" :title="historyError" type="error" :closable="false" />
      <ElTable v-loading="historyBusy" :data="historyRows" size="small" max-height="420" empty-text="暂无履历">
        <ElTableColumn prop="date" label="日期" min-width="108" />
        <ElTableColumn prop="event" label="记录" min-width="105" />
        <ElTableColumn prop="quantity" label="数量变化" min-width="82" />
        <ElTableColumn prop="opened" label="开封日期" min-width="104" />
        <ElTableColumn prop="info" label="说明／库位" min-width="170" />
        <ElTableColumn label="来源" min-width="102"><template #default="{row}"><ElButton v-if="row.issueId" link @click="router.push(`/materials/issues/${row.issueId}/workbench`)">领用单 #{{ row.issueId }}</ElButton><ElButton v-else-if="row.requestId" link @click="router.push(`/materials/requests/${row.requestId}/workbench`)">申报单 #{{ row.requestId }}</ElButton></template></ElTableColumn>
      </ElTable>
      <ElPagination layout="prev, pager, next" :page-size="20" :current-page="historyPage" :total="historyTotal" @current-change="loadHistory" />
    </ElDialog>
    <ElDialog v-model="quickVisible" title="物资详情" class="labos-fit-dialog" width="min(540px, calc(100% - 24px))" align-center append-to-body>
      <template v-if="quickStock"><h2>{{ quickStock.name }}</h2><p>{{ quickStock.code }} · {{ quickStock.spec }} · {{ quickStock.unit }}</p>
        <dl class="labos-fields"><div><dt>管理方式</dt><dd>{{ trackingLabels[quickStock.trackingMode] || quickStock.trackingMode }}</dd></div><div><dt>分类</dt><dd>{{ quickStock.categoryName || '—' }}</dd></div><div class="labos-field-wide"><dt>备注</dt><dd>{{ quickStock.remark || '—' }}</dd></div></dl>
        <ElButton v-if="meta?.capabilities.manageCatalog" type="primary" @click="editMaterial(quickStock.id)">编辑物资</ElButton><ElButton @click="openDetail(quickStock)">查看完整资料</ElButton>
      </template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useMediaQuery } from '@vueuse/core'
import { Refresh, Close, Setting, ArrowDown, Plus, Back } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import ArtSearchBar, { type SearchFormItem } from '@/components/core/forms/art-search-bar/index.vue'
import MaterialIssueDialog from '@/components/labos/MaterialIssueDialog.vue'
import MaterialImagePanel from '@/components/labos/MaterialImagePanel.vue'
import MaterialAuthThumb from '@/components/labos/MaterialAuthThumb.vue'
import { batchMaterialImageSummary, type MaterialImageSummary } from '@/api/material-images'
import { ElMessage } from 'element-plus'
import { formatScaled, request } from '@/api/labos-client'
import type { MaterialRecord } from '@/api/material-workbench'
import {
  getMeta, listCatalog, listInventory, listStockSpecifications, getStockSummary, listQuery,
  type CatalogRow, type StockRow, type StockSpecification, type StockSummary, type Meta
} from '@/api/materials'
import type { ColumnOption } from '@/types/component'

const route = useRoute()
const router = useRouter()
const narrow = useMediaQuery('(max-width: 767px)')
function openStockAction(action: string) {
  const paths: Record<string, string> = { count: '/materials/inventory-counts', incident: '/materials/incidents', catalog: '/materials/catalog', opening: '/materials/quick-opening', families: '/materials/families' }
  if (action === 'batch') return router.push({ path: '/materials/tools', query: { mode: 'batches' } })
  if (action === 'import') return router.push({ path: '/materials/tools', query: { mode: 'openings' } })
  if (paths[action]) return router.push(paths[action])
}
const routeWarehouse = computed(() => (typeof route.meta?.warehouse === 'string' ? route.meta.warehouse : ''))
const inventory = computed(() => route.name === 'Inventory' || Boolean(routeWarehouse.value))
const warehouseTitle = computed(() => {
  if (routeWarehouse.value === 'REAGENT_CONSUMABLE') return '试剂耗材库'
  if (routeWarehouse.value === 'REAGENT') return '试剂库'
  if (routeWarehouse.value === 'CONSUMABLE') return '耗材库'
  if (routeWarehouse.value === 'OFFICE') return '办公劳保库'
  return '全库'
})
const kpiKindLabel = computed(() => {
  if (routeWarehouse.value === 'REAGENT_CONSUMABLE') return '试剂耗材种类'
  if (routeWarehouse.value === 'REAGENT') return '试剂在库种类'
  if (routeWarehouse.value === 'CONSUMABLE') return '耗材在库种类'
  if (routeWarehouse.value === 'OFFICE') return '办公劳保种类'
  return '物资在库种类'
})
const stockSummary = ref<StockSummary | null>(null)
let listAbortCtrl: AbortController | undefined
const cnDateFmt = new Intl.DateTimeFormat('zh-CN')
const warningCount = computed(() => (inventory.value ? (stockSummary.value?.warningCount ?? 0) : 0))
const warningSubText = computed(() => {
  const s = stockSummary.value
  if (!s) return '零库存 / 低于阈值 / 近效期（默认≤30天）'
  return `零库存 ${s.zeroCount} · 低库存 ${s.lowStockCount} · 近效期 ${s.nearExpiryCount}`
})
const totalAmountText = computed(() => {
  if (!meta.value?.capabilities.viewAmount) return '已按权限隐藏'
  return `¥ ${formatScaled(stockSummary.value?.totalAmountCents ?? 0, 100)}`
})
const totalQtyText = computed(() => formatScaled(stockSummary.value?.totalQtyM ?? 0))
const form = reactive({ q: '', catalogId: '', categoryId: '', trackingMode: '', regionId: '', warehouse: '' })
const filterKeys = ['q', 'catalogId', 'categoryId', 'trackingMode', 'regionId', 'warehouse'] as const
const rows = shallowRef<(CatalogRow | StockSpecification)[]>([])
const issueStock = ref<StockRow | null>(null)
const quickVisible = ref(false), quickStock = ref<CatalogRow | StockRow | null>(null)
const batchVisible = ref(false), batchGroup = ref<StockSpecification | null>(null), batchRows = shallowRef<StockRow[]>([])
const batchImgMap = reactive<Record<string, MaterialImageSummary>>({})
const batchRowKey = (row: StockRow) => `${row.id}`
const batchPage = ref(1), batchTotal = ref(0), batchLoading = ref(false), batchError = ref('')
let batchTicket = 0
let batchImgTicket = 0
const total = ref(0)
const loading = ref(false)
const loaded = ref(false)
const error = ref('')
const fullTextVisible = ref(false), fullTextTitle = ref(''), fullText = ref('')
const trackingLabels: Record<string, string> = { unit: '逐件', quantity: '数量' }
const categories = computed(() => meta.value?.categories ?? [])
const regions = computed(() => meta.value?.regions ?? [])
const meta = ref<Meta | null>(null)
const canOpenStock = computed(() => meta.value?.capabilities.advancedRead && (meta.value.openingClosed ? meta.value.capabilities.adjustStock : meta.value.capabilities.initialize))
const openingLabel = computed(() => meta.value?.openingClosed ? '快速存量补录' : '期初快速建库')
const importLabel = computed(() => meta.value?.openingClosed ? '存量补录导入' : '期初盘库导入')
let ticket = 0
let alive = true

const pageNumber = (value: unknown, fallback: number) =>
  typeof value === 'string' && /^[1-9]\d*$/.test(value) && Number.isSafeInteger(Number(value))
    ? Number(value) : fallback
const pagination = computed(() => ({
  current: pageNumber(route.query.page, 1),
  size: [10, 20, 50].includes(Number(route.query.pageSize)) ? Number(route.query.pageSize) : 10,
  total: total.value
}))
const paginationOptions = { align: 'right' as const, layout: 'total, prev, pager, next, sizes', pageSizes: [10, 20, 50], pagerCount: 5 }
const activeConditions = computed(() => {
  const q = listQuery(route.query)
  const labels: Record<string, string> = { q: '关键词', catalogId: '物资编号', categoryId: '物资分类', trackingMode: '管理方式', regionId: '归属区域', warehouse: '仓库' }
  const names: Record<string, string | undefined> = {
    categoryId: categories.value.find(row => String(row.id) === q.categoryId)?.name,
    trackingMode: trackingLabels[q.trackingMode || ''],
    regionId: regions.value.find(row => String(row.id) === q.regionId)?.name,
    warehouse: meta.value?.warehouses.find(row => row.code === q.warehouse)?.name
  }
  return filterKeys.filter(key => q[key] && key !== 'warehouse').map(key => ({ key, label: labels[key], text: names[key] || q[key] }))
})
const emptyText = computed(() => loading.value ? '正在读取…' : activeConditions.value.length ? '没有符合条件的记录' : inventory.value ? '暂无库存记录' : '暂无物资信息')
const searchItems = computed<SearchFormItem[]>(() => [
  { key: 'q', label: '搜索物资', semantic: 'keyword', type: 'input', props: { placeholder: '名称、编码、规格', clearable: true, maxlength: 200, 'aria-label': '搜索名称、编码、规格' } },
  ...(inventory.value ? [
    { key: 'regionId', label: '归属区域', semantic: 'region' as const, type: 'select', props: { placeholder: '全部区域', clearable: true, options: regions.value.map(row => ({ value: String(row.id), label: row.name })), 'aria-label': '归属区域' } },
  ] : [
    { key: 'categoryId', label: '物资分类', semantic: 'category' as const, type: 'select', props: { placeholder: '全部分类', clearable: true, options: categories.value.map(row => ({ value: String(row.id), label: row.name })), 'aria-label': '物资分类' } },
    { key: 'trackingMode', label: '管理方式', semantic: 'tracking' as const, type: 'select', props: { placeholder: '全部方式', clearable: true, options: [{ value: 'unit', label: '逐件' }, { value: 'quantity', label: '数量' }], 'aria-label': '管理方式' } }
  ])
])
const columns = computed<ColumnOption[]>(() => inventory.value ? [
  { prop: 'name', label: '物资名称', minWidth: 230, useSlot: true, disabled: true, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 250, showOverflowTooltip: true, formatter: (row: StockSpecification) => row.spec || '—' },
  { prop: 'qtyM', label: '在库合计', minWidth: 140, align: 'center', useSlot: true },
  { prop: 'batchCount', label: '库存明细', minWidth: 140, align: 'center', useSlot: true },
  { prop: 'trackingMode', label: '管理方式', minWidth: 130, align: 'center', useSlot: true, compactHidden: true }
] : [
  { prop: 'name', label: '物资名称', minWidth: 160, useSlot: true, disabled: true, className: 'labos-name-cell' },
  { prop: 'code', label: '物资编码', minWidth: 172 },
  { prop: 'spec', label: '规格', minWidth: 136, showOverflowTooltip: true, formatter: (row: CatalogRow) => row.spec || '—' },
  { prop: 'categoryName', label: '物资分类', minWidth: 106 },
  { prop: 'trackingMode', label: '管理方式', minWidth: 88, align: 'center', useSlot: true },
  { prop: 'stockQtyM', label: '总库存', minWidth: 100, align: 'center', useSlot: true },
  { prop: 'remark', label: '物资备注', minWidth: 164, useSlot: true, className: 'labos-card-wide' }
])

const batchColumns = computed<ColumnOption[]>(() => [
  { prop: 'photo', label: '照片', width: 76, align: 'center', useSlot: true },
  { prop: 'firstInboundAt', label: '入库 / 效期', width: 112, className: 'wz-wrap-cell', formatter: row => {
    const inAt = row.arrivalDate || dateText(row.firstInboundAt)
    return row.expiryDate ? `${inAt}\n效期 ${row.expiryDate}` : inAt
  } },
  { prop: 'batch', label: '批号', minWidth: 104, className: 'wz-wrap-cell', formatter: row => row.batch || '—' },
  { prop: 'manufacturer', label: '厂家', minWidth: 120, className: 'wz-wrap-cell', formatter: row => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', width: 106, className: 'wz-wrap-cell', formatter: row => row.regionName || '—' },
  { prop: 'location', label: '存放位置', minWidth: 145, className: 'wz-wrap-cell', formatter: row => row.location || '—' },
  { prop: 'qtyM', label: '在库', width: 74, align: 'right', formatter: row => `${formatScaled(row.qtyM)} ${row.unit}` },
  { prop: 'note', label: '备注', minWidth: 110, className: 'wz-wrap-cell', formatter: row => row.note || row.catalogRemark || '—' },
  ...(meta.value?.capabilities.viewAmount ? [{ prop: 'amountCents', label: '金额(元)', width: 78, align: 'right', formatter: (row: StockRow) => row.amountPending ? '待补' : formatScaled(row.amountCents, 100) }] : []),
  ...(meta.value?.capabilities.createIssue || meta.value?.capabilities.advancedRead ? [{ prop: 'actions', label: '操作', width: 248, useSlot: true, className: 'labos-action-cell' }] : [])
])

const historyOpen = ref(false), historyBusy = ref(false), historyTitle = ref('物资履历'), historyError = ref('')
const historyRows = shallowRef<MaterialRecord[]>([]), historyPage = ref(1), historyTotal = ref(0), historyStock = ref<StockRow>()
function openHistory(row: StockRow) {
  historyStock.value = row; historyTitle.value = `${row.name} · ${row.batch || '无批号'} · 物资履历`; historyOpen.value = true; void loadHistory(1)
}
let historyTicket = 0
async function loadHistory(page: number) {
  const row = historyStock.value
  if (!row) return
  const current = ++historyTicket
  historyError.value = ''; historyBusy.value = true; historyRows.value = []
  try {
    const data = await request<{items: MaterialRecord[]; total: number}>(`/api/lab/materials/watch/history/${row.id}?page=${page}`)
    if (current !== historyTicket) return
    const labels: Record<string,string> = { issue:'领用出库', return:'归还入库', receipt:'验收入库', opening:'期初／补录', reversal:'验收冲正', withdrawal:'验收撤销', defer:'手动延期', usable:'确认可用', review:'需复核', hold:'待处置' }
    historyRows.value = data.items.map(item => ({ ...item, event: labels[item.event] || '库存调整', quantity: item.qtyM == null ? '—' : `${formatScaled(item.qtyM)} ${row.unit}`, opened: item.opened || '—', info: [item.note, item.location].filter(Boolean).join(' · ') || '—' }))
    historyPage.value = page; historyTotal.value = data.total
  } catch (caught) { if (current === historyTicket) historyError.value = caught instanceof Error ? caught.message : '履历读取失败。' }
  finally { if (current === historyTicket) historyBusy.value = false }
}

function dateText(value: string | null) {
  if (!value) return '—'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '—' : cnDateFmt.format(date)
}
const isLongText = (value: unknown) => typeof value === 'string' && (value.length > 40 || value.includes('\n'))
function showFullText(title: string, value: string) {
  fullTextTitle.value = title
  fullText.value = value
  fullTextVisible.value = true
}

async function load() {
  const currentTicket = ++ticket
  listAbortCtrl?.abort()
  const ctrl = new AbortController()
  listAbortCtrl = ctrl
  const query = listQuery(route.query)
  for (const key of filterKeys) form[key] = query[key] || ''
  loading.value = true
  error.value = ''
  rows.value = []
  try {
    const baseFilter = { ...query, ...(routeWarehouse.value ? { warehouse: routeWarehouse.value } : {}) }
    const params = { ...baseFilter, page: pagination.value.current, pageSize: pagination.value.size }
    const [result, newMeta, summaryResult] = await Promise.all([
      inventory.value ? listStockSpecifications(params, ctrl.signal) : listCatalog(params, ctrl.signal),
      getMeta(),
      inventory.value ? getStockSummary(baseFilter, ctrl.signal) : Promise.resolve(null)
    ])
    if (!alive || currentTicket !== ticket) return
    if (!Array.isArray(result.items) || !Number.isSafeInteger(result.total)) throw new Error('列表响应格式无效。')
    rows.value = result.items
    total.value = result.total
    meta.value = newMeta
    stockSummary.value = inventory.value ? summaryResult : null
    loaded.value = true
  } catch (caught) {
    if (alive && currentTicket === ticket && !ctrl.signal.aborted) {
      error.value = caught instanceof Error ? caught.message : '读取失败，请重试。'
      total.value = 0
    }
  } finally {
    if (listAbortCtrl === ctrl) listAbortCtrl = undefined
    if (alive && currentTicket === ticket) loading.value = false
  }
}

function openRow(row: CatalogRow | StockSpecification) {
  if (!inventory.value) { quickStock.value = row as CatalogRow; quickVisible.value = true; return }
  batchGroup.value = row as StockSpecification
  batchRows.value = []
  batchTotal.value = 0
  batchVisible.value = true
  void loadBatches(1)
}

async function refreshBatchImages() {
  const currentImgTicket = ++batchImgTicket
  const list = batchRows.value
  if (!list.length) {
    for (const k of Object.keys(batchImgMap)) delete batchImgMap[k]
    return
  }
  try {
    const res = await batchMaterialImageSummary(
      list.map(r => ({
        key: batchRowKey(r),
        catalogId: r.catalogId,
        name: r.name,
        spec: r.spec,
        materialType: r.materialType || '',
        manufacturer: r.manufacturer || ''
      }))
    )
    if (!alive || currentImgTicket !== batchImgTicket) return
    const next = res.summaries || {}
    for (const k of Object.keys(batchImgMap)) {
      if (!Object.hasOwn(next, k)) delete batchImgMap[k]
    }
    Object.assign(batchImgMap, next)
  } catch {
    // keep current thumbs on transient error
  }
}

async function loadBatches(page: number) {
  if (!batchGroup.value) return
  const currentTicket = ++batchTicket
  const { regionId, warehouse } = listQuery(route.query)
  batchPage.value = page
  batchError.value = ''
  batchLoading.value = true
  try {
    const result = await listInventory({ regionId, warehouse: routeWarehouse.value || warehouse, specificationId: batchGroup.value.id, page, pageSize: 10 })
    if (!alive || currentTicket !== batchTicket) return
    batchRows.value = result.items
    batchTotal.value = result.total
    for (const k of Object.keys(batchImgMap)) delete batchImgMap[k]
    void refreshBatchImages()
  } catch (caught) {
    if (alive && currentTicket === batchTicket) { batchRows.value = []; batchTotal.value = 0; batchError.value = caught instanceof Error ? caught.message : '读取库存明细失败。' }
  } finally {
    if (alive && currentTicket === batchTicket) batchLoading.value = false
  }
}

function editMaterial(id?: number | string) {
  router.push({ path: '/materials/tools', query: { mode: 'catalog', id: id === undefined ? undefined : String(id) } })
}
function editLocation(row: StockRow) {
  router.push({ path: '/materials/tools', query: { mode: 'batches', action: 'location', catalogId: String(row.catalogId), regionId: String(row.regionId), warehouse: row.warehouse, batch: row.batch, expiryDate: row.expiryDate, manufacturer: row.manufacturer || '' } })
}
function openPrices(stockId?: number | string) {
  router.push({ path: '/materials/prices', query: { from: 'inventory', stockId: stockId === undefined ? undefined : String(stockId) } })
}

function search() {
  if (loading.value) return
  const query = Object.fromEntries(Object.entries(form).filter(([, value]) => value).map(([key, value]) => [key, value.trim()]))
  navigate({ ...query, page: '1', pageSize: String(pagination.value.size) })
}
function reset() {
  for (const key of filterKeys) form[key] = ''
  navigate({ page: '1', pageSize: String(pagination.value.size) })
}
function clearFilter(key: typeof filterKeys[number]) {
  const query = listQuery(route.query)
  delete query[key]
  navigate({ ...query, page: '1', pageSize: String(pagination.value.size) })
}
function navigate(query: Record<string, string>) {
  const target = { path: route.path, query }
  if (router.resolve(target).fullPath === route.fullPath) load()
  else router.push(target)
}
function changePage(page: number) {
  navigate({ ...listQuery(route.query), page: String(page), pageSize: String(pagination.value.size) })
}
function changeSize(size: number) {
  navigate({ ...listQuery(route.query), page: '1', pageSize: String(size) })
}
function openDetail(row: CatalogRow | StockRow) {
  const query = listQuery(route.query)
  if (!inventory.value) {
    router.push({ name: 'CatalogDetail', params: { id: row.id }, query })
  } else {
    const stock = row as StockRow
    router.push({ name: 'StockDetail', query: {
      ...query, stockCatalogId: String(stock.catalogId), stockRegionId: String(stock.regionId),
      stockWarehouse: stock.warehouse, stockBatch: stock.batch, stockExpiryDate: stock.expiryDate,
      stockManufacturer: stock.manufacturer || ''
    } })
  }
}

function openIssue(stock: StockRow) {
  issueStock.value = stock
}
function issueApplied() { issueStock.value = null; ElMessage.success('申请已提交，请在领用记录中查看办理进度。'); void load() }

watch(() => route.fullPath, load, { immediate: true })
onBeforeUnmount(() => { alive = false; ticket++; listAbortCtrl?.abort() })
</script>

<style scoped>
.wz-kpi-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; margin-bottom: 10px; }
.wz-kpi-card {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 4px 12px;
  background: var(--labos-surface);
  border: 1px solid var(--labos-border);
  border-radius: 14px;
  padding: 11px 14px;
  box-shadow: var(--labos-shadow-card);
  transition: border-color 0.15s ease, box-shadow 0.15s ease;
}
.wz-kpi-card:hover { border-color: #c6dafc; }
.wz-kpi-card.is-warn { background: #fefaf0; border-color: #f6d58c; }
.wz-kpi-label { font-size: 12px; font-weight: 500; color: var(--labos-muted); margin-bottom: 0; }
.wz-kpi-val {
  font-size: 22px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.01em;
  color: var(--labos-text);
  line-height: 1.2;
}
.wz-kpi-val-sm { font-size: 14px; font-weight: 500; color: var(--labos-muted); padding-top: 0; }
.wz-kpi-sub { width: 100%; font-size: 11.5px; color: var(--labos-hint); margin-top: 2px; line-height: 1.35; }
.wz-panel-card {
  background: var(--labos-surface);
  border: 1px solid var(--labos-border);
  border-radius: var(--labos-radius-card);
  padding: 14px 16px;
  box-shadow: var(--labos-shadow-card);
}
.wz-batch-actions { gap: 6px; flex-wrap: nowrap; }
.wz-row-photo { display: inline-flex; flex-direction: column; align-items: center; justify-content: center; gap: 2px; line-height: 1; }
.wz-photo-tag { font-size: 10px; line-height: 1.1; color: var(--labos-muted); }
.wz-batch-table :deep(.wz-wrap-cell .cell) { white-space: pre-line; word-break: break-word; line-height: 1.35; }
@media (max-width: 1100px) { .wz-kpi-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
@media (max-width: 767px) {
  .wz-kpi-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; margin-bottom: 8px; }
  .wz-kpi-card { padding: 9px 11px; border-radius: 12px; gap: 2px 6px; }
  .wz-kpi-val { font-size: 18px; }
  .wz-kpi-sub { font-size: 11px; display: -webkit-box; -webkit-line-clamp: 1; -webkit-box-orient: vertical; overflow: hidden; }
  .wz-panel-card { padding: 12px; border-radius: 14px; }
}
</style>
