<template>
  <section class="labos-workspace datahub-workspace" :aria-busy="busy">
    <ElButton v-if="can('permissions.read')" :icon="ArrowLeft" @click="router.push('/management')">返回管理</ElButton>
    <ElTabs :model-value="tab" @update:model-value="changeTab">
      <ElTabPane label="通用台账与系统" name="general" />
      <ElTabPane label="物资完整备份" name="materials" />
      <ElTabPane label="恢复与升级说明" name="recovery" />
    </ElTabs>
    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <ElAlert v-if="status" :title="status" type="success" :closable="false" show-icon />
    <ElAlert v-if="uncertain" title="恢复结果待确认，数据可能已经写入。所选文件已保留，请联系管理员核对，勿再次恢复。" type="warning" :closable="false" show-icon />

    <section v-if="tab === 'general'" class="datahub-section">
      <h2>通用台账与系统</h2>
      <ElForm label-position="top" class="datahub-filter" @submit.prevent>
        <ElFormItem label="选择模块"><ElSelect v-model="filters.module" :disabled="busy || uncertain"><ElOption v-for="entry in modules" :key="entry[0]" :value="entry[0]" :label="entry[1]" /></ElSelect></ElFormItem>
        <ElFormItem label="开始日期"><ElInput v-model="filters.from" type="date" :disabled="busy || uncertain" /></ElFormItem>
        <ElFormItem label="结束日期"><ElInput v-model="filters.to" type="date" :disabled="busy || uncertain" /></ElFormItem>
      </ElForm>
      <div class="datahub-actions">
        <ElButton v-if="can('export.read')" :icon="Download" type="primary" :loading="busy" :disabled="uncertain" @click="download('export')">导出筛选数据</ElButton>
        <ElButton v-if="can('backup.read')" :icon="Download" :loading="busy" :disabled="uncertain" @click="download('backup')">备份通用台账</ElButton>
      </div>
      <p class="datahub-note">此备份不含新版物资业务。账号、角色及审计仅在无筛选且有相应权限时包含。旧物资只恢复为历史记录，不计入库存。</p>
      <section v-if="can('backup.restore')" class="datahub-restore">
        <h3>恢复通用台账</h3>
        <p>恢复会追加记录与附件，不覆盖原有记录。</p>
        <label for="general-restore-file">通用台账备份文件</label>
        <input id="general-restore-file" type="file" accept=".json,application/json" :disabled="busy || uncertain" @change="selectFile($event, 'general')" />
        <div v-if="restoreScope === 'general' && restoreFile" class="datahub-file-preview"><strong>{{ restoreFile.name }}</strong><span>{{ fileSummary }}</span></div>
        <ElButton :icon="Upload" type="danger" plain :disabled="busy || uncertain || !payload || restoreScope !== 'general'" :loading="busy" @click="restore">确认追加恢复</ElButton>
      </section>
    </section>

    <section v-else-if="tab === 'materials'" class="datahub-section">
      <div class="datahub-heading"><h2>新版物资完整备份</h2><ElButton :icon="Refresh" circle title="刷新备份权限" aria-label="刷新备份权限" :loading="metaLoading" :disabled="busy || uncertain" @click="loadMeta" /></div>
      <p>包含分类、区域、主档、全部申报版本、验收事件、库存流水、附件及用户映射，不包含用户密码。完整备份和恢复均需金额读取权限。</p>
      <p v-if="metaLoading" role="status">正在检查物资备份权限…</p>
      <p v-else-if="metaError" role="alert" class="labos-search-error">{{ metaError }}</p>
      <p v-else-if="!caps.backup && !caps.restore">当前账号没有物资备份或恢复权限。</p>
      <div v-if="caps.backup" class="datahub-actions"><ElButton :icon="Download" type="primary" :loading="busy" :disabled="uncertain" @click="download('materials')">下载物资完整备份</ElButton></div>
      <section v-if="caps.restore" class="datahub-restore">
        <h3>恢复物资备份</h3>
        <p>仅允许空的新业务库。请先创建或恢复同名用户，核对用户映射；不会覆盖已有物资业务。</p>
        <label for="material-restore-file">物资完整备份文件</label>
        <input id="material-restore-file" type="file" accept=".json,application/json" :disabled="busy || uncertain" @change="selectFile($event, 'materials')" />
        <div v-if="restoreScope === 'materials' && restoreFile" class="datahub-file-preview"><strong>{{ restoreFile.name }}</strong><span>{{ fileSummary }}</span></div>
        <ElButton :icon="Upload" type="danger" plain :disabled="busy || uncertain || !payload || restoreScope !== 'materials'" :loading="busy" @click="restore">确认在当前目标恢复</ElButton>
      </section>
    </section>

    <section v-else class="datahub-section">
      <h2>恢复与升级</h2>
      <dl class="datahub-recovery"><div><dt>通用台账</dt><dd>按备份追加恢复，旧物资记录不会生成库存。</dd></div><div><dt>新版物资</dt><dd>只允许空的新业务库，并需要同名用户映射。原提交快照、受控修订和库存流水按物资备份恢复。</dd></div><div><dt>升级前</dt><dd>停止服务，保存部署配置及整个运行目录或数据卷，在独立副本上测试升级。</dd></div><div><dt>完整灾备</dt><dd>两类 JSON 只用于业务备份，完整灾备还须保存数据库与附件目录。</dd></div></dl>
    </section>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, shallowRef, type ShallowRef } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { ArrowLeft, Download, Refresh, Upload } from '@element-plus/icons-vue'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { LabosError, request } from '@/api/labos-client'
