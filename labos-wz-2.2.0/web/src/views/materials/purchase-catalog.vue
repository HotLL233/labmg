<template>
  <section class="labos-workspace" :aria-busy="busy || loading">
    <div class="native-toolbar catalog-toolbar">
      <div class="catalog-left">
        <ElForm class="catalog-search" @submit.prevent="load(1)">
          <ElInput v-model="query" clearable maxlength="200" placeholder="搜索编码、名称、规格或大类" aria-label="查询档案" />
          <ElButton :icon="Search" type="primary" native-type="submit" :loading="loading" :disabled="busy">查询</ElButton>
        </ElForm>
        <span v-if="!loading" class="labos-count" role="status">共 {{ total.toLocaleString('zh-CN') }} 条参考档案</span>
      </div>
      <ElButton v-if="canImport" :icon="Upload" type="primary" @click="importOpen = true">导入档案</ElButton>
    </div>
    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <p v-if="notice" role="status">{{ notice }}</p>
    <div class="labos-table">
      <ArtTable :loading="loading" :data="rows" :columns="columns" row-key="code" empty-text="暂无公司存货档案" empty-height="auto" :show-table-header="false" :border="true" column-settings-key="material-purchase-catalog">
        <template #purchasable="{ row }">{{ row.purchasable ? '可采购' : '不可采购' }}</template>
      </ArtTable>
    </div>
    <ElPagination v-if="total > 30" :current-page="page" :page-size="30" :total="total" :disabled="busy" layout="prev, pager, next" :pager-count="5" @current-change="load" />
    <ElDialog v-model="importOpen" title="导入公司存货档案" width="min(560px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeImport">
      <p class="catalog-import-note">支持公司存货档案 .xls / .xlsx。默认 50 MiB 常规模式，超过 50 MiB 自动切换大文件流式模式（最大 200 MiB）。导入不会增加或改动物资库存。</p>
      <div class="catalog-import-mode">
        <span class="catalog-import-mode-label">导入方式：</span>
        <ElRadioGroup v-model="importMode" :disabled="busy">
          <ElRadio value="update">更新（按编码新增或更新，保留已有）</ElRadio>
          <ElRadio value="replace">覆盖（清空旧档案后导入）</ElRadio>
        </ElRadioGroup>
      </div>
      <LabosFilePicker label="选择公司档案 .xls / .xlsx" accept=".xls,.xlsx" :file-name="selected?.name" :disabled="busy" @change="selectFile" />
      <p v-if="largeFileHint" class="catalog-import-large" role="status">{{ largeFileHint }}</p>
      <p v-if="importError" class="labos-error" role="alert">{{ importError }}</p>
      <template #footer><ElButton :disabled="busy" @click="closeImport()">取消</ElButton><ElButton :icon="Upload" type="primary" :loading="busy" :disabled="!selected" @click="replaceCatalog">确认导入档案</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { Search, Upload } from '@element-plus/icons-vue'
import { importPurchaseCatalog, listPurchaseCatalog, type PurchaseImportMode, type PurchaseItem } from '@/api/purchase-catalog'
import { getMeta } from '@/api/materials'
import { LabosError } from '@/api/labos-client'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'

