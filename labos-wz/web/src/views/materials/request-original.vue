<template>
  <section class="labos-workspace native-original-view" :aria-busy="loading">
    <div class="original-toolbar"><ElButton :icon="ArrowLeft" @click="back">返回申报单</ElButton>
      <div><ElButton :icon="Refresh" circle aria-label="重新读取固定原单" :loading="loading" @click="load" />
        <ElButton v-if="capExport" :icon="Download" :disabled="!data || loading" @click="download">下载 Excel</ElButton>
        <ElButton type="primary" :icon="Printer" :disabled="!data || (!qrUrl && !archived) || loading" @click="print">打印核对单／PDF</ElButton></div></div>
    <ElAlert v-if="archived" title="旧物资只读归档：此历史原单不生成无归属的系统二维码，也不会改变库存。" type="info" :closable="false" />
    <ElAlert v-if="error" :title="error" type="error" :closable="false" />
    <ElAlert v-if="data && data.currentRevision > revision" type="warning" :closable="false" :title="`当前查看固定原单 r${revision}；此单现已修订到 r${data.currentRevision}，本页内容未替换。`">
      <ElButton @click="latest">查看当前修订</ElButton>
    </ElAlert>
    <p v-if="loading" role="status">正在读取固定修订原单…</p>
    <article v-if="data" ref="sheet" class="native-original-sheet">
      <header class="original-heading"><div><h1>物资申报核对单</h1><h2>{{ data.snapshot.no }} · r{{ revision }} · {{ data.snapshot.title }}</h2>
        <p>申报人：{{ data.snapshot.creatorName }} · 提交日期：{{ data.snapshot.submittedAt?.slice(0, 10) }}</p></div>
        <figure v-if="qrUrl"><QrcodeVue :value="qrUrl" :size="112" level="M" render-as="svg" /><figcaption>扫码查看此版原单</figcaption></figure></header>
      <p v-if="data.snapshot.description" class="original-description">{{ data.snapshot.description }}</p>
      <p>第______次到货　到货日期：____________　验收人：____________</p>
      <div class="original-table-wrap"><table><colgroup><col v-for="(width, index) in [4, 20, 5, 7, 12, 12, 12, 5, 8, 15]" :key="index" :style="{ width: width + '%' }" /></colgroup>
        <thead><tr><th v-for="label in ['序号', '物资名称／规格', '单位', '申报量', '申报厂家', '区域／仓库', '用途', '核对', '本次实到', '备注']" :key="label">{{ label }}</th></tr></thead>
        <tbody><tr v-for="(item, index) in data.snapshot.items" :key="item.id"><td>{{ Number(index) + 1 }}</td><td><strong>{{ item.name }}</strong><small>{{ item.spec }}</small></td><td>{{ item.unit }}</td><td>{{ formatScaled(item.qtyM) }}</td><td>{{ item.manufacturer || '未指定' }}</td><td>{{ item.regionName }}<small>{{ item.warehouseName || item.warehouse }}</small></td><td>{{ item.purpose || '—' }}</td><td>□</td><td></td><td></td></tr></tbody>
      </table></div>
      <p>固定申报修订 r{{ revision }} · 共 {{ data.snapshot.items.length }} 项。纸面勾选不会自动入库，仍须按本次实际到货办理验收。</p>
      <p v-if="qrUrl" class="original-url">原单地址：{{ qrUrl }}</p>
    </article>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Printer, Download } from '@element-plus/icons-vue'
