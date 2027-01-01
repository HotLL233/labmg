<template>
  <section class="labos-workspace" :aria-busy="busy || loading">
    <div class="native-toolbar catalog-toolbar">
      <ElForm class="catalog-search" @submit.prevent="load(1)">
        <ElInput v-model="query" clearable maxlength="200" placeholder="编码、名称、规格或大类" aria-label="查询档案" />
        <ElButton :icon="Search" native-type="submit" :loading="loading" :disabled="busy">查询</ElButton>
      </ElForm>
      <ElButton v-if="canImport" :icon="Upload" type="primary" @click="importOpen = true">导入档案</ElButton>
    </div>
    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <p v-if="notice" role="status">{{ notice }}</p>
    <p v-if="!loading" class="labos-count catalog-result" role="status">共 {{ total.toLocaleString('zh-CN') }} 条参考档案</p>
    <div class="labos-table">
      <ArtTable :loading="loading" :data="rows" :columns="columns" row-key="code" empty-text="暂无公司存货档案" empty-height="auto" :show-table-header="false" :border="true" column-settings-key="material-purchase-catalog">
        <template #purchasable="{ row }">{{ row.purchasable ? '可采购' : '不可采购' }}</template>
      </ArtTable>
    </div>
    <ElPagination v-if="total > 30" :current-page="page" :page-size="30" :total="total" :disabled="busy" layout="prev, pager, next" :pager-count="5" @current-change="load" />
    <ElDialog v-model="importOpen" title="导入公司存货档案" width="min(520px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeImport">
      <p class="catalog-import-note">仅接受公司存货档案 .xls（最大 8 MiB）。导入将替换参考档案，不会增加或改动物资库存。</p>
      <LabosFilePicker label="选择公司档案 .xls" accept=".xls" :file-name="selected?.name" :disabled="busy" @change="selectFile" />
      <p v-if="importError" class="labos-error" role="alert">{{ importError }}</p>
      <template #footer><ElButton :disabled="busy" @click="closeImport()">取消</ElButton><ElButton :icon="Upload" type="primary" :loading="busy" :disabled="!selected" @click="replaceCatalog">确认导入档案</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { Search, Upload } from '@element-plus/icons-vue'
import { importPurchaseCatalog, listPurchaseCatalog, type PurchaseItem } from '@/api/purchase-catalog'
import { getMeta } from '@/api/materials'
import { LabosError } from '@/api/labos-client'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'

const query = ref(''), appliedQuery = ref(''), page = ref(1), total = ref(0), rows = ref<PurchaseItem[]>([])
const loading = ref(false), busy = ref(false), canImport = ref(false), importOpen = ref(false)
const selected = shallowRef<File | null>(null), error = ref(''), importError = ref(''), notice = ref('')
useUnsavedChanges({ dirty: computed(() => Boolean(selected.value)), busy, uncertain: false })
let ticket = 0
const columns = [
  { prop: 'code', label: '公司存货编码', minWidth: 150 },
  { prop: 'name', label: '存货名称', minWidth: 190, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格型号', minWidth: 145 },
  { prop: 'unit', label: '单位', width: 90 },
  { prop: 'categoryName', label: '公司存货大类', minWidth: 125 },
  { prop: 'purchasable', label: '采购属性', width: 100, useSlot: true }
]
async function load(next: number) {
  const current = ++ticket
  if (next === 1) appliedQuery.value = query.value.trim()
  loading.value = true
  error.value = ''
  try {
    const result = await listPurchaseCatalog(appliedQuery.value, next)
    if (ticket === current) { rows.value = result.items; total.value = result.total; page.value = next }
  } catch (caught) {
    if (ticket === current) error.value = caught instanceof Error ? caught.message : '档案读取失败。'
  } finally {
    if (ticket === current) loading.value = false
  }
}
function selectFile(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  selected.value = null
  notice.value = ''
  if (!file) return
  if (!/\.xls$/i.test(file.name) || file.size > 8 * 1024 * 1024) {
    importError.value = '请选择不超过 8 MiB 的 .xls 文件。'
  } else { selected.value = file; importError.value = '' }
}
function closeImport(done?: () => void) {
  if (busy.value) return
  selected.value = null
  importError.value = ''
  if (done) done()
  else importOpen.value = false
}
async function replaceCatalog() {
  if (busy.value || !selected.value) return
  busy.value = true
  importError.value = ''
  notice.value = ''
  try {
    const { imported } = await importPurchaseCatalog(selected.value)
    selected.value = null
    importOpen.value = false
    query.value = ''
    notice.value = `已导入 ${imported.toLocaleString('zh-CN')} 条档案。`
    await load(1)
  } catch (caught) {
    if (caught instanceof LabosError && caught.uncertain) {
      selected.value = null
      importError.value = '导入结果待确认。请关闭窗口并查询档案核对数量，不要重复导入。'
    } else importError.value = caught instanceof Error ? caught.message : '导入失败。'
  } finally { busy.value = false }
}
onMounted(() => {
  void load(1)
  void getMeta().then(meta => { canImport.value = Boolean(meta.capabilities.manageCatalog) }).catch(() => {})
})
onBeforeUnmount(() => { ticket++ })
</script>

<style scoped>
.catalog-search { display: flex; gap: 8px; flex: 1 1 220px; min-width: 0; max-width: 480px; }
.catalog-search .el-button { margin-left: 0; }
.catalog-result { margin: 0 0 8px; }
.catalog-import-note { margin: 0 0 12px; line-height: 1.6; color: var(--labos-muted); }
@media (max-width: 460px) { .catalog-search { flex-basis: 100%; } }
</style>
