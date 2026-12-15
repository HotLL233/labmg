<template>
  <ElDialog :model-value="true" title="申请领用" class="labos-fit-dialog" width="min(460px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :before-close="close" :show-close="!busy && !uncertain">
    <p><strong>{{ stock.name }}</strong> · {{ stock.spec }}<br>批号 {{ stock.batch || '未填写' }} · 可用 {{ formatScaled(stock.qtyM) }} {{ stock.unit }} · {{ stock.location || '位置未填写' }}</p>
    <ElAlert v-if="error" type="error" :closable="false" :title="error" />
    <ElAlert v-if="uncertain" type="warning" :closable="false" title="提交结果待确认，请按原内容重试，避免重复申请。" />
    <ElForm label-position="top" :disabled="busy || uncertain" @submit.prevent="submit">
      <ElFormItem label="申请数量" required><ElInput v-model="draft.quantity" inputmode="decimal" aria-label="申请数量" /></ElFormItem>
      <ElFormItem label="用途" required><ElInput v-model="draft.purpose" type="textarea" :rows="2" maxlength="1000" aria-label="用途" /></ElFormItem>
    </ElForm>
    <template #footer><ElButton :disabled="busy || uncertain" @click="close()">取消</ElButton><ElButton type="primary" :loading="busy" @click="submit">{{ uncertain ? '按原内容重试' : '提交申请' }}</ElButton></template>
  </ElDialog>
</template>

<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { formatScaled } from '@/api/labos-client'
import { materialId, requiredText, scaledDecimal, sendWorkOperation, stockIdentity, workOperation, type WorkOperation } from '@/api/material-workbench'
import type { StockRow } from '@/api/materials'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'

const props = defineProps<{ stock: StockRow }>()
const emit = defineEmits<{ close: []; applied: [] }>()
const draft = reactive({ quantity: '', purpose: '' })
const busy = ref(false), error = ref(''), pending = ref<WorkOperation | null>(null)
const uncertain = computed(() => Boolean(pending.value?.uncertain))
const dirty = computed(() => Boolean(draft.quantity || draft.purpose))
useUnsavedChanges({ dirty, busy, uncertain, onBlocked: value => { error.value = value } })
function close() {
  if (busy.value || uncertain.value || (dirty.value && !window.confirm('放弃尚未提交的申请？'))) return
  emit('close')
}
async function submit() {
  if (busy.value) return
  error.value = ''
  try {
    if (!pending.value) {
      const quantity = scaledDecimal(draft.quantity, 3, '申请数量')
      if (quantity > props.stock.qtyM) throw new Error('申请数量超过当前显示的库存。')
      const body = { ...stockIdentity(props.stock), stockId: Number(materialId(props.stock.id)), quantity: draft.quantity,
        purpose: requiredText(draft.purpose, '用途', 1000) }
      pending.value = workOperation('/api/materials/issues', body, true)
    }
    busy.value = true
    await sendWorkOperation(pending.value)
    Object.assign(draft, { quantity: '', purpose: '' })
    pending.value = null
    emit('applied')
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : '提交失败。'
    if (!pending.value?.uncertain) pending.value = null
  } finally { busy.value = false }
}
</script>