import QrcodeVue from 'qrcode.vue'
import { request, formatScaled } from '@/api/labos-client'
import { getMeta } from '@/api/materials'
import { materialId, originalPath, materialDownload, type MaterialRecord } from '@/api/material-workbench'
const route = useRoute(), router = useRouter(), data = ref<MaterialRecord | null>(null), error = ref(''), loading = ref(false)
const sheet = ref<HTMLElement | null>(null), capExport = ref(false), qrUrl = ref(''), revision = computed(() => Number(route.query.revision)), archived = computed(() => (typeof route.query.archiveId === 'string' && route.query.archiveId !== '') || Number.isSafeInteger(data.value?.legacyArchiveId))
function paperPath(excel = false) { const id = materialId(route.params.id), rev = materialId(route.query.revision); return archived.value ? `/api/lab/materials/legacy-archives/${materialId(route.query.archiveId || data.value?.legacyArchiveId)}/requests/${id}/snapshot${excel ? '/export.xlsx' : ''}?revision=${rev}` : originalPath(id, rev, excel) }
let ticket = 0, alive = true
async function load() {
  const current = ++ticket; data.value = null; qrUrl.value = ''; error.value = ''; loading.value = true
  try {
    const id = materialId(route.params.id), rev = materialId(route.query.revision)
    const [result, meta] = await Promise.all([request<MaterialRecord>(paperPath()), getMeta()])
    if (!alive || current !== ticket) return
    if (result.snapshot?.id !== Number(id) || result.revision !== Number(rev) || !Array.isArray(result.snapshot.items)) throw new Error('原单编号或固定修订响应不一致。')
    data.value = result; capExport.value = Boolean(meta.capabilities.export)
    if (archived.value) return
    const url = new URL(location.origin), host = url.hostname.toLowerCase().replace(/\.$/, '')
    if (['0.0.0.0', '[::]', '[::1]'].includes(host) || /^127\./.test(host) || /(^|\.)(localhost|internal|invalid)$/.test(host) || !host.includes('.') && !host.startsWith('[')) {
      error.value = '原单可查看和下载；生成可扫码打印件请使用手机能访问的局域网IP或域名打开本站。'
    } else qrUrl.value = `${url.origin}/#material-original=${id}&revision=${rev}`
  } catch (caught) { if (alive && current === ticket) error.value = caught instanceof Error ? caught.message : '固定原单读取失败。' }
  finally { if (alive && current === ticket) loading.value = false }
}
function back() { router.push(archived.value ? '/datahub' : `/materials/requests/${materialId(route.params.id)}/workbench`) }
function latest() { router.replace({ path: route.path, query: { revision: String(data.value!.currentRevision), ...(archived.value ? { archiveId: String(route.query.archiveId || data.value?.legacyArchiveId) } : {}) } }) }
async function download() { try { await materialDownload(paperPath(true) + (qrUrl.value ? '&viewUrl=' + encodeURIComponent(qrUrl.value) : ''), `申报原单-${route.params.id}-r${revision.value}.xlsx`) } catch (caught) { error.value = caught instanceof Error ? caught.message : '下载失败。' } }
function print() {
  if (!sheet.value || !data.value || (!qrUrl.value && !archived.value)) return
  const popup = window.open('', '_blank', 'width=1200,height=850')
  if (!popup) { error.value = '打印窗口被阻止，请允许本站弹出窗口。'; return }
  popup.opener = null
  popup.document.title = `${data.value.snapshot.no} · r${revision.value}`
  const style = popup.document.createElement('style')
  style.textContent = `@page{size:A4 landscape;margin:10mm}body{font-family:Arial,"Microsoft YaHei",sans-serif;color:#111;font-size:12px;letter-spacing:0}h1{font-size:22px}h2{font-size:16px}.original-heading{display:flex;align-items:start;justify-content:space-between;gap:20px}.original-heading figure{margin:0;text-align:center}.original-heading figcaption{font-size:11px}table{width:100%;border-collapse:collapse;table-layout:fixed}th,td{border:1px solid #555;padding:8px 5px;overflow-wrap:anywhere;vertical-align:top}thead{display:table-header-group}tr{break-inside:avoid}small{display:block}p{white-space:pre-wrap;overflow-wrap:anywhere}.original-url{font-size:10px}button{padding:10px 16px;margin-bottom:16px}@media print{button{display:none}}`
  popup.document.head.append(style)
  const button = popup.document.createElement('button'); button.textContent = '系统打印／保存PDF'; button.onclick = () => popup.print()
  popup.document.body.append(button, sheet.value.cloneNode(true))
}
watch(() => route.fullPath, load, { immediate: true })
onBeforeUnmount(() => { alive = false; ticket++ })
</script>

<style scoped>
.original-toolbar{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;margin-bottom:20px}.original-toolbar>div{display:flex;gap:8px;flex-wrap:wrap}.native-original-sheet{background:var(--el-bg-color);padding:20px 0;font-size:14px;letter-spacing:0}.original-heading{display:flex;justify-content:space-between;gap:20px}.original-heading>div{min-width:0}.original-heading h1{font-size:22px;margin:0 0 12px}.original-heading h2{font-size:18px;overflow-wrap:anywhere}.original-heading figure{margin:0;text-align:center;flex:none}.original-heading figcaption{font-size:12px}.original-description{white-space:pre-wrap}.original-table-wrap{overflow:auto}table{border-collapse:collapse;width:100%;min-width:900px;table-layout:fixed}th,td{border:1px solid var(--el-border-color);padding:10px 8px;vertical-align:top;overflow-wrap:anywhere}th{background:var(--el-fill-color-light)}small{display:block}.original-url{font-size:12px;overflow-wrap:anywhere}.native-original-view :deep(.el-alert){margin:12px 0}@media(max-width:767px){.original-heading{flex-wrap:wrap}.original-toolbar>div{width:100%}.original-toolbar :deep(.el-button){min-height:44px}}
</style>
