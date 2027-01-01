<template>
  <section class="asset-history" aria-labelledby="asset-history-heading" :aria-busy="loading || busy">
    <div class="asset-history-head">
      <h3 id="asset-history-heading">{{ forcedKind ? `${kinds[forcedKind]}履历` : '设备履历' }}</h3>
      <ElButton v-if="writableKinds.length && (!forcedKind || writableKinds.includes(forcedKind))" type="primary" :icon="Plus" :disabled="locked || busy || uncertain" @click="openForm()">
        {{ forcedKind === 'maintenance' ? '登记维护记录' : forcedKind === 'repair' ? '登记维修履历' : forcedKind === 'calibration' ? '登记校准履历' : '新增履历' }}
      </ElButton>
    </div>
    <div v-if="!forcedKind" class="asset-history-head asset-history-controls">
      <ElRadioGroup v-model="filter" aria-label="履历类型筛选" :disabled="busy || uncertain || Boolean(chosenFile)" @change="load(1)">
        <ElRadioButton label="全部" value="all" />
        <ElRadioButton v-for="kind in readableKinds" :key="kind" :label="kinds[kind]" :value="kind" />
      </ElRadioGroup>
      <ElButton circle :icon="Refresh" aria-label="刷新履历" title="刷新履历" :loading="loading" :disabled="busy || uncertain || Boolean(chosenFile)" @click="load()" />
    </div>
    <p v-if="error" class="labos-search-error" role="alert">{{ error }}</p>
    <p v-if="notice" class="asset-notice" role="status">{{ notice }}</p>
    <p v-if="loading" role="status">正在读取设备履历…</p>
    <p v-else-if="!items.length && !error" class="asset-empty">{{ readableKinds.length ? '暂无此类履历' : '当前账号没有校准或维修履历的查看权限' }}</p>
    <div v-if="uncertain" class="asset-verify" role="alert">
      <p>提交结果待确认。请核对最新履历或附件，勿重复提交。</p>
      <ElButton :icon="Refresh" :loading="loading" @click="verify">核对最新履历</ElButton>
      <ElButton v-if="verified" @click="acknowledge">已核对，结束本次操作</ElButton>
    </div>
    <ElCollapse v-if="items.length" v-model="expanded" class="asset-timeline">
      <ElCollapseItem v-for="item in items" :key="item.id" :name="item.id">
        <template #title>
          <span class="asset-entry-summary">
            <time :datetime="item.occurred_on">{{ item.occurred_on }}</time>
            <strong>{{ kinds[item.kind] }}</strong>
            <span>{{ outcomes[item.outcome] }}</span>
            <span v-if="item.is_current && !item.ended_at" class="asset-current">当前校准</span>
            <span v-if="item.ended_at" class="asset-muted">{{ item.replaced_by ? '已更正' : '已作废' }}</span>
            <span v-if="item.kind === 'calibration'" class="asset-muted">{{ item.files.length ? `${activeFiles(item).length} 份证书` : '证书待补' }}</span>
          </span>
        </template>
        <dl class="asset-entry-fields">
          <div v-for="[label, value] in details(item)" :key="label"><dt>{{ label }}</dt><dd>{{ value || '—' }}</dd></div>
        </dl>
        <p v-if="item.ended_at" class="asset-audit">{{ item.ended_actor }} · {{ item.ended_at }} · {{ item.end_reason }}<template v-if="item.replaced_by">（替代履历 #{{ item.replaced_by }}）</template></p>
        <ul v-if="item.files.length" class="asset-files">
          <li v-for="file in item.files" :key="file.id">
            <div><strong>{{ file.original_name }}</strong><small>{{ Math.ceil(file.size / 1024) }} KB · {{ file.created_at }}<template v-if="isReplaced(item, file.id)"> · 已替换</template></small></div>
            <ElButton link :icon="Download" :aria-label="`下载${file.original_name}`" @click="download(item.id, file)">下载</ElButton>
            <ElButton v-if="!item.ended_at && writableKinds.includes(item.kind) && !isReplaced(item, file.id)" link :icon="Refresh" :aria-label="`替换${file.original_name}`" :disabled="locked || busy || uncertain" @click="selectUpload(item, file.id)">替换</ElButton>
          </li>
        </ul>
        <div v-if="!item.ended_at && writableKinds.includes(item.kind)" class="asset-history-controls">
          <div v-if="uploadTarget?.id === item.id" class="asset-upload">
            <LabosFilePicker :label="replacementFile ? '选择替换文件' : '选择附件'" :file-name="chosenFile?.name" :disabled="locked || busy || uncertain" accept=".pdf,.jpeg,.jpg,.png" @change="chooseFile" />
            <ElButton type="primary" :icon="Upload" :loading="busy" :disabled="!chosenFile || locked || uncertain" @click="upload">{{ replacementFile ? '提交替换' : '上传' }}</ElButton>
            <ElButton :disabled="busy || uncertain" @click="cancelUpload">取消</ElButton>
          </div>
          <template v-else>
            <ElButton plain :icon="Upload" :disabled="locked || busy || uncertain" @click="selectUpload(item)">{{ item.kind === 'calibration' ? '上传证书' : '上传附件' }}</ElButton>
            <LabosRowMenu :disabled="locked || busy || uncertain">
              <ElDropdownItem @click="openForm(item)">更正履历</ElDropdownItem>
              <ElDropdownItem @click="openForm(item, true)">作废履历</ElDropdownItem>
            </LabosRowMenu>
          </template>
        </div>
      </ElCollapseItem>
    </ElCollapse>
    <ElPagination v-if="total > pageSize" :current-page="page" :page-size="pageSize" :total="total" :disabled="loading || busy || uncertain || Boolean(chosenFile)" layout="prev, pager, next" :pager-count="5" @current-change="changePage" />

    <ElDialog v-if="form" :model-value="true" :title="formTitle" class="labos-fit-dialog" width="min(640px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :close-on-press-escape="!busy && !uncertain" :before-close="closeForm" :show-close="!busy && !uncertain">
      <ElForm :id="formId" label-position="top" :disabled="busy || uncertain" @submit.prevent="save">
        <ElFormItem v-if="!original && writableKinds.length > 1" label="类型"><ElRadioGroup v-model="form.kind" aria-label="履历类型" @change="form.outcome = ''"><ElRadioButton v-for="kind in writableKinds" :key="kind" :label="kinds[kind]" :value="kind" /></ElRadioGroup></ElFormItem>
        <div v-if="!voiding" class="asset-form-grid">
          <ElFormItem :label="form.kind === 'calibration' ? '实际校准日期' : form.kind === 'maintenance' ? '实际维护日期' : '实际维修日期'" required><ElInput v-model="form.occurred_on" type="date" :max="today" required /></ElFormItem>
          <ElFormItem :label="form.kind === 'calibration' ? '校准机构' : form.kind === 'maintenance' ? '维护单位/人员' : '维修单位'" :required="form.kind === 'calibration'"><ElInput v-model="form.organization" maxlength="200" :required="form.kind === 'calibration'" /></ElFormItem>
          <ElFormItem :label="form.kind === 'calibration' ? '校准结论' : form.kind === 'maintenance' ? '维护结果' : '维修结果'" required><ElSelect v-model="form.outcome" placeholder="请选择" :aria-label="form.kind === 'calibration' ? '校准结论' : '结果'"><ElOption v-for="outcome in outcomeOptions[form.kind]" :key="outcome" :label="outcomes[outcome]" :value="outcome" /></ElSelect></ElFormItem>
          <ElFormItem :label="form.kind === 'calibration' ? '证书编号' : '工单编号'"><ElInput v-model="form.reference_no" maxlength="200" /></ElFormItem>
          <template v-if="form.kind === 'calibration'">
            <ElFormItem label="下次校准日期"><ElInput v-model="form.next_due_on" type="date" :min="form.occurred_on" /></ElFormItem>
            <ElFormItem v-if="!original" label="台账更新" required class="asset-form-wide"><ElRadioGroup v-model="current" aria-label="台账更新"><ElRadio :value="true">设为当前校准</ElRadio><ElRadio :value="false">仅补录历史</ElRadio></ElRadioGroup></ElFormItem>
          </template>
          <template v-else-if="form.kind === 'maintenance'">
            <ElFormItem label="下次维护日期（留空则按周期自动推算）"><ElInput v-model="form.next_due_on" type="date" :min="form.occurred_on" /></ElFormItem>
            <ElFormItem label="维护项目" required class="asset-form-wide"><ElInput v-model="form.work_done" type="textarea" maxlength="2000" required /></ElFormItem>
          </template>
          <template v-else>
            <ElFormItem label="维修费用（元）"><ElInput v-model="form.repair_cost" type="number" step="0.01" min="0" /></ElFormItem>
            <ElFormItem label="故障现象" required class="asset-form-wide"><ElInput v-model="form.fault" type="textarea" maxlength="2000" required /></ElFormItem>
            <ElFormItem label="处理内容" required class="asset-form-wide"><ElInput v-model="form.work_done" type="textarea" maxlength="2000" required /></ElFormItem>
          </template>
          <ElFormItem label="备注" class="asset-form-wide"><ElInput v-model="form.note" type="textarea" maxlength="2000" /></ElFormItem>
        </div>
        <ElFormItem v-if="original" :label="voiding ? '作废原因' : '更正原因'" required><ElInput v-model="reason" type="textarea" maxlength="500" required /></ElFormItem>
      </ElForm>
      <p v-if="formError" class="labos-search-error" role="alert">{{ formError }}</p>
      <ElButton v-if="conflict" :icon="Refresh" :loading="loading" @click="refreshConflict">核对最新状态</ElButton>
      <div v-if="uncertain" class="asset-verify" role="alert">
        <p>保存结果待确认，请先核对，勿重复提交。</p>
        <ElButton :icon="Refresh" :loading="loading" @click="verify">核对最新履历</ElButton>
        <ul v-if="verified"><li v-for="item in items" :key="item.id">#{{ item.id }} · {{ item.occurred_on }} · {{ kinds[item.kind] }} · {{ item.actor }} · {{ item.reference_no || outcomes[item.outcome] }}</li></ul>
      </div>
      <template #footer>
        <ElButton :disabled="busy || uncertain" @click="closeForm()">取消</ElButton>
        <ElButton v-if="verified && uncertain" @click="acknowledge">已核对，返回履历</ElButton>
        <ElButton v-else :type="voiding ? 'danger' : 'primary'" :icon="Check" :form="formId" native-type="submit" :loading="busy" :disabled="locked || uncertain || conflict">{{ voiding ? '确认作废' : '保存履历' }}</ElButton>
      </template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, useId, watch } from 'vue'
