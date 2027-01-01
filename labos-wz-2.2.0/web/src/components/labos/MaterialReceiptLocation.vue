<template>
  <div class="receipt-location">
    <ElSelect v-if="editable" :model-value="location" :disabled="disabled" :aria-label="`${name}存放位置`" filterable allow-create default-first-option clearable placeholder="选择或输入库位" @change="$emit('location', $event)">
      <ElOption v-for="place in places" :key="place" :value="place" :label="place" />
    </ElSelect>
    <span v-else class="labos-secondary">{{ location || '尚未读取库位' }}</span>
    <div v-if="editable && (topCandidate || (aiEnabled && !disabled) || (recommendation?.warnings?.length))" class="receipt-rec-bar">
      <template v-if="topCandidate">
        <ElTag size="small" :type="confidenceType">{{ confidenceText }}</ElTag>
        <span class="receipt-rec-path" :title="topCandidate.path">建议：{{ topCandidate.path }}</span>
        <ElButton v-if="location !== topCandidate.path" link type="primary" size="small" :disabled="disabled" @click="$emit('apply-rec', topCandidate)">采用</ElButton>
        <ElPopover v-if="recommendation && (recommendation.recommendations.length > 1 || hasProfileTags)" placement="bottom" :width="340" trigger="click">
          <template #reference>
            <ElButton link size="small">{{ recommendation.recommendations.length > 1 ? `候选(${recommendation.recommendations.length})` : '标签' }}</ElButton>
          </template>
          <div class="receipt-rec-pop">
            <div v-if="hasProfileTags" class="receipt-rec-tags">
              <ElTag v-if="recommendation.physicalStateLabel" size="small" type="info">{{ recommendation.physicalStateLabel }}</ElTag>
              <ElTag v-for="t in recommendation.controlledTagLabels || []" :key="'c-' + t.code" size="small" type="danger">{{ t.label }}</ElTag>
              <ElTag v-for="t in recommendation.hazardTagLabels || []" :key="'h-' + t.code" size="small" type="warning">{{ t.label }}</ElTag>
              <ElTag v-for="t in recommendation.storageFlagLabels || []" :key="'s-' + t.code" size="small">{{ t.label }}</ElTag>
            </div>
            <div v-for="cand in recommendation.recommendations" :key="cand.placeId" class="receipt-rec-item">
              <div class="receipt-rec-head">
                <strong>{{ cand.path }}</strong>
                <ElButton link type="primary" size="small" @click="$emit('apply-rec', cand)">采用</ElButton>
              </div>
              <div class="labos-count">
                <span v-if="cand.cabinetTypeName">{{ cand.cabinetTypeName }} · </span>
                {{ cand.reasons.join('、') || '规则匹配' }}
                <span v-if="cand.capacityLimit">（{{ cand.occupancy }}/{{ cand.capacityLimit }}）</span>
              </div>
              <div v-for="(w, wi) in cand.warnings" :key="wi" class="receipt-rec-warn">{{ w }}</div>
            </div>
          </div>
        </ElPopover>
      </template>
      <ElButton v-if="aiEnabled" link type="primary" size="small" :loading="aiLoading" :disabled="disabled" @click="$emit('request-ai')">AI 识别</ElButton>
    </div>
    <div v-if="editable && recommendation?.warnings?.length && !conflict?.warnings?.length" class="receipt-rec-warn">
      {{ recommendation.warnings[0] }}
    </div>
    <div v-if="editable && conflict?.warnings?.length" class="receipt-rec-conflict" :class="`is-${conflict.status}`">
      <div>{{ conflict.warnings.join('；') }}</div>
      <ElInput
        v-if="showOverrideReason"
        :model-value="overrideReason"
        size="small"
        clearable
        maxlength="200"
        placeholder="可选填写仍放此处的原因（仅留痕，不阻断验收）"
        @update:model-value="$emit('override-reason', $event)"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { ConflictCheckResult, StorageRecommendationCandidate, StorageRecommendationItem } from '@/api/storage-recommend'

const props = defineProps<{
  name: string
  warehouse: string
  location: string
  warehouses: { code: string; name: string }[]
  places: string[]
  disabled: boolean
  editable: boolean
  recommendation?: StorageRecommendationItem | null
  conflict?: ConflictCheckResult | null
  overrideReason?: string
  aiEnabled?: boolean
  aiLoading?: boolean
}>()

defineEmits<{
  warehouse: [value: string]
  location: [value: string]
  'apply-rec': [candidate: StorageRecommendationCandidate]
  'request-ai': []
  'override-reason': [value: string]
}>()

const topCandidate = computed(() => props.recommendation?.recommendations?.[0] || null)
const hasProfileTags = computed(() => Boolean(
  props.recommendation?.physicalStateLabel ||
  props.recommendation?.controlledTagLabels?.length ||
  props.recommendation?.hazardTagLabels?.length ||
  props.recommendation?.storageFlagLabels?.length
))
const showOverrideReason = computed(() => Boolean(props.conflict?.warnings?.length))
const confidenceType = computed(() => {
  const c = props.recommendation?.profile?.confidence
  if (c === 'high') return 'success'
  if (c === 'medium') return 'warning'
  return 'info'
})
const confidenceText = computed(() => {
  const src = props.recommendation?.profile?.source
  if (src === 'ai_assisted') return 'AI 建议'
  const c = props.recommendation?.profile?.confidence
  if (c === 'high') return '高置信'
  if (c === 'medium') return '中置信'
  return '参考'
})
</script>

<style scoped>
.receipt-location { display: grid; gap: 4px; }
.receipt-rec-bar { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; font-size: 12px; }
.receipt-rec-path { color: var(--el-text-color-secondary); max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.receipt-rec-pop { display: grid; gap: 8px; }
.receipt-rec-tags { display: flex; flex-wrap: wrap; gap: 4px; padding-bottom: 6px; border-bottom: 1px solid var(--el-border-color-lighter); }
.receipt-rec-item { border-bottom: 1px solid var(--el-border-color-lighter); padding-bottom: 6px; }
.receipt-rec-item:last-child { border-bottom: 0; padding-bottom: 0; }
.receipt-rec-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.receipt-rec-warn { color: var(--el-color-warning-dark-2); font-size: 12px; line-height: 1.4; }
.receipt-rec-conflict { display: grid; gap: 4px; font-size: 12px; padding: 4px 6px; border-radius: 4px; background: var(--el-color-warning-light-9); color: var(--el-color-warning-dark-2); }
.receipt-rec-conflict.is-block { background: var(--el-color-danger-light-9); color: var(--el-color-danger); }
</style>
