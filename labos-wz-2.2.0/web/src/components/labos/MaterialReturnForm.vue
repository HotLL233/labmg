<template>
  <section ref="panel" class="material-return" tabindex="-1" :aria-label="title" :aria-busy="busy">
    <h2>{{ title }}</h2>
    <p v-if="issue">
      原单 {{ issue.no }} · {{ issue.snapshot?.name }}<template v-if="issue.snapshot?.spec"> · {{ issue.snapshot.spec }}</template>
      <template v-if="issue.guestBorrow"> · 领用人 {{ issue.creatorName }}</template>
      <template v-else-if="issue.recipientName"> · 实际收领人 {{ issue.recipientName }}</template>
      <template v-else-if="issue.creatorName"> · 申请人 {{ issue.creatorName }}</template>
    </p>
    <ElAlert v-if="error" type="error" :closable="false" :title="error" show-icon />
    <ElAlert v-if="uncertain && savedInput" type="warning" :closable="false" title="提交结果待确认，原提交正文已保留。">
      <p>归还批次明细 #{{ savedInput.stockId }} · {{ savedInput.unitCodes?.join('、') || (savedInput.measureUnit ? `${savedInput.measuredRemainder} ${savedInput.measureUnit}` : `${savedInput.quantity} ${unit}`) }}</p>
      <ElButton type="primary" :loading="busy" @click="sendReturn">按原内容重试</ElButton>
    </ElAlert>
    <template v-else>
      <p v-if="busy && !issue" role="status">正在读取原出库单…</p>
      <ElAlert v-if="ready && conflict" type="warning" :closable="false" title="版本或库存状态已变化，原输入保留。">
        <div class="return-actions">
          <ElButton :disabled="busy" @click="readLatest">读取最新状态</ElButton>
          <ElButton :disabled="busy || !latestRead || !lot" @click="adoptLatest">已核对，采用最新版本</ElButton>
        </div>
        <p v-if="latestRead && !lot">所选批次已无可归还数量，请取消后重新核对。</p>
      </ElAlert>
      <ElForm v-if="ready" label-position="top" :disabled="busy" @submit.prevent="submit">
        <ElFormItem label="归还类型" required>
          <ElRadioGroup v-model="returnType" @change="onReturnTypeChange">
            <ElRadio value="unopened">未拆封整件退库（加回可用库存）</ElRadio>
            <ElRadio value="opened_partial">已开封 / 部分使用后归还（登记开封余量，不混入整件库存）</ElRadio>
          </ElRadioGroup>
        </ElFormItem>
        <ElFormItem v-if="lots.length > 1 && !stockId" label="原发放批次" required>
          <ElSelect v-model="draft.stockId" aria-label="原发放批次" @change="changeStock">
            <ElOption v-for="item in lots" :key="item.stockId" :value="item.stockId" :label="lotLabel(item)" />
          </ElSelect>
        </ElFormItem>
        <p v-if="lot">{{ lotLabel(lot) }}
          <ElButton v-if="!byUnit && !draft.bottleOpenedOn" link type="primary" @click="draft.quantity = formatScaled(lot.remainingQtyM); dirty = true">全部退回</ElButton>
        </p>
        <ElFormItem v-if="lot && byUnit" :label="unitLabel" required>
          <ElInput v-model="draft.unitCodes" :aria-label="unitLabel" type="textarea" :rows="3" @input="dirty = true" />
        </ElFormItem>
        <ElCheckbox v-if="lot" v-model="draft.unopened" @change="markUnopened">实物未开封</ElCheckbox>
        <p v-if="lot && !draft.unopened" class="labos-secondary">开封日期自动按原领用出库日登记，仅记录本次归还物资。</p>
        <template v-if="lot && !byUnit">
          <template v-if="!draft.unopened && remainderPackage(issue?.trackingMode, unit)">
            <ElCheckbox :model-value="Boolean(draft.bottleOpenedOn)" @change="setRemainder(Boolean($event))">登记单个已开封包装余量</ElCheckbox>
            <ElFormItem v-if="draft.bottleOpenedOn" label="余量填写方式">
              <ElSelect v-model="draft.measureUnit" aria-label="余量填写方式" @change="changeMeasure">
                <ElOption v-if="unit === '瓶'" value="" label="按瓶" />
                <ElOption value="mL" label="按体积（mL）" />
                <ElOption value="g" label="按质量（g）" />
              </ElSelect>
            </ElFormItem>
          </template>
          <template v-if="measured">
            <ElFormItem :label="capacityLabel" required><ElInput v-model="draft.packageCapacity" :aria-label="capacityLabel" inputmode="decimal" @input="dirty = true" /></ElFormItem>
            <ElFormItem :label="remainderLabel" required><ElInput v-model="draft.measuredRemainder" :aria-label="remainderLabel" inputmode="decimal" @input="dirty = true" /></ElFormItem>
          </template>
          <ElFormItem v-else :label="quantityLabel" required><ElInput v-model="draft.quantity" :aria-label="quantityLabel" inputmode="decimal" @input="dirty = true" /></ElFormItem>
        </template>
        <div class="return-actions">
          <ElButton v-if="byUnit" :icon="Camera" :disabled="busy || conflict" @click="scanner = true">扫描单件码</ElButton>
          <span v-if="byUnit && lot">本次 {{ codes.length }} 件</span>
          <ElButton type="primary" native-type="submit" :loading="busy" :disabled="!lot || conflict || scanner">确认办理</ElButton>
          <ElButton :disabled="busy" @click="close">取消</ElButton>
        </div>
      </ElForm>
      <ElButton v-else-if="!busy" @click="close">取消</ElButton>
    </template>
    <MaterialScanner v-model="scanner" @scanned="scanUnit" />
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, shallowRef } from 'vue'
import { Camera } from '@element-plus/icons-vue'
import MaterialScanner from '@/components/labos/MaterialScanner.vue'
import { formatScaled, LabosError, request } from '@/api/labos-client'
import { remainderPackage, remainderPreset, remainderBody } from '@/api/material-remainder'
import { clearPendingReturn, issueUnitCodes, materialId, readPendingReturn, resolveUnitScan, returnOperationPath,
  savePendingReturn, scaledDecimal, sendWorkOperation, workOperation, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
import type { Meta } from '@/api/materials'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { useUserStore } from '@/store/modules/user'

const props = defineProps<{ issueId: string | number; initialIssue?: MaterialRecord; stockId?: string; unitCode?: string; warehouses?: Meta['warehouses'] }>()
const emit = defineEmits<{ close: []; latest: [issue: MaterialRecord]; returned: [issue: MaterialRecord, message: string] }>()
const actor = useUserStore().info.userId
const issue = shallowRef(props.initialIssue)
const panel = ref<HTMLElement>()
const ready = ref(false), busy = ref(false), dirty = ref(false), error = ref(''), scanner = ref(false)
const conflict = ref(false), latestRead = ref(false), pending = ref<WorkOperation | null>(null)
const returnType = ref<'unopened' | 'opened_partial'>('unopened')
const draft = reactive({ stockId: undefined as number | undefined, quantity: '', unitCodes: '', unopened: true, bottleOpenedOn: '', measureUnit: '', packageCapacity: '', measuredRemainder: '' })
function onReturnTypeChange() {
  draft.unopened = returnType.value === 'unopened'
  if (draft.unopened) setRemainder(false)
  dirty.value = true
}
function setRemainder(enabled: boolean) {
  draft.bottleOpenedOn = enabled ? String(issue.value?.processedAt || new Date().toISOString()).slice(0, 10) : ''
  if (!enabled) draft.measureUnit = ''
  else if (unit.value !== '瓶' && !draft.measureUnit) draft.measureUnit = 'mL'
  dirty.value = true
}
function markUnopened() { returnType.value = draft.unopened ? 'unopened' : 'opened_partial'; if (draft.unopened) setRemainder(false); dirty.value = true }
const uncertain = computed(() => Boolean(pending.value?.uncertain))
const savedInput = computed(() => pending.value && JSON.parse(pending.value.body))
const lots = computed<MaterialRecord[]>(() => issue.value?.returnLots || [])
const lot = computed(() => lots.value.find(item => item.stockId === draft.stockId))
const title = '确认归还'
const unit = computed(() => issue.value?.snapshot?.unit || '')
const byUnit = computed(() => issue.value?.trackingMode === 'unit')
const measured = computed(() => draft.bottleOpenedOn && draft.measureUnit)
const codes = computed(() => draft.unitCodes.trim().split(/\s+/).filter(Boolean))
const unitLabel = '本次归还单件编号（空白或换行分隔）'
const capacityLabel = computed(() => `单包装净含量（${draft.measureUnit}）`)
const remainderLabel = computed(() => `实测余量（${draft.measureUnit}）`)
const quantityLabel = computed(() => draft.bottleOpenedOn ? `开封实测余量（${unit.value}）` : `本次归还数量（${unit.value || '库存单位'}）`)

useUnsavedChanges({ dirty, busy, uncertain, onBlocked: message => { error.value = message } })

function lotLabel(item: MaterialRecord) {
  const warehouse = props.warehouses?.find(row => row.code === item.warehouse)?.name || item.warehouse
  return [`批号：${item.batch || '未填写'}`, `有效期：${item.expiryDate || '未填写'}`, item.manufacturer || '厂家未填', item.regionName, warehouse, item.location, `待退 ${formatScaled(item.remainingQtyM)} ${unit.value}`].filter(Boolean).join(' · ')
}
function report(caught: unknown) { error.value = caught instanceof Error ? caught.message : '归还办理失败。' }
async function fetchIssue() {
  return (await request<{ issue: MaterialRecord }>(`/api/materials/issues/${materialId(props.issueId)}`)).issue
}
onMounted(async () => {
  panel.value?.focus()
  busy.value = true
  try {
    issue.value ??= await fetchIssue()
    pending.value = readPendingReturn(actor, props.issueId)
    if (pending.value) return
    const selected = props.stockId ? lots.value.find(item => String(item.stockId) === props.stockId) : lots.value.length === 1 ? lots.value[0] : undefined
    if (!lots.value.length || (props.stockId && !selected)) throw new Error('该原单批次已无可归还数量，请重新核对实物。')
    Object.assign(draft, { stockId: selected?.stockId,
      quantity: issue.value.guestReturnRequestedQtyM ? formatScaled(issue.value.guestReturnRequestedQtyM) : '',
      unitCodes: props.unitCode && props.unitCode.length <= 512 ? props.unitCode : issue.value.guestUnitCode || '',
      ...remainderPreset(issue.value.snapshot?.spec) })
    ready.value = true
  } catch (caught) { report(caught) }
  finally { busy.value = false }
})

function changeStock() {
  Object.assign(draft, { quantity: '', unitCodes: '', unopened: false, measuredRemainder: '', bottleOpenedOn: '', measureUnit: '' })
  dirty.value = true
}
function changeMeasure() {
  const preset = remainderPreset(issue.value?.snapshot?.spec)
  draft.packageCapacity = preset.measureUnit === draft.measureUnit ? preset.packageCapacity : ''
  draft.measuredRemainder = ''
  dirty.value = true
}
function close() {
  if (busy.value || uncertain.value || (dirty.value && !window.confirm('有未保存的输入，确定放弃这些输入？'))) return
  dirty.value = false
  emit('close')
}
async function readLatest() {
  busy.value = true
  latestRead.value = false
  try { issue.value = await fetchIssue(); emit('latest', issue.value); latestRead.value = true; error.value = '' }
  catch (caught) { report(caught) }
  finally { busy.value = false }
}
function adoptLatest() {
  conflict.value = false
  latestRead.value = false
  error.value = ''
}
async function scanUnit(value: string) {
  if (busy.value || uncertain.value || conflict.value) return
  busy.value = true
  try {
    const result = await resolveUnitScan(value)
    if (result.kind !== 'unit' || result.unit?.status !== 'issued') throw new Error('请扫描本次领用且尚未归还的单件码。')
    const stock = result.returnOptions?.find((option: MaterialRecord) => option.issueId === issue.value?.id)?.stockId
    const matching = lots.value.find(item => item.stockId === stock)
    if (!matching || (draft.stockId && draft.stockId !== stock)) throw new Error('该单件不属于当前原单的所选批次。')
    if (codes.value.includes(result.unit.code)) throw new Error('该单件已添加，请勿重复扫描。')
    if (codes.value.length >= Math.min(1000, matching.remainingQtyM / 1000)) throw new Error('已达到本次办理件数，请核对已选单件。')
    draft.stockId = stock
    draft.unitCodes = [...codes.value, result.unit.code].join('\n')
    error.value = ''
    dirty.value = true
  } catch (caught) { report(caught) }
  finally { busy.value = false }
}
async function submit() {
  if (busy.value || pending.value || conflict.value || scanner.value || !lot.value || !issue.value) return
  try {
    const quantity = byUnit.value ? codes.value.length * 1000 : measured.value ? 0 : scaledDecimal(draft.quantity, 3, '归还数量')
    if (quantity > lot.value.remainingQtyM) throw new Error('归还数量超过该批次待退数量。')
    const operation = workOperation(returnOperationPath(props.issueId), {
      version: issue.value.version, stockId: lot.value.stockId, stockVersion: lot.value.stockVersion,
      unopened: returnType.value === 'unopened', returnType: returnType.value,
      ...(measured.value ? remainderBody(draft) : { quantity: byUnit.value ? String(codes.value.length) : draft.quantity.trim(), ...(draft.bottleOpenedOn ? { bottleOpenedOn: draft.bottleOpenedOn } : {}) }),
      ...(byUnit.value ? { unitCodes: issueUnitCodes(draft.unitCodes, quantity) } : {})
    }, true)
    let previous: WorkOperation | null
    try { previous = savePendingReturn(actor, props.issueId, operation) }
    catch { throw new Error('浏览器无法保存本次归还请求，恢复本地存储后再提交。') }
    pending.value = previous ?? operation
    if (!previous) await sendReturn()
  } catch (caught) { report(caught) }
}
async function sendReturn() {
  const operation = pending.value
  if (!operation || busy.value) return
  busy.value = true
  error.value = ''
  let result: MaterialRecord | undefined
  try { result = await sendWorkOperation<MaterialRecord>(operation) }
  catch (caught) {
    report(caught)
    if (caught instanceof LabosError) {
      conflict.value = caught.status === 409
      latestRead.value = false
      if (caught.status === 401 || caught.status === 403) operation.uncertain = true
    }
  } finally { busy.value = false }
  if (operation.uncertain) return
  try {
    clearPendingReturn(actor, props.issueId, operation)
    pending.value = readPendingReturn(actor, props.issueId)
  } catch {
    operation.uncertain = true
    error.value = '无法更新浏览器中的待确认归还记录，请恢复本地存储后按原内容重试。'
    return
  }
  if (result) {
    issue.value = result.issue
    dirty.value = false
    emit('returned', result.issue, '已确认归还，库存已恢复。')
    if (!pending.value) emit('close')
  }
}
</script>

<style scoped>
.material-return { width: 100%; max-width: 680px; min-width: 0; padding-block: 16px; border-block: 1px solid var(--el-border-color); overflow-wrap: anywhere; }
.material-return h2 { margin: 0 0 8px; font-size: 18px; }
.material-return p { margin: 8px 0; }
.material-return :deep(.el-alert) { margin: 8px 0; }
.material-return :deep(.el-form-item) { margin-bottom: 12px; }
.material-return :deep(.el-select) { width: 100%; }
.return-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.return-actions :deep(.el-button + .el-button) { margin-left: 0; }
@media (max-width: 767px) {
  .material-return :deep(.el-input__inner), .material-return :deep(.el-textarea__inner) { font-size: 16px; }
}
</style>