import { downloadBlob } from '@/api/records'

const user = useUserStore(), router = useRouter()
const tab = ref('general'), busy = ref(false), uncertain = ref(false), error = ref(''), status = ref('')
const metaLoading = ref(false), metaError = ref(''), caps = ref<Record<string, boolean>>({})
const filters = reactive({ module: '', from: '', to: '' })
const restoreFile = shallowRef<File | null>(null)
const payload: ShallowRef<Record<string, any> | null> = shallowRef(null)
const restoreScope = ref<'general' | 'materials'>('general')
let alive = true, metaTicket = 0, fileTicket = 0
const can = (permission: string) => Boolean(user.info.buttons?.includes('*') || user.info.buttons?.includes(permission))
const modules = computed(() => [['', '全部模块'], ['archives', '资料档案'], ['templates', '电子模板'], ['finance', '收支管理'], ['assets', '设备管理'], ['materials', '旧物资台账'], ['quality', '体系文件'], ['contracts', '委托单位与合同'], ['people', '人员管理']].filter(entry => !entry[0] || can(entry[0] + '.read')))
const { canLeave } = useUnsavedChanges({ dirty: () => Boolean(restoreFile.value), busy, uncertain, onBlocked: message => { error.value = message } })
const fileSummary = computed(() => {
  if (!payload.value || !restoreFile.value) return '正在读取备份…'
  return (restoreFile.value.size / 1024).toFixed(1) + ' KB' + (restoreScope.value === 'general' ? ` · ${payload.value.records.length} 条记录 · ${Array.isArray(payload.value.files) ? payload.value.files.length : 0} 个附件` : ' · 新版物资完整备份')
})
function changeTab(value: unknown) {
  const next = String(value)
  if (next === tab.value || !['general', 'materials', 'recovery'].includes(next) || !canLeave()) return
  restoreFile.value = null; payload.value = null; fileTicket++; error.value = ''; status.value = ''; tab.value = next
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
async function restore() {
  if (busy.value || uncertain.value || !payload.value || !restoreFile.value) return
  const scope = restoreScope.value, body = payload.value, file = restoreFile.value
  if (scope === 'general' ? !can('backup.restore') : !caps.value.restore) { error.value = '没有恢复权限。'; return }
  try {
    await ElMessageBox.confirm(scope === 'materials'
      ? `将“${file.name}”恢复到当前目标？目标物资业务必须为空，并需同名用户映射。`
      : `将“${file.name}”中的 ${body.records.length} 条记录追加到当前目标？重复恢复会再次追加。`, '确认恢复备份', { type: 'warning', confirmButtonText: '确认恢复', cancelButtonText: '取消' })
  } catch { return }
  if (busy.value || uncertain.value || payload.value !== body || restoreFile.value !== file) return
  busy.value = true; error.value = ''; status.value = ''
  try {
    const result = await request<{ records?: number; restored?: boolean; ok?: boolean }> (scope === 'materials' ? '/api/materials/restore' : '/api/restore', { method: 'POST', body: JSON.stringify(body), signal: AbortSignal.timeout(120000) })
    if (!result || (scope === 'materials' ? result.restored !== true : result.ok !== true || !Number.isSafeInteger(result.records) || Number(result.records) < 0)) throw new LabosError('恢复响应无法核实，请保留文件并核对数据，勿再次恢复。', 0, { uncertain: true })
    status.value = scope === 'materials' ? '物资恢复完成，原提交快照、修订和库存流水已恢复。' : `恢复完成，新增 ${result.records ?? 0} 条记录。`
    restoreFile.value = null; payload.value = null
    document.querySelectorAll<HTMLInputElement>('.datahub-restore input[type="file"]').forEach(input => { input.value = '' })
  } catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = message(caught) }
  finally { busy.value = false }
}
function message(caught: unknown) { return caught instanceof Error ? caught.message : '操作失败，请重试。' }
loadMeta()
onBeforeUnmount(() => { alive = false; metaTicket++; fileTicket++ })
</script>

