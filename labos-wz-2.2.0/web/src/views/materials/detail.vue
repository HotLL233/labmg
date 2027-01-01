<template>
  <section class="labos-workspace labos-detail" :aria-busy="loading">
    <ElButton class="detail-back" :icon="ArrowLeft" link @click="back">返回{{ inventory ? '库存台账' : '物资信息库' }}</ElButton>
    <header v-if="record && !loading" class="detail-heading">
      <div class="detail-identity">
        <h2>{{ record.name }}</h2>
        <div><span>{{ record.code }}</span><ElTag :type="record.active ? 'success' : 'info'">{{ record.active ? '启用' : '停用' }}</ElTag></div>
      </div>
      <div class="detail-actions">
        <ElButton v-if="!inventory" @click="router.push({ path: '/materials/inventory', query: { catalogId: String(record.id) } })">查看该物资库存</ElButton>
        <ElButton v-if="!inventory && meta?.capabilities.manageCatalog" :icon="Edit" @click="tools('catalog', { id: record.id })">编辑物资</ElButton>
        <template v-if="inventory && record.active && meta?.capabilities.createIssue && record.qtyM > 0">
          <ElButton type="primary" :icon="Promotion" @click="issue">领用</ElButton>
        </template>
        <LabosRowMenu :disabled="loading">
          <ElDropdownItem :icon="Refresh" @click="load">刷新详情</ElDropdownItem>
          <ElDropdownItem v-if="inventory && record?.catalogId" @click="router.push('/materials/catalog/' + record.catalogId)">查看物资档案</ElDropdownItem>
          <ElDropdownItem v-if="inventory && record && meta?.capabilities.advancedRead" :icon="Setting" @click="tools('batches', batchFilters())">维护批次</ElDropdownItem>
          <ElDropdownItem v-if="inventory && record && meta?.capabilities.manageLocation" :icon="Location" @click="tools('batches', { ...batchFilters(), action: 'location' })">调整位置</ElDropdownItem>
          <ElDropdownItem v-if="inventory && record && meta?.capabilities.adjustStock" :icon="Edit" @click="tools('batches', { ...batchFilters(), action: 'adjustment' })">库存调整</ElDropdownItem>
        </LabosRowMenu>
      </div>
    </header>
    <div v-if="error" class="labos-error-state" role="alert">
      <p>{{ error }}</p><ElButton :icon="Refresh" @click="load">重新查询</ElButton>
    </div>
    <div v-else-if="loading" class="labos-loading" role="status">正在读取详情…</div>
    <template v-else-if="record">
      <MaterialImagePanel
        class="detail-images"
        :catalog-id="inventory ? (record as StockRow).catalogId : record.id"
        :name="record.name"
        :spec="record.spec"
        :material-type="record.materialType || ''"
        :manufacturer="inventory ? ((record as StockRow).manufacturer || '') : ''"
        :editable="Boolean(meta?.capabilities.manageCatalog)"
        title="物资照片"
      />
      <dl v-if="inventory" class="stock-facts">
        <div><dt>在库</dt><dd class="labos-number">{{ formatScaled(record.qtyM) }} {{ record.unit }}</dd></div>
        <div><dt>存放位置</dt><dd>{{ record.location || '未设置' }}</dd></div>
        <div><dt>批号</dt><dd>{{ record.batch || '未填写' }}</dd></div>
        <div><dt>有效期</dt><dd>{{ record.expiryDate || '未填写' }}</dd></div>
      </dl>
      <component :is="inventory ? 'details' : 'section'" :key="record.id" class="detail-extras">
        <summary v-if="inventory">批次资料<template v-if="record.openedBottles?.length"> · {{ record.openedBottles.length }} 个开封余量</template></summary>
        <section v-if="inventory && record.openedBottles?.length" class="labos-detail-section" aria-label="开封余量">
          <h3>开封余量（{{ record.openedBottles.length }} 个）</h3>
          <ul>
            <li v-for="bottle in record.openedBottles" :key="bottle.id" class="labos-number">
              #{{ bottle.id }} · {{ bottle.openedDate }} 开封 · 余 {{ bottleRemainder(bottle, record.unit) }}<template v-if="bottle.measureUnit">（{{ formatScaled(bottle.remainingQtyM) }} {{ record.unit }}）</template>
            </li>
          </ul>
        </section>
        <dl class="labos-fields">
          <div v-for="field in fields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }">
            <dt>{{ field[0] }}</dt><dd><a v-if="field[0] === 'SDS链接' && /^https?:\/\//i.test(String(field[1] || ''))" :href="field[1]" target="_blank" rel="noopener noreferrer">{{ field[1] }}</a><template v-else>{{ field[1] || '—' }}</template></dd>
          </div>
        </dl>
      </component>
      <template v-if="inventory">
        <ElTabs v-if="record.trackingMode === 'unit'" v-model="tab" class="labos-detail-tabs" @tab-change="loadHistory(1)">
          <ElTabPane label="本批次出入库流水" name="movements" />
          <ElTabPane label="本批次单件记录" name="units" />
        </ElTabs>
        <h3 v-else class="stock-history-title">本批次出入库流水</h3>
        <div v-if="historyError" class="labos-error-state" role="alert">
          <p>{{ historyError }}</p><ElButton :icon="Refresh" @click="loadHistory(historyPagination.current)">重新读取记录</ElButton>
        </div>
        <div v-else class="labos-table labos-record-table">
          <ArtTable :data="historyRows" :columns="historyColumns" :loading="historyLoading" :column-settings-key="`material-stock-${tab}`"
            :show-table-header="false" :border="true" :pagination="historyPagination"
            :pagination-options="paginationOptions" empty-height="auto" empty-text="暂无记录"
            @pagination:current-change="loadHistory">
            <template #type="{ row }">{{ movementTypes[row.type] || row.type }}</template>
            <template #qtyM="{ row }"><span class="labos-number">{{ formatScaled(row.qtyM) }}</span></template>
            <template #status="{ row }"><ElTag :type="row.status === 'in_stock' ? 'success' : row.status === 'issued' ? 'primary' : 'info'">{{ unitStatuses[row.status] || row.status || '—' }}</ElTag></template>
            <template #createdAt="{ row }">{{ new Date(row.createdAt).toLocaleString('zh-CN') }}</template>
          </ArtTable>
        </div>
      </template>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Edit, Setting, Location, Promotion } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