import { Check, Download, Plus, Refresh, Upload } from '@element-plus/icons-vue'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { LabosError, request, requestBlob } from '@/api/labos-client'
import { downloadBlob, fileContent, getRecord, recordAllowed, type LabRecord } from '@/api/records'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'

type Kind = 'calibration' | 'maintenance' | 'repair'
type Filter = Kind | 'all'
interface Draft { kind: Kind; occurred_on: string; organization: string; outcome: string; reference_no: string; next_due_on: string; fault: string; work_done: string; note: string; repair_cost?: number | string }
interface Attachment { id: number; original_name: string; size: number; created_at: string; replaces_id: number | null }
interface Entry extends Draft { id: number; actor: string; created_at: string; ended_at: string | null; ended_actor: string | null; end_reason: string | null; replaces_id: number | null; replaced_by: number | null; is_current: boolean; files: Attachment[] }
interface EntryPage { items: Entry[]; total: number; page: number; page_size: number }

const props = defineProps<{ asset: LabRecord; locked: boolean; forcedKind?: Kind }>()
const emit = defineEmits<{ updated: [LabRecord] }>()
const user = useUserStore(), formId = useId()
const kinds: Record<Kind, string> = { calibration: '校准', maintenance: '维护保养', repair: '维修' }
const outcomes: Record<string, string> = { pass: '合格', fail: '不合格', pending: '待确认', repaired: '已修复', unrepaired: '未修复', recheck: '待复检' }
const outcomeOptions: Record<Kind, string[]> = { calibration: ['pass', 'fail', 'pending'], maintenance: ['repaired', 'unrepaired', 'recheck'], repair: ['repaired', 'unrepaired', 'recheck'] }
const today = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date())
const can = (asset: LabRecord, action: 'read' | 'write') => recordAllowed(user.info.buttons || [], asset, action, user.info.roles || [])
const canKind = (kind: Kind, action: 'read' | 'write') => {
  const stage = kind === 'repair' ? 'maintenance' : kind
  return can(props.asset, action) && (can({ ...props.asset, data: { asset_stage: kind } }, action) || can({ ...props.asset, data: { asset_stage: stage } }, action))
}
const readableKinds = computed(() => (Object.keys(kinds) as Kind[]).filter(kind => canKind(kind, 'read')))
const writableKinds = computed(() => readableKinds.value.filter(kind => canKind(kind, 'write')))
const path = () => `/api/lab/records/${props.asset.id}/service-history`
const filter = ref<Filter>(props.forcedKind || 'all'), expanded = ref<number[]>([]), items = shallowRef<Entry[]>([])
const page = ref(1), total = ref(0), pageSize = ref(20), loading = ref(false), busy = ref(false)
const error = ref(''), notice = ref(''), formError = ref(''), uncertain = ref(false), verified = ref(false), conflict = ref(false)
const form = ref<Draft>(), original = ref<Entry>(), voiding = ref(false), reason = ref(''), current = ref<boolean>()
const uploadTarget = ref<Entry>(), chosenFile = ref<File>(), replacementFile = ref<number>()
const baseline = ref(''), assetVersion = ref(0)
let loadTicket = 0
const snapshot = () => JSON.stringify([form.value, reason.value, current.value])
const { canLeave } = useUnsavedChanges({ dirty: () => Boolean(chosenFile.value) || Boolean(form.value && snapshot() !== baseline.value), busy, uncertain })
const formTitle = computed(() => voiding.value ? '作废履历' : original.value ? '更正履历' : '新增设备履历')
const message = (caught: unknown) => caught instanceof Error ? caught.message : '操作失败，请重试。'
const replacedIdsByEntry = computed(() => {
  const map = new Map<number, Set<number>>()
  for (const item of items.value) {
    const replaced = new Set<number>()
    for (const file of item.files) {
      if (file.replaces_id != null) replaced.add(file.replaces_id)
    }
    map.set(item.id, replaced)
  }
  return map
})
const isReplaced = (item: Entry, id: number) => replacedIdsByEntry.value.get(item.id)?.has(id) ?? false
const activeFiles = (item: Entry) => {
  const replaced = replacedIdsByEntry.value.get(item.id)
  return replaced?.size ? item.files.filter(file => !replaced.has(file.id)) : item.files
}

