<template>
  <ElDialog :model-value="Boolean(target)" :title="details?.label" width="min(460px, calc(100% - 24px))" class="labos-fit-dialog"
    align-center append-to-body :close-on-click-modal="false" :close-on-press-escape="!busy && !needsReload" :show-close="!busy && !needsReload"
    @update:model-value="onVisibility">
    <template v-if="target && details">
      <p class="request-action-document"><strong>{{ target.row.title }}</strong><span>{{ target.row.no }} · {{ target.row.itemCount }} 项物资</span></p>
      <p>{{ details.description }}</p>
      <ElForm v-if="details.reason" label-position="top" @submit.prevent>
        <ElFormItem :label="details.reason" required>
          <ElInput v-model="reason" :aria-label="details.reason" type="textarea" :rows="3" :maxlength="1000" :disabled="busy || needsReload" />
        </ElFormItem>
      </ElForm>
      <ElAlert v-if="error" :title="error" :type="needsReload ? 'warning' : 'error'" :closable="false" show-icon role="alert" />
    </template>
    <template #footer>
      <ElButton v-if="needsReload" :disabled="busy" @click="reload">核对最新状态</ElButton>
      <ElButton v-else :disabled="busy" @click="close">取消</ElButton>
      <ElButton v-if="!needsReload || operation?.idempotent && operation.uncertain" :type="details?.danger ? 'danger' : 'primary'"
        :loading="busy" :disabled="Boolean(details?.reason && !reason.trim())" @click="submit">
        {{ operation?.uncertain ? '按原内容重试' : `确认${details?.label || ''}` }}
      </ElButton>
    </template>
  </ElDialog>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { LabosError } from '@/api/labos-client'
import { sendWorkOperation, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
import { requestActionDetails, requestActionOperation, type RequestActionTarget } from '@/api/material-request'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'

const target = defineModel<RequestActionTarget | null>({ required: true })
const emit = defineEmits<{ applied: [target: RequestActionTarget, result: MaterialRecord]; reload: [] }>()
const details = computed(() => target.value ? requestActionDetails(target.value.action) : null)
const reason = ref(''), error = ref(''), stale = ref(false), operation = ref<WorkOperation | null>(null)
const busy = computed(() => Boolean(operation.value?.busy))
const uncertain = computed(() => Boolean(operation.value?.uncertain))
const needsReload = computed(() => stale.value || uncertain.value)
useUnsavedChanges({ dirty: () => Boolean(target.value && reason.value.trim()), busy, uncertain })

function close() { target.value = null; reason.value = ''; error.value = ''; stale.value = false; operation.value = null }
function onVisibility(visible: boolean) { if (!visible && !busy.value && !needsReload.value) close() }
function reload() { close(); emit('reload') }
watch(target, current => { if (current) { reason.value = ''; error.value = ''; stale.value = false; operation.value = null } })

async function submit() {
  const current = target.value
  if (!current || busy.value || stale.value) return
  error.value = ''
  try {
    if (!operation.value) operation.value = requestActionOperation(current, reason.value)
    const result = await sendWorkOperation<MaterialRecord>(operation.value)
    close()
    emit('applied', current, result)
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : '操作失败，请检查后重试。'
    stale.value = caught instanceof LabosError && [403, 404, 409].includes(caught.status)
    if (stale.value) error.value += ' 请核对最新状态后再决定是否办理。'
    if (!uncertain.value) operation.value = null
  }
}
</script>

<style scoped>
.request-action-document { display: grid; gap: 4px; overflow-wrap: anywhere; }
.request-action-document span { color: var(--labos-muted); }
</style>
