<template>
  <section class="labos-workspace" :aria-busy="loading">
    <ArtSearchBar :model-value="form" @update:model-value="Object.assign(form, $event)" :items="searchItems" :span="6" :gutter="16"
      :labos-compact="true" :show-reset="false" label-position="top" :disabled-search="loading"
      @search="search" @reset="reset" />
    <div class="labos-list-toolbar">
      <span class="labos-count" role="status">{{ loading ? '正在读取记录' : error ? '读取未完成' : loaded ? `共 ${total} 条记录` : '' }}</span>
      <div class="labos-list-actions">
        <ElButton v-if="inventory && canOpenStock && !narrow" type="primary" :icon="Plus" @click="openStockAction('opening')">{{ openingLabel }}</ElButton>
        <ElButton v-if="inventory && canOpenStock && !narrow" @click="openStockAction('import')">{{ importLabel }}</ElButton>
        <ElButton v-if="inventory && !narrow" @click="openStockAction('families')">按品种汇总</ElButton>
        <ElDropdown v-if="inventory" trigger="click" @command="openStockAction">
          <ElButton>库存管理<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton>
          <template #dropdown><ElDropdownMenu>
            <ElDropdownItem v-if="narrow && canOpenStock" command="opening">{{ openingLabel }}</ElDropdownItem>
            <ElDropdownItem v-if="narrow && canOpenStock" command="import">{{ importLabel }}</ElDropdownItem>
            <ElDropdownItem v-if="narrow" command="families">按品种汇总</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.adjustStock && meta?.capabilities.viewAmount" command="count">库存盘点</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.adjustStock && meta?.capabilities.issueStock && meta?.capabilities.advancedRead" command="incident">物资异常</ElDropdownItem>
            <ElDropdownItem command="catalog">物资档案</ElDropdownItem>
            <ElDropdownItem v-if="meta?.capabilities.advancedRead" command="batch">批次维护</ElDropdownItem>
          </ElDropdownMenu></template>
        </ElDropdown>
        <ElButton v-else-if="meta?.capabilities.advancedRead" :icon="Setting" @click="router.push({ path: '/materials/tools', query: { mode: 'catalog' } })">物资维护</ElButton>
        <ElTooltip content="扫描条码"><ElButton :icon="Camera" circle aria-label="扫描条码" @click="openScanner" /></ElTooltip>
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
      <ArtTable :data="rows" :columns="columns" :loading="loading" row-key="id"
        :show-table-header="false" :pagination="pagination" :pagination-options="paginationOptions"
        :empty-text="emptyText" :border="true" empty-height="auto"
        @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #name="{ row }">
          <ElButton link type="primary" class="labos-name" @click="openDetail(row)">{{ row.name }}</ElButton>
        </template>
        <template #stockDate="{ row }">
          <span class="labos-number">{{ dateText(row.firstMovementAt) }}</span>
        </template>
        <template #qtyM="{ row }"><strong>{{ formatScaled(row.qtyM) }}</strong><span class="stock-card-unit"> {{ row.unit }}</span></template>
        <template #number="{ value }">{{ formatScaled(value ?? 0) }}</template>
        <template #materialStatus="{ row }">
          <template v-if="row.openedBottles?.length === 1">
            <span>余 {{ bottleRemainder(row.openedBottles[0], row.unit) }}</span>
            <small class="labos-cell-caption">{{ row.openedBottles[0].openedDate }} 开封</small>
          </template>
          <ElButton v-else-if="row.openedBottles?.length" link type="primary" @click="openDetail(row)">{{ row.openedBottles.length }} 个开封余量</ElButton>
          <span v-else-if="row.openedDate">{{ row.openedDate }} 开封</span>
          <span v-else-if="!row.lowStock && !row.expiryWarning">—</span>
          <div v-if="row.lowStock || row.expiryWarning" class="stock-alerts">
            <ElTag v-if="row.lowStock" type="danger" size="small">低库存</ElTag>
            <ElTag v-if="row.expiryWarning" type="warning" size="small">{{ row.expired ? '已过期' : '临期' }}</ElTag>
          </div>
        </template>
        <template #stockActions="{ row }">
          <div class="labos-row-actions">
            <ElButton v-if="meta?.capabilities.createIssue && row.qtyM > 0" link type="primary" aria-label="申请领用或借用" @click="openIssue(row as StockRow)">领用／借用</ElButton>
          </div>
        </template>
        <template #stockQtyM="{ row }"><span class="labos-number">{{ formatScaled(row.stockQtyM) }}</span></template>
        <template #trackingMode="{ row }">{{ trackingLabels[row.trackingMode] || row.trackingMode || '—' }}</template>
        <template #remark="{ row }">
          <span class="labos-note" :class="{ 'labos-note-preview': isLongText(row.remark) }">{{ row.remark || '—' }}</span>
          <ElButton v-if="isLongText(row.remark)" link type="primary" class="labos-note-toggle"
            :aria-label="`查看${row.name}的完整物资备注`" @click="showFullText('物资备注', row.remark)">全文</ElButton>
        </template>
        <template #note="{ row }"><span class="labos-note labos-note-preview" :title="row.note || row.catalogRemark">{{ row.note || row.catalogRemark || '—' }}</span></template>
      </ArtTable>
      <div v-if="loaded && !loading && !rows.length" class="labos-empty-actions">
        <ElButton v-if="pagination.current > 1" @click="changePage(1)">返回第1页</ElButton>
      </div>
    </div>
    <ElDialog v-model="fullTextVisible" :title="fullTextTitle" width="min(640px, calc(100% - 24px))" class="labos-note-dialog" append-to-body>
      <p class="labos-full-text">{{ fullText }}</p>
      <template #footer><ElButton @click="fullTextVisible = false">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, inject, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useMediaQuery } from '@vueuse/core'