function details(item: Entry) {
  return [
    ['履历编号', `#${item.id}`],
    ...(item.kind === 'calibration' ? [['校准机构', item.organization], ['证书编号', item.reference_no], ['下次校准日期', item.next_due_on]]
      : item.kind === 'maintenance' ? [['维护单位/人员', item.organization], ['工单编号', item.reference_no], ['下次维护日期', item.next_due_on], ['维护项目', item.work_done]]
      : [['维修单位', item.organization], ['工单编号', item.reference_no], ['维修费用（元）', item.repair_cost != null ? String(item.repair_cost) : '—'], ['故障现象', item.fault], ['处理内容', item.work_done]]),
    ['备注', item.note], ['录入', `${item.actor} · ${item.created_at}`], ...(item.replaces_id ? [['更正自', `#${item.replaces_id}`]] : [])
  ]
}

async function load(targetPage = page.value, focus?: number) {
  const ticket = ++loadTicket
  loading.value = true; error.value = ''
  try {
    const params = new URLSearchParams({ kind: filter.value, page: String(targetPage) })
    if (focus) params.set('focus', String(focus))
    const result = await request<EntryPage>(`${path()}?${params}`)
    if (ticket !== loadTicket) return false
    items.value = result.items; total.value = result.total; page.value = result.page; pageSize.value = result.page_size
    if (focus) expanded.value = [focus]
    return true
  } catch (caught) {
    if (ticket === loadTicket) error.value = message(caught)
    return false
  } finally { if (ticket === loadTicket) loading.value = false }
}
function changePage(value: number) { if (canLeave()) void load(value) }

