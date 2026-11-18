<template>
  <section class="labos-workspace labos-detail" :aria-busy="loading">
    <div class="labos-detail-toolbar">
      <ElButton :icon="ArrowLeft" @click="back">返回{{ inventory ? '库存台账' : '物资信息库' }}</ElButton>
      <ElTooltip content="刷新详情"><ElButton :icon="Refresh" circle aria-label="刷新详情" :loading="loading" @click="load" /></ElTooltip>
      <ElButton v-if="record && !inventory && meta?.capabilities.manageCatalog" :icon="Edit" @click="tools('catalog', { id: record.id })">编辑物资</ElButton>
      <ElButton v-if="record && inventory" :icon="Setting" @click="tools('batches', identity())">维护批次</ElButton>
      <ElButton v-if="record && inventory && meta?.capabilities.manageLocation" :icon="Location" @click="tools('batches', { ...identity(), action: 'location' })">位置</ElButton>
      <ElButton v-if="record && inventory && meta?.capabilities.adjustStock" :icon="Edit" @click="tools('batches', { ...identity(), action: 'adjustment' })">调整</ElButton>
      <ElButton v-if="record && inventory && meta?.capabilities.createIssue && record.qtyM > 0" :icon="Promotion" @click="router.push({ path: '/materials/issues/new/workbench', query: identity() })">领用</ElButton>
    </div>
    <div v-if="error" class="labos-error-state" role="alert">
      <p>{{ error }}</p><ElButton :icon="Refresh" @click="load">重新查询</ElButton>
    </div>
    <div v-else-if="loading" class="labos-loading" role="status">正在读取详情…</div>
    <template v-else-if="record">
      <div class="labos-detail-title"><h2>{{ record.name }}</h2><span>{{ record.code }}</span><ElTag :type="record.active ? 'success' : 'info'">{{ record.active ? '启用' : '停用' }}</ElTag></div>
      <ElTabs v-if="inventory" v-model="tab" class="labos-detail-tabs" @tab-change="loadHistory(1)">
        <ElTabPane label="本批次出入库流水" name="movements" />
        <ElTabPane v-if="record.trackingMode === 'unit'" label="本批次单件记录" name="units" />
      </ElTabs>
      <dl class="labos-fields">
        <div v-for="field in fields" :key="field[0]" :class="{ 'labos-field-wide': field[2] }">
          <dt>{{ field[0] }}</dt><dd><a v-if="field[0] === 'SDS链接' && /^https?:\/\//i.test(String(field[1] || ''))" :href="field[1]" target="_blank" rel="noopener noreferrer">{{ field[1] }}</a><template v-else>{{ field[1] || '—' }}</template></dd>
        </div>
      </dl>
      <template v-if="inventory">
        <div v-if="historyError" class="labos-error-state" role="alert">
          <p>{{ historyError }}</p><ElButton :icon="Refresh" @click="loadHistory(historyPagination.current)">重新读取记录</ElButton>
        </div>
        <div v-else class="labos-table">
          <ArtTable :data="historyRows" :columns="historyColumns" :loading="historyLoading"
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
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Edit, Setting, Location, Promotion } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import { formatScaled, request } from '@/api/labos-client'
import {
  allRows, getCatalog, getMeta, listQuery, queryString,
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
const historyRows = ref<Record<string, any>[]>([])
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
const fields = computed(() => {
  const row = record.value
  if (!row) return []
  const result = [
    ['规格', row.spec], ['单位', row.unit], ['物资分类', row.categoryName],
    ['管理方式', row.trackingMode === 'unit' ? '逐件' : row.trackingMode === 'quantity' ? '数量' : row.trackingMode]
  ]
  if (inventory) {
    const stock = row as StockRow
    result.push(
      ['本厂家数量', `${formatScaled(stock.qtyM)} ${stock.unit}`], ['厂家', stock.manufacturer || '—'],
      ['归属区域', stock.regionName], ['仓库', meta.value?.warehouses.find(item => item.code === stock.warehouse)?.name || stock.warehouse],
      ['批次', stock.batch || '未填写'], ['有效期', stock.expiryDate || '未填写']
    )
    if (meta.value?.capabilities.viewAmount && Number.isSafeInteger(stock.amountCents)) {
      result.push(['本厂家分摊金额（元）', formatScaled(stock.amountCents, 100)])
    }
    result.push(['存放位置', stock.location || '未设置', 'wide'], ['库存备注', stock.note || '—', 'wide'])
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
    const currentMeta = await getMeta()
    let row: CatalogRow | StockRow
    if (inventory) {
      const key = identity()
      if (!/^[1-9]\d*$/.test(key.catalogId) || !/^[1-9]\d*$/.test(key.regionId) || !key.warehouse) throw new Error('库存批次参数无效。')
      const batches = await allRows<StockRow>('/api/materials/stock/batches', { ...key, detail: 1 })
      const match = batches.find(item => (item.manufacturer || '') === text('stockManufacturer'))
      if (!match) throw new Error('该库存记录已变化或不存在，请返回列表重新查询。')
      row = match
    } else {
      row = await getCatalog(String(route.params.id))
    }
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
onMounted(load)
onBeforeUnmount(() => { alive = false; loadTicket++; historyTicket++ })
</script>
