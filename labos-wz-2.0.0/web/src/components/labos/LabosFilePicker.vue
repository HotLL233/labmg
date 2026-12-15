<template>
  <div class="labos-file-picker">
    <label class="file-pick-control" :class="{ 'is-disabled': disabled }">
      <input type="file" v-bind="$attrs" :disabled="disabled" :aria-describedby="hideFileName ? undefined : fileStatusId" @change="select" />
      <ArtSvgIcon :icon="icon" aria-hidden="true" />
      <span>{{ label }}</span>
    </label>
    <span v-if="!hideFileName" :id="fileStatusId" class="file-pick-name" role="status">{{ fileName || '未选择文件' }}</span>
  </div>
</template>

<script setup lang="ts">
import { useId } from 'vue'
import ArtSvgIcon from '@/components/core/base/art-svg-icon/index.vue'

defineOptions({ inheritAttrs: false })
withDefaults(defineProps<{ label: string; fileName?: string; disabled?: boolean; hideFileName?: boolean; icon?: string }>(), { icon: 'ri:upload-2-line' })
const emit = defineEmits<{ change: [Event] }>()
const fileStatusId = useId()
function select(event: Event) {
  emit('change', event)
  // The caller owns the accepted file; allow selecting the same file again after an error.
  ;(event.target as HTMLInputElement).value = ''
}
</script>

<style scoped>
.labos-file-picker { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 12px; min-width: 0; max-width: 100%; }
.file-pick-control { position: relative; display: inline-flex; align-items: center; justify-content: center; gap: 8px; min-height: 36px; max-width: 100%; padding: 4px 12px; border: 1px solid var(--el-border-color); border-radius: 6px; background: var(--el-bg-color); color: var(--el-text-color-primary); font-size: 14px; line-height: 20px; }
.file-pick-control .art-svg-icon { font-size: 16px; flex: none; }
.file-pick-control input { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; cursor: pointer; }
.file-pick-control:not(.is-disabled):hover { border-color: var(--labos-primary); color: var(--labos-primary); }
.file-pick-control:has(input:focus-visible) { outline: 2px solid var(--labos-primary); outline-offset: 2px; }
.file-pick-control.is-disabled { color: var(--el-disabled-text-color); background: var(--el-disabled-bg-color); }
.file-pick-control input:disabled { cursor: not-allowed; }
.file-pick-name { min-width: 0; color: var(--labos-muted); font-size: 13px; line-height: 20px; overflow-wrap: anywhere; }
@media (max-width: 767px) { .file-pick-control { min-height: 44px; } }
</style>