const NORMAL_MAX_BYTES = 50 * 1024 * 1024
const HARD_MAX_BYTES = 200 * 1024 * 1024
const query = ref(''), appliedQuery = ref(''), page = ref(1), total = ref(0), rows = shallowRef<PurchaseItem[]>([])
const loading = ref(false), busy = ref(false), canImport = ref(false), importOpen = ref(false), importMode = ref<PurchaseImportMode>('update')
const selected = shallowRef<File | null>(null), error = ref(''), importError = ref(''), notice = ref('')
const largeFileHint = computed(() => {
  if (!selected.value || selected.value.size <= NORMAL_MAX_BYTES) return ''
  const mib = (selected.value.size / (1024 * 1024)).toFixed(1)
  return `文件大小约 ${mib} MiB（超过 50 MiB），确认导入后将自动切换大文件流式模式。`
})
useUnsavedChanges({ dirty: computed(() => Boolean(selected.value)), busy, uncertain: false })
let ticket = 0
let listCtrl: AbortController | undefined
const columns = [
  { prop: 'code', label: '公司存货编码', minWidth: 150 },
  { prop: 'name', label: '存货名称', minWidth: 210, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格型号', minWidth: 160, formatter: (row: PurchaseItem) => row.spec || '—' },
  { prop: 'unit', label: '单位', minWidth: 90, align: 'center' as const },
  { prop: 'categoryName', label: '公司存货大类', minWidth: 140 },
  { prop: 'purchasable', label: '采购属性', minWidth: 110, align: 'center' as const, useSlot: true }
]
async function load(next: number) {
  const current = ++ticket
  listCtrl?.abort()
  const ctrl = new AbortController()
  listCtrl = ctrl
  if (next === 1) appliedQuery.value = query.value.trim()
  loading.value = true
  error.value = ''
  try {
    const result = await listPurchaseCatalog(appliedQuery.value, next, ctrl.signal)
    if (ticket === current) { rows.value = result.items; total.value = result.total; page.value = next }
  } catch (caught) {
    if (ticket === current && !ctrl.signal.aborted) error.value = caught instanceof Error ? caught.message : '档案读取失败。'
  } finally {
    if (listCtrl === ctrl) listCtrl = undefined
    if (ticket === current) loading.value = false
  }
}
function selectFile(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  selected.value = null
  notice.value = ''
  if (!file) return
  if (!/\.(xls|xlsx)$/i.test(file.name) || file.size > HARD_MAX_BYTES) {
    importError.value = '请选择不超过 200 MiB 的 .xls 或 .xlsx 文件。'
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
  if (importMode.value === 'replace' && total.value > 0) {
    const ok = window.confirm(`覆盖模式将清空现有 ${total.value.toLocaleString('zh-CN')} 条参考档案后重新导入，是否继续？`)
    if (!ok) return
  }
  busy.value = true
  importError.value = ''
  notice.value = ''
  try {
    const mode = importMode.value
    const result = await importPurchaseCatalog(selected.value, mode)
    selected.value = null
    importOpen.value = false
    query.value = ''
    const modeText = result.mode === 'update' ? '已更新导入' : '已覆盖导入'
    const streamText = result.streaming ? '（大文件流式模式）' : ''
    notice.value = `${modeText} ${result.imported.toLocaleString('zh-CN')} 条，当前共 ${result.total.toLocaleString('zh-CN')} 条参考档案${streamText}。`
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
onBeforeUnmount(() => { ticket++; listCtrl?.abort() })
</script>

<style scoped>
.catalog-left { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; flex: 1 1 260px; min-width: 0; }
.catalog-search { display: flex; gap: 8px; flex: 1 1 240px; min-width: 0; max-width: 440px; }
.catalog-search :deep(.el-input__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  box-shadow: 0 0 0 1px transparent inset;
  padding-inline: 14px;
}
.catalog-search :deep(.el-input__wrapper:hover) { background: #e9eef6; }
.catalog-search :deep(.el-input__wrapper.is-focus) {
  background: #fff;
  box-shadow: 0 0 0 1.5px var(--labos-primary) inset, 0 1px 4px rgba(60, 64, 67, 0.14);
}
.catalog-search .el-button { margin-left: 0; }
.catalog-import-note { margin: 0 0 12px; line-height: 1.6; color: var(--labos-muted); }
.catalog-import-mode { margin: 0 0 12px; display: flex; flex-direction: column; gap: 6px; }
.catalog-import-mode-label { font-size: 13px; color: var(--labos-text, inherit); }
.catalog-import-large { margin: 8px 0 0; font-size: 13px; color: var(--el-color-warning, #e37400); }
@media (max-width: 460px) { .catalog-search { flex-basis: 100%; } }
</style>
