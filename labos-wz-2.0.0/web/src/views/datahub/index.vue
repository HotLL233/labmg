<template>
  <section class="labos-workspace datahub-workspace" :aria-busy="busy">
    <ElTabs :model-value="tab" @update:model-value="changeTab">
      <ElTabPane label="物资完整备份" name="materials" />
      <ElTabPane v-if="can('backup.read') && can('materials.read') && can('materials.amount.read')" label="旧物资归档" name="legacy" />
      <ElTabPane label="恢复与升级说明" name="recovery" />
    </ElTabs>
    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <ElAlert v-if="status" :title="status" type="success" :closable="false" show-icon />
    <ElAlert v-if="uncertain" title="恢复结果待确认，数据可能已经写入。所选文件已保留，请联系管理员核对，勿再次恢复。" type="warning" :closable="false" show-icon />

    <section v-if="tab === 'materials'" class="datahub-section">
      <div class="datahub-heading"><h2>物资完整备份</h2><ElButton :icon="Refresh" circle title="刷新备份权限" aria-label="刷新备份权限" :loading="metaLoading" :disabled="busy || uncertain" @click="loadMeta" /></div>
      <p>包含物资档案、申报及验收记录、库存流水与附件，不包含账号密码。</p>
      <p v-if="metaLoading" role="status">正在检查物资备份权限…</p>
      <p v-else-if="metaError" role="alert" class="labos-search-error">{{ metaError }}</p>
      <p v-else-if="!caps.backup && !caps.restore">当前账号没有物资备份或恢复权限。</p>
      <div v-if="caps.backup" class="datahub-actions"><ElButton :icon="Download" type="primary" :loading="busy" :disabled="uncertain" @click="download('materials')">下载物资完整备份</ElButton></div>
      <section v-if="caps.restore" class="datahub-restore">
        <h3>恢复物资备份</h3>
        <p>仅允许空的新业务库。请先创建或恢复同名用户，核对用户映射；不会覆盖已有物资业务。</p>
        <LabosFilePicker label="选择备份 .json" accept=".json,application/json" :file-name="restoreFile?.name" :disabled="busy || uncertain" @change="selectFile($event, 'materials')" />
        <span v-if="restoreScope === 'materials' && restoreFile" class="labos-count">{{ fileSummary }}</span>
        <div class="native-actions">
          <ElButton :disabled="busy || uncertain || !payload || restoreScope !== 'materials'" @click="preflight">预检备份</ElButton>
          <ElButton :icon="Upload" type="danger" plain :disabled="busy || uncertain || !payload || restoreScope !== 'materials'" :loading="busy" @click="restore">恢复到当前库</ElButton>
        </div>
      </section>
    </section>

    <section v-else-if="tab === 'legacy'" class="datahub-section">
      <h2>旧物资归档（只读）</h2><p>这里保留旧 Node 备份的原始历史和附件，不代表已经入库；需要库存时请核对后另走有原因的期初或补录。</p>
      <ElButton :loading="legacyLoading" @click="loadLegacy">刷新归档</ElButton>
      <ElSelect v-model="legacyId" aria-label="选择旧物资归档" placeholder="选择归档" @change="loadLegacyTables"><ElOption v-for="a in legacyArchives" :key="a.id" :value="a.id" :label="`归档 #${a.id} · ${a.createdAt}`" /></ElSelect>
      <ElSelect v-if="legacyId" v-model="legacyTable" aria-label="选择历史表" placeholder="选择历史表" @change="legacyPage = 1; loadLegacyRows()"><ElOption v-for="t in legacyTables" :key="t.name" :value="t.name" :label="`${t.name} · ${t.count} 条`" /></ElSelect>
      <p v-if="legacyTable">共 {{ legacyTotal }} 条历史记录，仅供核对。</p>
      <article v-for="(entry,index) in visibleLegacyRows" :key="String(entry.id ?? index)" class="legacy-row"><pre>{{ JSON.stringify(entry, null, 2) }}</pre><ElButton v-if="legacyTable === 'material_requests' && entry.revision > 0" link @click="router.push({ path: `/materials/original/${entry.id}`, query: { archiveId: String(legacyId), revision: String(entry.revision) } })">查看历史原单</ElButton><ElButton v-if="legacyTable === 'material_request_revisions'" link @click="router.push({ path: `/materials/original/${entry.request_id}`, query: { archiveId: String(legacyId), revision: String(entry.revision) } })">查看此版原单</ElButton><ElButton v-if="legacyTable === 'material_attachments'" link @click="downloadLegacyFile(entry)">下载历史附件</ElButton></article>
      <ElPagination v-if="legacyTotal > 20" :current-page="legacyPage" :page-size="20" :total="legacyTotal" layout="total, prev, next" @current-change="legacyPage = $event; loadLegacyRows()" />
    </section>
    <section v-else class="datahub-section">
      <h2>恢复与升级</h2>
      <dl class="datahub-recovery"><div><dt>新版物资</dt><dd>只允许空的新业务库，并需要同名用户映射。原提交快照、受控修订和库存流水按物资备份恢复。</dd></div><div><dt>设备档案完整灾备</dt><dd>物资备份和通用台账备份都不包含设备阶段历史、校准维修履历和履历证书。停机后备份实际数据目录与部署配置；完整 PostgreSQL 数据目录保留上述记录及证书。</dd></div><div><dt>升级前</dt><dd>在隔离副本验证恢复，核对设备履历及证书。需回退时使用升级前备份及对应版本，不能直接降级已迁移的数据库。</dd></div></dl>
    </section>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, shallowRef, type ShallowRef } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { Download, Refresh, Upload } from '@element-plus/icons-vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { LabosError, request, requestBlob } from '@/api/labos-client'