import MaterialImagePanel from '@/components/labos/MaterialImagePanel.vue'
import { formatScaled, request } from '@/api/labos-client'
import {
  allRows, getCatalog, getMeta, listQuery, queryString, bottleRemainder,
  type CatalogRow, type StockRow, type Meta, type Page
} from '@/api/materials'
import type { ColumnOption } from '@/types/component'

const route = useRoute()
const router = useRouter()
const inventory = route.name === 'StockDetail'
const record = ref<CatalogRow | StockRow | null>(null)
const meta = ref<Meta | null>(null)
const error = ref('')
const loading = ref(true)
const tab = ref('movements')
const historyRows = shallowRef<Record<string, any>[]>([])
const historyError = ref('')
const historyLoading = ref(false)
const historyPagination = ref({ current: 1, size: 10, total: 0 })
const paginationOptions = { layout: 'total, prev, pager, next', pagerCount: 5, align: 'right' as const }
const movementTypes: Record<string, string> = { opening: '期初入库', receipt: '验收入库', reversal: '冲正', adjustment: '库存调整', issue: '领用发放' }
const unitStatuses: Record<string, string> = { in_stock: '在库', issued: '已发放', void: '已作废' }
let alive = true
let loadTicket = 0
let historyTicket = 0
const text = (key: string) => typeof route.query[key] === 'string' ? route.query[key] as string : ''
const identity = () => ({
  catalogId: text('stockCatalogId'), regionId: text('stockRegionId'),
  warehouse: text('stockWarehouse'), batch: text('stockBatch'), expiryDate: text('stockExpiryDate')
})
const batchFilters = () => ({ ...identity(), manufacturer: text('stockManufacturer') })
const fields = computed(() => {
  const row = record.value
  if (!row) return []
  const result = [
    ['规格', row.spec], ['单位', row.unit], ['物资分类', row.categoryName],
    ['管理方式', row.trackingMode === 'unit' ? '逐件' : row.trackingMode === 'quantity' ? '数量' : row.trackingMode]
  ]
  if (inventory) {
    const stock = row as StockRow
    const quantity = (value: number) => `${formatScaled(value)} ${stock.unit}`
    result.push(
      ['厂家', stock.manufacturer || '—'], ['归属区域', stock.regionName]
    )
    if (stock.firstMovementAt) result.push(['首次入库', new Date(stock.firstMovementAt).toLocaleDateString('zh-CN')])
    if (stock.openedDate) result.push(['批次开封日期', stock.openedDate])
    if (stock.damagedQtyM || stock.lostQtyM) result.push(
      ['损坏待处理', quantity(stock.damagedQtyM)], ['丢失／报废', quantity(stock.lostQtyM)]
    )
    if (meta.value?.capabilities.viewAmount) {
      result.push(['本厂家分摊金额（元）', stock.amountPending ? '金额待补' : formatScaled(stock.amountCents, 100)])
    }
    if (stock.note?.trim()) result.push(['库存备注', stock.note, 'wide'])
  } else {
    result.push(['CAS号', row.casNumber], ['纯度 / 浓度', row.purity],
      ['储存条件', row.storageConditions, 'wide'], ['SDS链接', row.sdsUrl, 'wide'],
      ['物资备注', row.remark, 'wide'])
  }
  return result
})
const historyColumns = computed<ColumnOption[]>(() => tab.value === 'movements' ? [
  { prop: 'type', label: '类型', width: 110, useSlot: true },
  { prop: 'qtyM', label: '数量', width: 100, align: 'right', useSlot: true },
  { prop: 'date', label: '业务日期', width: 130 },
  { prop: 'actorName', label: '经办人', minWidth: 110 },
  { prop: 'reason', label: '原因', minWidth: 180 },
  { prop: 'createdAt', label: '登记时间', minWidth: 180, useSlot: true }
] : [
  { prop: 'code', label: '单件码', minWidth: 230 },
  { prop: 'status', label: '状态', width: 100, useSlot: true },
  { prop: 'manufacturer', label: '厂家', minWidth: 150 },
  { prop: 'location', label: '存放位置', minWidth: 150 },
  { prop: 'note', label: '备注', minWidth: 180 }
])