import { Refresh, Close, Setting, Camera, ArrowDown, Plus } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import ArtSearchBar, { type SearchFormItem } from '@/components/core/forms/art-search-bar/index.vue'
import { formatScaled } from '@/api/labos-client'
import {
  getMeta, listCatalog, listInventory, listQuery, bottleRemainder,
  type CatalogRow, type StockRow, type Meta
} from '@/api/materials'
import type { ColumnOption } from '@/types/component'

const route = useRoute()
const router = useRouter()
const narrow = useMediaQuery('(max-width: 767px)')
const openScanner = inject('labos-open-scanner', () => {})
function openStockAction(action: string) {
  const paths: Record<string, string> = { count: '/materials/inventory-counts', incident: '/materials/incidents', catalog: '/materials/catalog', opening: '/materials/quick-opening', families: '/materials/families' }
  if (action === 'batch') return router.push({ path: '/materials/tools', query: { mode: 'batches' } })
  if (action === 'import') return router.push({ path: '/materials/tools', query: { mode: 'openings' } })
  if (paths[action]) return router.push(paths[action])
}
const inventory = computed(() => route.name === 'Inventory')
const form = reactive({ q: '', catalogId: '', categoryId: '', trackingMode: '', regionId: '', warehouse: '' })
const filterKeys = ['q', 'catalogId', 'categoryId', 'trackingMode', 'regionId', 'warehouse'] as const
const rows = ref<(CatalogRow | StockRow)[]>([])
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
  return filterKeys.filter(key => q[key]).map(key => ({ key, label: labels[key], text: names[key] || q[key] }))
})
const emptyText = computed(() => loading.value ? '正在读取…' : activeConditions.value.length ? '没有符合条件的记录' : inventory.value ? '暂无库存记录' : '暂无物资信息')
const searchItems = computed<SearchFormItem[]>(() => [
  { key: 'q', label: '搜索物资', semantic: 'keyword', type: 'input', props: { placeholder: '名称、编码、规格', clearable: true, maxlength: 200, 'aria-label': '搜索名称、编码、规格' } },
  ...(inventory.value ? [
    { key: 'regionId', label: '归属区域', semantic: 'region' as const, type: 'select', props: { placeholder: '全部区域', clearable: true, options: regions.value.map(row => ({ value: String(row.id), label: row.name })), 'aria-label': '归属区域' } },
    { key: 'warehouse', label: '仓库', semantic: 'warehouse' as const, type: 'select', props: { placeholder: '全部仓库', clearable: true, options: meta.value?.warehouses.map(row => ({ value: row.code, label: row.name })) || [], 'aria-label': '仓库' } }
  ] : [
    { key: 'categoryId', label: '物资分类', semantic: 'category' as const, type: 'select', props: { placeholder: '全部分类', clearable: true, options: categories.value.map(row => ({ value: String(row.id), label: row.name })), 'aria-label': '物资分类' } },
    { key: 'trackingMode', label: '管理方式', semantic: 'tracking' as const, type: 'select', props: { placeholder: '全部方式', clearable: true, options: [{ value: 'unit', label: '逐件' }, { value: 'quantity', label: '数量' }], 'aria-label': '管理方式' } }
  ])
])
const columns = computed<ColumnOption[]>(() => inventory.value ? [
  { prop: 'stockDate', label: '入库日期', width: 92, useSlot: true, className: 'labos-date-cell' },
  { prop: 'name', label: '物资名称', minWidth: 100, useSlot: true, className: 'labos-name-cell' },
  { prop: 'qtyM', label: '在库', width: 50, align: 'right', useSlot: true, className: 'stock-card-field' },
  { prop: 'borrowedQtyM', label: '借出未还', width: 72, align: 'right', useSlot: true, slotName: 'number' },
  { prop: 'ownedQtyM', label: '在库＋借出', width: 80, align: 'right', useSlot: true, slotName: 'number' },
  ...(rows.value.some(row => row.damagedQtyM) ? [{ prop: 'damagedQtyM', label: '损坏', width: 44, align: 'right', useSlot: true, slotName: 'number' }] : []),
  ...(rows.value.some(row => row.lostQtyM) ? [{ prop: 'lostQtyM', label: '丢失／报废', width: 80, align: 'right', useSlot: true, slotName: 'number' }] : []),
  { prop: 'spec', label: '规格', minWidth: 82, showOverflowTooltip: true, className: 'stock-card-field' },
  { prop: 'unit', label: '单位', width: 44 },
  { prop: 'manufacturer', label: '厂家', minWidth: 72, formatter: row => row.manufacturer || '—' },
  { prop: 'location', label: '存放位置', minWidth: 86, formatter: row => row.location || '未设置', showOverflowTooltip: true, className: 'stock-card-field' },
  { prop: 'expiryDate', label: '有效期', width: 90, formatter: row => row.expiryDate || '未填写', className: 'labos-date-cell stock-card-field' },
  { prop: 'materialStatus', label: '物资状态', minWidth: 118, useSlot: true, className: 'stock-card-field' },
  { prop: 'note', label: '备注', minWidth: 68, useSlot: true, className: 'labos-card-wide' },
  ...(meta.value?.capabilities.createIssue ? [{ prop: 'stockActions', label: '操作', width: 94, useSlot: true, className: 'labos-action-cell' }] : [])
] : [
  { prop: 'name', label: '物资名称', minWidth: 145, useSlot: true, className: 'labos-name-cell' },
  { prop: 'code', label: '物资编码', minWidth: 140 },
  { prop: 'spec', label: '规格', minWidth: 120, showOverflowTooltip: true },
  { prop: 'categoryName', label: '物资分类', minWidth: 92 },
  { prop: 'trackingMode', label: '管理方式', width: 82, useSlot: true },
  { prop: 'stockQtyM', label: '总库存', width: 86, align: 'right', useSlot: true },
  { prop: 'unit', label: '单位', width: 60 },
  { prop: 'remark', label: '物资备注', minWidth: 140, useSlot: true, className: 'labos-card-wide' }
])