import { downloadBlob } from '@/api/records'

const user = useUserStore(), router = useRouter()
const tab = ref('materials'), busy = ref(false), uncertain = ref(false), error = ref(''), status = ref('')
const metaLoading = ref(false), metaError = ref(''), caps = ref<Record<string, boolean>>({})
const filters = reactive({ module: '', from: '', to: '' })
const restoreFile = shallowRef<File | null>(null)
const payload: ShallowRef<Record<string, any> | null> = shallowRef(null)
const restoreScope = ref<'general' | 'materials'>('general')
let alive = true, metaTicket = 0, fileTicket = 0
const legacyLoading = ref(false), legacyId = ref<number | null>(null), legacyTable = ref(''), legacyPage = ref(1), legacyTotal = ref(0)
const legacyArchives = ref<Record<string, any>[]>([]), legacyTables = ref<Record<string, any>[]>([]), legacyRows = ref<Record<string, any>[]>([])
let legacyTableTicket = 0, legacyRowTicket = 0
const legacyRowsKey = ref(''), visibleLegacyRows = computed(() => legacyRowsKey.value === `${legacyId.value}:${legacyTable.value}:${legacyPage.value}` ? legacyRows.value : [])
const can = (permission: string) => Boolean(user.info.buttons?.includes('*') || user.info.buttons?.includes(permission))
const modules = computed(() => [['', '全部模块'], ['archives', '资料档案'], ['templates', '电子模板'], ['finance', '收支管理'], ['assets', '设备管理'], ['materials', '旧物资台账'], ['quality', '体系文件'], ['contracts', '委托单位与合同'], ['people', '人员管理']].filter(entry => !entry[0] || can(entry[0] + '.read')))
const { canLeave } = useUnsavedChanges({ dirty: () => Boolean(restoreFile.value), busy, uncertain, onBlocked: message => { error.value = message } })
const fileSummary = computed(() => {
  if (!payload.value || !restoreFile.value) return '正在读取备份…'
  return (restoreFile.value.size / 1024).toFixed(1) + ' KB' + (restoreScope.value === 'general' ? ` · ${payload.value.records.length} 条记录 · ${Array.isArray(payload.value.files) ? payload.value.files.length : 0} 个附件` : ' · 新版物资完整备份')
})
function changeTab(value: unknown) {
  const next = String(value)
  if (next === tab.value || !['materials', 'legacy', 'recovery'].includes(next) || !canLeave()) return
  restoreFile.value = null; payload.value = null; fileTicket++; error.value = ''; status.value = ''; tab.value = next; if (next === 'legacy') void loadLegacy()
}
async function loadMeta() {
  const current = ++metaTicket
  metaLoading.value = true; metaError.value = ''
  try {
    const result = await request<{ capabilities: Record<string, boolean> }>('/api/materials/meta')
    if (alive && current === metaTicket) caps.value = result.capabilities || {}
  } catch (caught) { if (alive && current === metaTicket) { caps.value = {}; metaError.value = message(caught) } }
  finally { if (alive && current === metaTicket) metaLoading.value = false }
}
async function download(kind: 'export' | 'backup' | 'materials') {
  if (busy.value || uncertain.value) return
  if (kind !== 'materials' && filters.from && filters.to && filters.from > filters.to) { error.value = '结束日期不能早于开始日期。'; return }
  busy.value = true; error.value = ''; status.value = ''
  try {
    const path = kind === 'materials' ? '/api/materials/backup' : `/api/${kind}?${new URLSearchParams(filters)}`
    const result = await request<Record<string, any>>(path, { signal: AbortSignal.timeout(120000) })
    downloadBlob(new Blob([JSON.stringify(result, null, 2)], { type: 'application/json' }), kind === 'materials' ? 'labos-物资完整备份.json' : kind === 'export' ? 'labos-导出数据.json' : 'labos-备份文件.json')
    status.value = '备份文件已生成，请保存在独立位置。'
  } catch (caught) { error.value = message(caught) }
  finally { busy.value = false }
}
async function selectFile(event: Event, scope: 'general' | 'materials') {
  const input = event.target as HTMLInputElement, file = input.files?.[0]
  if (!file || busy.value || uncertain.value) return
  if (restoreFile.value && !canLeave()) { input.value = ''; return }
  const current = ++fileTicket
  restoreScope.value = scope; restoreFile.value = file; payload.value = null; error.value = ''; status.value = ''
  try {
    const parsed = JSON.parse(await file.text())
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('备份文件必须是 JSON 对象。')
    if (scope === 'general' && (parsed.type !== 'backup' || !Array.isArray(parsed.records) || parsed.type === 'labos-materials-backup' || parsed.materials !== undefined || parsed.materialsPayload !== undefined)) throw new Error('请选择通用台账备份，新版物资备份请在“物资完整备份”中恢复。')
    if (scope === 'materials' && parsed.type !== 'labos-materials-backup') throw new Error('请选择新版物资完整备份文件。')
    if (alive && current === fileTicket) payload.value = parsed
  } catch (caught) { if (alive && current === fileTicket) error.value = '读取备份失败：' + message(caught) }
}
async function loadLegacy() {
  legacyLoading.value = true; error.value = ''
  try { const result = await request<{items: Record<string, any>[]}>('/api/materials/legacy-archives'); legacyArchives.value = result.items; if (result.items.length && !legacyId.value) { legacyId.value = result.items[0].id; await loadLegacyTables() } }
  catch (caught) { error.value = message(caught) } finally { legacyLoading.value = false }
}
async function loadLegacyTables() {
  const id = legacyId.value, current = ++legacyTableTicket; ++legacyRowTicket; legacyRows.value = []; legacyTotal.value = 0; legacyTables.value = []; legacyTable.value = ''
  if (!id) return
  try { const result = await request<{items: Record<string, any>[]}>(`/api/materials/legacy-archives/${id}/tables`); if (current !== legacyTableTicket || id !== legacyId.value) return; legacyTables.value = result.items; legacyTable.value = 'material_requests'; legacyPage.value = 1; await loadLegacyRows() }
  catch (caught) { if (current === legacyTableTicket) error.value = message(caught) }
}
async function loadLegacyRows() {
  const id = legacyId.value, table = legacyTable.value, page = legacyPage.value, current = ++legacyRowTicket; legacyRows.value = []; legacyTotal.value = 0
  if (!id || !table) return
  try { const result = await request<{items: Record<string, any>[]; total: number}>(`/api/materials/legacy-archives/${id}/tables/${table}?page=${page}&pageSize=20`); if (current !== legacyRowTicket || id !== legacyId.value || table !== legacyTable.value || page !== legacyPage.value) return; legacyRows.value = result.items; legacyRowsKey.value = `${id}:${table}:${page}`; legacyTotal.value = result.total }
  catch (caught) { if (current === legacyRowTicket) error.value = message(caught) }
}
async function downloadLegacyFile(file: Record<string, any>) {
  try { const blob = await requestBlob(`/api/materials/legacy-archives/${legacyId.value}/attachments/${file.id}/download`); downloadBlob(blob, String(file.name || '历史附件')) }
  catch (caught) { error.value = message(caught) }
}
async function preflight() {
  if (!payload.value || busy.value || uncertain.value) return
  busy.value = true; error.value = ''; status.value = ''
  try { const path = restoreScope.value === 'materials' ? '/api/materials/backup/preflight' : '/api/backup/preflight'
    const result = await request<Record<string, any>>(path, { method: 'POST', body: JSON.stringify(payload.value), signal: AbortSignal.timeout(120000) })
    status.value = `预检完成：${result.records ?? result.totalRows ?? 0} 条记录，${result.files ?? 0} 个附件。${(result.warnings || []).join('；')}`
  } catch (caught) { error.value = message(caught) } finally { busy.value = false }
}
async function restore() {
  if (busy.value || uncertain.value || !payload.value || !restoreFile.value) return
  const scope = restoreScope.value, body = payload.value, file = restoreFile.value
  if (scope === 'general' ? !can('backup.restore') : !caps.value.restore) { error.value = '没有恢复权限。'; return }
  try {
    await ElMessageBox.confirm(scope === 'materials'
      ? (body.platformFormat ? `将“${file.name}”恢复到当前目标？目标物资业务必须为空，并需同名用户映射。` : `旧 Node schema-8 将仅保存为只读历史，不会自动计入新库存。确定将“${file.name}”归档到当前空目标？`)
      : `将“${file.name}”中的 ${body.records.length} 条记录追加到当前目标？重复恢复会再次追加。`, '确认恢复备份', { type: 'warning', confirmButtonText: '确认恢复', cancelButtonText: '取消' })
  } catch { return }
  if (busy.value || uncertain.value || payload.value !== body || restoreFile.value !== file) return
  busy.value = true; error.value = ''; status.value = ''
  try {
    const result = await request<{ records?: number; restored?: boolean; ok?: boolean; mode?: string }> (scope === 'materials' ? '/api/materials/restore' : '/api/restore', { method: 'POST', body: JSON.stringify(body), signal: AbortSignal.timeout(120000) })
    if (!result || (scope === 'materials' ? result.restored !== true : result.ok !== true || !Number.isSafeInteger(result.records) || Number(result.records) < 0)) throw new LabosError('恢复响应无法核实，请保留文件并核对数据，勿再次恢复。', 0, { uncertain: true })
    status.value = scope === 'materials' ? (result.mode === 'legacy_archive' ? '旧物资备份已保存为只读归档，库存未自动增加。' : '物资恢复完成，原提交快照、修订和库存流水已恢复。') : `恢复完成，新增 ${result.records ?? 0} 条记录。`
    restoreFile.value = null; payload.value = null
  } catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = message(caught) }
  finally { busy.value = false }
}
function message(caught: unknown) { return caught instanceof Error ? caught.message : '操作失败，请重试。' }
loadMeta()
onBeforeUnmount(() => { alive = false; metaTicket++; fileTicket++ })
</script>