async function load() {
  const current = ++loadTicket
  historyTicket++
  loading.value = true
  record.value = null
  historyRows.value = []
  error.value = ''
  try {
    const rowPromise = inventory
      ? (async () => {
          const key = identity()
          if (!/^[1-9]\d*$/.test(key.catalogId) || !/^[1-9]\d*$/.test(key.regionId) || !key.warehouse) throw new Error('库存批次参数无效。')
          const batches = await allRows<StockRow>('/api/materials/stock/batches', { ...key, detail: 1 })
          const match = batches.find(item => (item.manufacturer || '') === text('stockManufacturer'))
          if (!match) throw new Error('该库存记录已变化或不存在，请返回列表重新查询。')
          return match as CatalogRow | StockRow
        })()
      : getCatalog(String(route.params.id))
    const [currentMeta, row] = await Promise.all([getMeta(), rowPromise])
    if (!alive || current !== loadTicket) return
    meta.value = currentMeta
    record.value = row
    if (inventory) await loadHistory(1)
  } catch (caught) {
    if (alive && current === loadTicket) error.value = caught instanceof Error ? caught.message : '读取失败。'
  } finally {
    if (alive && current === loadTicket) loading.value = false
  }
}

async function loadHistory(page: number = 1) {
  if (!inventory || !record.value) return
  const current = ++historyTicket
  historyLoading.value = true
  historyError.value = ''
  historyRows.value = []
  try {
    const path = tab.value === 'units' ? 'units' : 'movements'
    const result = await request<Page<Record<string, any>>>(
      '/api/materials/stock/' + path + '?' + queryString({ ...identity(), page, pageSize: 10 })
    )
    if (!alive || current !== historyTicket) return
    historyRows.value = result.items
    historyPagination.value = { current: result.page, size: result.pageSize, total: result.total }
  } catch (caught) {
    if (alive && current === historyTicket) historyError.value = caught instanceof Error ? caught.message : '记录读取失败。'
  } finally {
    if (alive && current === historyTicket) historyLoading.value = false
  }
}

function back() {
  router.push({ path: inventory ? '/materials/inventory' : '/materials/catalog', query: listQuery(route.query) })
}
function tools(mode: string, query: Record<string, any>) {
  router.push({ path: '/materials/tools', query: { mode, ...query } })
}
function issue() {
  if (record.value) router.push({ path: '/materials/issues/new/workbench', query: { ...identity(), stockId: String(record.value.id) } })
}
watch(() => route.fullPath, () => { void load() })
onMounted(load)
onBeforeUnmount(() => { alive = false; loadTicket++; historyTicket++ })
</script>

<style scoped>
.detail-back.el-button { margin: 0 0 4px; }
.detail-images { margin: 10px 0; }
.detail-heading { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px 16px; }
.detail-identity { flex: 1 1 240px; min-width: 0; }
.detail-identity h2 { margin: 0 0 4px; font-size: 20px; font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; }
.detail-identity > div, .detail-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.detail-identity > div { color: var(--labos-muted); font-size: 13px; overflow-wrap: anywhere; }
.detail-actions .el-button { margin: 0; }
.stock-facts {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 2fr) repeat(2, minmax(0, 1fr));
  gap: 10px 18px;
  padding: 12px 16px;
  margin: 10px 0;
  background: var(--labos-surface-soft);
  border: 1px solid var(--labos-border-subtle);
  border-radius: 12px;
}
.stock-facts dt { color: var(--labos-muted); font-size: 12px; font-weight: 500; }
.stock-facts dd { margin: 3px 0 0; font-weight: 600; line-height: 1.4; overflow-wrap: anywhere; }
.stock-facts .labos-number { color: var(--labos-primary); font-size: 20px; font-variant-numeric: tabular-nums; }
.stock-history-title { margin: 12px 0 8px; font-size: 14px; font-weight: 600; }
.detail-extras > summary { width: fit-content; max-width: 100%; padding: 6px 0; color: var(--labos-primary); font-weight: 500; cursor: pointer; }
@media (max-width: 767px) {
  .detail-identity h2 { font-size: 20px; }
  .stock-facts { grid-template-columns: repeat(2, minmax(0, 1fr)); padding: 12px; }
  .detail-actions :deep(.labos-row-menu-trigger.el-button) { min-width: 44px; }
}
</style>
