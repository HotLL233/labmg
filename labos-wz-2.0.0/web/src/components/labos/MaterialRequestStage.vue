<template>
  <div class="request-stage" :class="{ 'request-stage-panel': !compact }">
    <div class="request-stage-line">
      <ElTag size="small" :type="tone">{{ requestStates[state] || state }}</ElTag>
      <strong v-if="nextStep">{{ nextStep }}</strong>
    </div>
    <div v-for="entry in shownHistory" :key="entry.label" class="labos-secondary">{{ entry.label }}：{{ entry.name || '—' }} · {{ dateText(entry.date) }}</div>
    <div v-if="reason" class="request-stage-reason" :class="{ 'request-stage-short': compact }" :title="compact ? reason : undefined">{{ state === 'cancelled' ? '作废原因' : '退回原因' }}：{{ reason }}</div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { requestNextStep, requestStates } from '@/api/material-request'
import type { MaterialRecord } from '@/api/material-workbench'

const props = defineProps<{ row: MaterialRecord; compact?: boolean }>()
const state = computed<string>(() => props.row.reviewState || props.row.status)
const nextStep = computed(() => requestNextStep(props.row))
const tone = computed(() => state.value === 'pending_review' ? 'warning' : state.value === 'returned' ? 'danger' :
  state.value === 'review_approved' || state.value === 'submitted' ? 'success' : 'info')
const reason = computed(() => state.value === 'returned' ? props.row.reviewReturnReason : state.value === 'cancelled' ? props.row.cancelReason : '')
const shownHistory = computed(() => {
  const row = props.row
  const entries = [
    { label: '送审人', name: row.reviewRequestedName, date: row.reviewRequestedAt },
    { label: '退回人', name: row.reviewReturnedName, date: row.reviewReturnedAt },
    { label: '审核人', name: row.reviewApprovedName, date: row.reviewApprovedAt },
    { label: '提交人', name: row.submittedName, date: row.submittedAt }
  ].filter(entry => entry.date)
  if (!props.compact) return entries
  return row.submittedAt ? entries.filter(entry => entry.label === '审核人' || entry.label === '提交人') : entries.slice(-1)
})
const dateText = (value: string) => value.slice(0, 16).replace('T', ' ')
</script>

<style scoped>
.request-stage { display: grid; gap: 4px; min-width: 0; text-align: left; }
.request-stage-panel { padding: 12px 14px; border: 1px solid var(--labos-border); border-radius: 6px; background: var(--labos-surface); }
.request-stage-line { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; }
.request-stage-line strong { font-weight: 600; }
.request-stage-reason { white-space: pre-wrap; overflow-wrap: anywhere; }
.request-stage-short { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; }
</style>