<style scoped>
.datahub-filter .el-form-item{min-width:0}.datahub-workspace :deep(.el-form-item__content),.datahub-workspace :deep(.el-input){min-width:0;max-width:100%}.datahub-workspace :deep(.el-input__wrapper){min-width:0}.datahub-workspace :deep(.el-input__inner){width:100%;min-width:0}
.legacy-row{border-bottom:1px solid var(--el-border-color);padding:12px 0}.legacy-row pre{white-space:pre-wrap;overflow-wrap:anywhere;max-height:30em;overflow:auto}.datahub-workspace{min-width:0;letter-spacing:0}.datahub-workspace>.el-alert{margin:16px 0}.datahub-section{max-width:1040px;padding:8px 0 24px}.datahub-section h2{font-size:22px;margin:8px 0 20px}.datahub-section h3{font-size:18px;margin:0 0 12px}.datahub-section p{line-height:1.8;overflow-wrap:anywhere}.datahub-heading,.datahub-actions{display:flex;align-items:center;gap:12px;flex-wrap:wrap}.datahub-heading{justify-content:space-between}.datahub-filter{display:grid;grid-template-columns:2fr 1fr 1fr;gap:16px}.datahub-filter .el-select{width:100%}.datahub-note{font-size:13px;color:var(--el-text-color-secondary);margin:16px 0 24px}.datahub-restore{padding-top:24px;margin-top:24px;border-top:1px solid var(--el-border-color);display:flex;align-items:flex-start;flex-direction:column;gap:12px}.datahub-restore input{max-width:100%;font-size:14px}.datahub-restore label{font-size:13px}.datahub-restore p{margin:0}.datahub-file-preview{display:flex;gap:8px;flex-direction:column;overflow-wrap:anywhere;max-width:100%;font-size:13px}.datahub-file-preview span{color:var(--el-text-color-secondary)}.datahub-recovery{display:grid;gap:20px;line-height:1.8}.datahub-recovery dt{font-size:14px;font-weight:600}.datahub-recovery dd{margin:4px 0 0;color:var(--el-text-color-secondary)}@media(max-width:767px){.datahub-filter{grid-template-columns:repeat(2,minmax(0,1fr));gap:12px}.datahub-filter .el-form-item:first-child{grid-column:1/-1}.datahub-workspace :deep(.el-input__inner){font-size:16px;min-height:42px}.datahub-workspace :deep(.el-select__wrapper){min-height:44px}.datahub-actions .el-button,.datahub-restore>.el-button{min-height:44px;margin:0}.datahub-actions{align-items:stretch}.datahub-workspace :deep(.el-tabs__item){font-size:13px;padding:0 12px}}
</style>