function clearUpload() { uploadTarget.value = undefined; chosenFile.value = undefined; replacementFile.value = undefined }
function clearForm() { form.value = undefined; original.value = undefined; conflict.value = false; formError.value = '' }
function closeForm(done?: () => void) { if (canLeave()) { clearForm(); done?.() } }
function cancelUpload() { if (canLeave()) clearUpload() }
function openForm(item?: Entry, voidEntry = false) {
  if (!canLeave()) return
  const kind = item?.kind || props.forcedKind || writableKinds.value[0]
  if (!kind) return
  clearUpload(); original.value = item; voiding.value = voidEntry; reason.value = ''; current.value = undefined
  form.value = { kind, occurred_on: item?.occurred_on || today, organization: item?.organization || '', outcome: item?.outcome || '', reference_no: item?.reference_no || '', next_due_on: item?.next_due_on || '', fault: item?.fault || '', work_done: item?.work_done || '', note: item?.note || '', repair_cost: item?.repair_cost ?? '' }
  assetVersion.value = props.asset.version; baseline.value = snapshot()
  formError.value = ''; notice.value = ''; conflict.value = false
}

async function refreshAsset() {
  const row = await getRecord('assets', props.asset.id)
  emit('updated', row)
  return row
}

async function save() {
  const draft = form.value, item = original.value
  if (!draft || props.locked || busy.value || uncertain.value || conflict.value) return
  if (!voiding.value && (!draft.outcome || (!item && draft.kind === 'calibration' && current.value === undefined))) {
    formError.value = '请选择结论，以及是否更新当前校准。'; return
  }
  busy.value = true; formError.value = ''
  try {
    const result = await request<{ id: number }>(item ? `${path()}/${item.id}/end` : path(), {
      method: 'POST', body: JSON.stringify(item ? { asset_version: assetVersion.value, reason: reason.value, ...(voiding.value ? {} : { replacement: draft }) }
        : { ...draft, asset_version: assetVersion.value, current: draft.kind === 'calibration' ? current.value : false })
    })
    if (!Number.isSafeInteger(result?.id) || result.id < 1) throw new LabosError('保存响应无法核实。', 0, { uncertain: true })
    filter.value = draft.kind; clearForm(); notice.value = `履历 #${result.id} 已保存。`
    await Promise.all([load(1, result.id), refreshAsset()]).catch(() => { error.value = '履历已保存，设备摘要刷新失败，请返回列表重新打开。' })
  } catch (caught) {
    uncertain.value = caught instanceof LabosError && caught.uncertain
    conflict.value = caught instanceof LabosError && caught.status === 409
    verified.value = false; formError.value = message(caught)
  } finally { busy.value = false }
}

