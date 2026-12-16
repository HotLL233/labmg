<template>
  <section class="labos-workspace paper-view" :aria-busy="loading">
    <div class="paper-bar">
      <ElButton :icon="ArrowLeft" @click="router.push(`/materials/${kind === 'acceptance' ? 'acceptance' : 'requests'}/${id}/workbench`)">{{ kind === 'acceptance' ? '返回验收' : '返回申报单' }}</ElButton>
      <div class="paper-actions">
        <ElButton v-if="canExport" :icon="Download" :disabled="!paper || loading" :loading="downloading" @click="download">导出 Excel</ElButton>
        <ElButton type="primary" :icon="Printer" :disabled="!paper || loading" @click="print">打印／保存 PDF</ElButton>
      </div>
    </div>
    <nav class="paper-bar paper-types" aria-label="单据种类">
      <div class="paper-actions">
        <ElButton v-for="option in paperKinds" :key="option.value" :type="option.value === kind ? 'primary' : 'default'" :aria-pressed="option.value === kind" @click="selectKind(option.value)">{{ option.label }}</ElButton>
      </div>
      <ElSelect v-if="kind === 'acceptance' && paper" :model-value="paper.source" aria-label="验收单视图" @change="selectSource">
        <ElOption label="申报单验收汇总" value="summary" />
        <ElOption label="待填版" value="blank" />
        <ElOption v-for="option in paper.options" :key="option.key" :label="option.label" :value="option.key" />
      </ElSelect>
    </nav>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <p v-if="loading" role="status">正在读取单据…</p>
    <article v-if="paper" ref="sheet" class="paper-sheet">
      <header class="paper-heading"><h1>{{ paper.title }}</h1><p v-for="fact in paper.facts" :key="fact">{{ fact }}</p></header>
      <div class="paper-table" tabindex="0" aria-label="单据明细"><table>
        <colgroup><col v-for="(width, index) in paper.widths" :key="index" :style="{width: `${width / totalWidth * 100}%`}" /></colgroup>
        <thead><tr><th v-for="column in paper.columns" :key="column" scope="col">{{ column }}</th></tr></thead>
        <tbody><tr v-for="(row, index) in paper.rows" :key="index"><td v-for="(value, column) in row" :key="column">{{ value }}</td></tr></tbody>
      </table></div>
      <div v-if="paper.signatures.length" class="paper-signatures"><p v-for="signature in paper.signatures" :key="signature">{{ signature }}</p></div>
    </article>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Download, Printer } from '@element-plus/icons-vue'
import { getMeta } from '@/api/materials'
import { request } from '@/api/labos-client'
import { materialDownload, materialId, paperKinds, paperPath, printMaterialSheet, type PaperKind } from '@/api/material-workbench'

type Paper = { title: string; no: string; revision: number; source: string; options: {key: string; label: string}[]; facts: string[]; columns: string[]; widths: number[]; rows: (string | number)[][]; signatures: string[]; landscape: boolean }
const route = useRoute(), router = useRouter()
const id = computed(() => String(route.params.id)), revision = computed(() => String(route.query.revision))
const kind = computed(() => paperKinds.find(option => option.value === route.query.kind)?.value)
const paper = ref<Paper | null>(null), sheet = ref<HTMLElement | null>(null), canExport = ref(false)
const error = ref(''), loading = ref(false), downloading = ref(false)
const totalWidth = computed(() => paper.value?.widths.reduce((sum, width) => sum + width, 0) || 1)
let ticket = 0
async function load() {
  const current = ++ticket; paper.value = null; error.value = ''; loading.value = true
  try {
    if (!kind.value) throw new Error('单据类型无效。')
    const source = typeof route.query.source === 'string' ? route.query.source : kind.value === 'acceptance' ? 'summary' : 'blank'
    const [result, meta] = await Promise.all([request<Paper>(paperPath(id.value, revision.value, kind.value, source)), getMeta()])
    if (ticket !== current) return
    if (!result.title || !Array.isArray(result.rows) || result.columns?.length !== result.widths?.length) throw new Error('单据数据不完整。')
    paper.value = result; canExport.value = Boolean(meta.capabilities.export)
  } catch (caught) { if (ticket === current) error.value = caught instanceof Error ? caught.message : '读取单据失败。' }
  finally { if (ticket === current) loading.value = false }
}
function selectKind(next: PaperKind) { void router.replace({ path: route.path, query: { revision: revision.value, kind: next } }) }
function selectSource(source: string) { void router.replace({ query: { revision: revision.value, kind: 'acceptance', source } }) }
async function download() {
  if (!paper.value || !kind.value || downloading.value) return
  const data = paper.value; error.value = ''; downloading.value = true
  const safeTitle = data.title.replace(/[\\/:*?"<>|]/g, '-')
  try { await materialDownload(paperPath(id.value, revision.value, kind.value, data.source, true), `${safeTitle}-${data.no}-r${data.revision}.xlsx`) }
  catch (caught) { error.value = caught instanceof Error ? caught.message : '下载失败。' }
  finally { downloading.value = false }
}
function print() {
  if (!paper.value || !sheet.value) return
  try {
    printMaterialSheet(sheet.value, `${paper.value.title} · ${paper.value.no}`, `@page{size:A4 ${paper.value.landscape ? 'landscape' : 'portrait'};margin:12mm}body{color:#111;font:12px Arial,"Microsoft YaHei",sans-serif}h1{font-size:22px;margin:8px 0 16px}p{white-space:pre-wrap;overflow-wrap:anywhere}.paper-heading,.paper-signatures{break-inside:avoid}.paper-signatures{margin-top:22px}table{width:100%;table-layout:fixed;border-collapse:collapse}thead{display:table-header-group}tr{break-inside:avoid}th,td{border:1px solid #666;padding:7px 5px;vertical-align:top;white-space:pre-wrap;overflow-wrap:anywhere}th{background:#eee;text-align:left}button{padding:8px 14px;margin-bottom:14px}@media print{button{display:none}}`)
  } catch (caught) { error.value = caught instanceof Error ? caught.message : '无法打开打印窗口。' }
}
watch(() => route.fullPath, load, { immediate: true })
onBeforeUnmount(() => { ticket++ })
</script>

<style scoped>
.paper-bar, .paper-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.paper-bar { justify-content: space-between; margin-bottom: 14px; }
.paper-actions :deep(.el-button) { margin-left: 0; }
.paper-types { border-bottom: 1px solid var(--el-border-color-light); padding-bottom: 12px; }
.paper-types :deep(.el-select) { width: min(100%, 250px); }
.paper-heading { border-left: 3px solid var(--el-color-primary); padding-left: 14px; margin: 18px 0; }
.paper-heading h1 { margin: 0 0 10px; font-size: 24px; }
.paper-heading p, .paper-signatures p { margin: 6px 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.paper-table { overflow: auto; }
table { width: 100%; min-width: 560px; table-layout: fixed; border-collapse: collapse; }
th, td { text-align: left; vertical-align: top; white-space: pre-wrap; overflow-wrap: anywhere; border: 1px solid var(--el-border-color); padding: 8px; }
th { background: var(--el-fill-color-light); }
.paper-signatures { display: flex; flex-wrap: wrap; gap: 10px 28px; margin-top: 22px; }
@media (max-width: 767px) { .paper-bar :deep(.el-button) { min-height: 44px; } }
</style>