<style scoped>
.datahub-filter .el-form-item{min-width:0}.datahub-workspace :deep(.el-form-item__content),.datahub-workspace :deep(.el-input){min-width:0;max-width:100%}.datahub-workspace :deep(.el-input__wrapper){min-width:0}.datahub-workspace :deep(.el-input__inner){width:100%;min-width:0}
.datahub-workspace{min-width:0;letter-spacing:0}.datahub-workspace>.el-alert{margin:16px 0}.datahub-section{max-width:1040px;padding:8px 0 24px}.datahub-section h2{font-size:22px;margin:8px 0 20px}.datahub-section h3{font-size:18px;margin:0 0 12px}.datahub-section p{line-height:1.8;overflow-wrap:anywhere}.datahub-heading,.datahub-actions{display:flex;align-items:center;gap:12px;flex-wrap:wrap}.datahub-heading{justify-content:space-between}.datahub-filter{display:grid;grid-template-columns:2fr 1fr 1fr;gap:16px}.datahub-filter .el-select{width:100%}.datahub-note{font-size:13px;color:var(--el-text-color-secondary);margin:16px 0 24px}.datahub-restore{padding-top:24px;margin-top:24px;border-top:1px solid var(--el-border-color);display:flex;align-items:flex-start;flex-direction:column;gap:12px}.datahub-restore input{max-width:100%;font-size:14px}.datahub-restore label{font-size:13px}.datahub-restore p{margin:0}.datahub-file-preview{display:flex;gap:8px;flex-direction:column;overflow-wrap:anywhere;max-width:100%;font-size:13px}.datahub-file-preview span{color:var(--el-text-color-secondary)}.datahub-recovery{display:grid;gap:20px;line-height:1.8}.datahub-recovery dt{font-size:14px;font-weight:600}.datahub-recovery dd{margin:4px 0 0;color:var(--el-text-color-secondary)}@media(max-width:767px){.datahub-filter{grid-template-columns:repeat(2,minmax(0,1fr));gap:12px}.datahub-filter .el-form-item:first-child{grid-column:1/-1}.datahub-workspace :deep(.el-input__inner){font-size:16px;min-height:42px}.datahub-workspace :deep(.el-select__wrapper){min-height:44px}.datahub-actions .el-button,.datahub-restore>.el-button{min-height:44px;margin:0}.datahub-actions{align-items:stretch}.datahub-workspace :deep(.el-tabs__item){font-size:13px;padding:0 12px}}
</style>