async function refreshConflict() {
  const item = original.value
  try {
    const [loaded, row] = await Promise.all([load(page.value, item?.id), refreshAsset()])
    if (!loaded) return
    if (item && !items.value.some(entry => entry.id === item.id && !entry.ended_at && entry.is_current === item.is_current)) {
      formError.value = '这条履历已变更，请返回履历重新发起操作。'; return
    }
    assetVersion.value = row.version; conflict.value = false; formError.value = ''
  } catch (caught) { formError.value = message(caught) }
}

function selectUpload(item: Entry, replacesId?: number) {
  if (!canLeave()) return
  clearUpload(); uploadTarget.value = item; replacementFile.value = replacesId; error.value = ''; notice.value = ''
}
function chooseFile(event: Event) {
  const file = (event.target as HTMLInputElement).files?.[0]
  if (!file) return
  if (!/\.(pdf|jpe?g|png)$/i.test(file.name) || file.size < 1 || file.size > 20 * 1024 * 1024) {
    chosenFile.value = undefined; error.value = '请选择不超过 20 MiB 的 PDF、JPEG 或 PNG。'; return
  }
  chosenFile.value = file; error.value = ''
}
async function upload() {
  const item = uploadTarget.value, file = chosenFile.value
  if (!item || !file || props.locked || busy.value || uncertain.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try {
    const result = await request<{ id: number }>(`${path()}/${item.id}/files`, { method: 'POST', body: JSON.stringify({ name: file.name, type: file.type, content: await fileContent(file), replaces_id: replacementFile.value }) })
    if (!Number.isSafeInteger(result?.id) || result.id < 1) throw new LabosError('上传响应无法核实。', 0, { uncertain: true })
    clearUpload(); notice.value = '附件已保存。'; await load(page.value, item.id)
  } catch (caught) {
    error.value = message(caught); uncertain.value = caught instanceof LabosError && caught.uncertain; verified.value = false
  } finally { busy.value = false }
}
async function download(eventId: number, file: Attachment) {
  try { downloadBlob(await requestBlob(`${path()}/${eventId}/files/${file.id}/download`), file.original_name) }
  catch (caught) { error.value = message(caught) }
}
async function verify() {
  if (loading.value) return
  if (form.value) filter.value = form.value.kind
  verified.value = await load(1, original.value?.id || uploadTarget.value?.id)
}
function acknowledge() { uncertain.value = false; verified.value = false; clearForm(); clearUpload(); void refreshAsset().catch(caught => { error.value = message(caught) }) }

watch(() => props.forcedKind, val => {
  filter.value = val || 'all'
  void load(1)
}, { immediate: true })
onBeforeUnmount(() => { loadTicket++ })
</script>

<style scoped>
.asset-history { margin: 14px 0; min-width: 0; }
.asset-history-head, .asset-history-controls { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.asset-history-head { justify-content: space-between; margin-bottom: 8px; }
.asset-history-head h3 { margin: 0; font-size: 17px; }
.asset-empty { padding: 14px 0; color: var(--el-text-color-secondary); border-block: 1px solid var(--el-border-color-lighter); }
.asset-notice { color: var(--el-color-success-dark-2); }
.asset-verify { border-inline-start: 3px solid var(--el-color-warning); padding-inline-start: 10px; overflow-wrap: anywhere; }
.asset-timeline :deep(.el-collapse-item__header) { height: auto; min-height: 54px; line-height: 1.45; }
.asset-entry-summary { display: flex; align-items: baseline; flex-wrap: wrap; gap: 2px 14px; padding: 8px 6px 8px 0; text-align: start; }
.asset-entry-summary time { font-variant-numeric: tabular-nums; }
.asset-current { color: var(--el-color-primary); }
.asset-muted, .asset-files small { color: var(--el-text-color-secondary); }
.asset-entry-fields { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); gap: 5px 16px; margin: 0 0 10px; }
.asset-entry-fields dd { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
.asset-entry-fields dt { font-size: 12px; color: var(--el-text-color-secondary); }
.asset-audit { overflow-wrap: anywhere; }
.asset-files { padding: 0; list-style: none; margin: 0 0 10px; }
.asset-files li { display: flex; align-items: center; gap: 8px; padding: 7px 0; border-top: 1px solid var(--el-border-color-lighter); }
.asset-files li > div { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.asset-files small { display: block; }
.asset-files .el-button + .el-button, .asset-upload .el-button + .el-button { margin-left: 0; }
.asset-upload { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; min-width: 0; }
.asset-form-grid { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); gap: 0 14px; }
.asset-form-wide { grid-column: 1/-1; }
@media (max-width: 600px) {
  .asset-form-grid, .asset-entry-fields { grid-template-columns: minmax(0,1fr); }
  .asset-history :deep(.el-button), .asset-history :deep(.el-radio-button__inner) { min-height: 40px; }
  .asset-entry-summary { gap: 2px 9px; }
}
</style>