function dateText(value: string | null) {
  if (!value) return '—'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '—' : date.toLocaleDateString('zh-CN')
}
const isLongText = (value: unknown) => typeof value === 'string' && (value.length > 40 || value.includes('\n'))
function showFullText(title: string, value: string) {
  fullTextTitle.value = title
  fullText.value = value
  fullTextVisible.value = true
}

async function load() {
  const currentTicket = ++ticket
  const query = listQuery(route.query)
  for (const key of filterKeys) form[key] = query[key] || ''
  loading.value = true
  error.value = ''
  rows.value = []
  try {
    const params = { ...query, page: pagination.value.current, pageSize: pagination.value.size }
    const [result, newMeta] = await Promise.all([
      inventory.value ? listInventory(params) : listCatalog(params),
      getMeta()
    ])
    if (!alive || currentTicket !== ticket) return
    if (!Array.isArray(result.items) || !Number.isSafeInteger(result.total)) throw new Error('列表响应格式无效。')
    rows.value = result.items
    total.value = result.total
    meta.value = newMeta
    loaded.value = true
  } catch (caught) {
    if (alive && currentTicket === ticket) {
      error.value = caught instanceof Error ? caught.message : '读取失败，请重试。'
      total.value = 0
    }
  } finally {
    if (alive && currentTicket === ticket) loading.value = false
  }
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
  router.push({ path: '/materials/issues/new/workbench', query: {
    catalogId: String(stock.catalogId), regionId: String(stock.regionId), warehouse: stock.warehouse,
    batch: stock.batch, expiryDate: stock.expiryDate, stockId: String(stock.id)
  } })
}

watch(() => route.fullPath, load, { immediate: true })
onBeforeUnmount(() => { alive = false; ticket++ })
</script>

<style scoped>
.stock-alerts { display: flex; gap: 4px; flex-wrap: wrap; margin-top: 2px; }
</style>
