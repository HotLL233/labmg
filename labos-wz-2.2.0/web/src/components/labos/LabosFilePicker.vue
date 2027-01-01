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
.labos-file-picker { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 10px; min-width: 0; max-width: 100%; }
.file-pick-control {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 32px;
  min-height: 32px;
  max-width: 100%;
  padding: 0 13px;
  border: 1px solid #dadce0;
  border-radius: 9999px;
  background: #fff;
  color: #3c4043;
  font-size: 13px;
  font-weight: 500;
  line-height: 1;
  transition: background-color 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}
.file-pick-control .art-svg-icon { font-size: 15px; flex: none; }
.file-pick-control input { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; cursor: pointer; }
.file-pick-control:not(.is-disabled):hover { border-color: #c6dafc; background: #f3f7fe; color: var(--labos-primary); }
.file-pick-control:has(input:focus-visible) { outline: 2px solid var(--labos-primary); outline-offset: 2px; }
.file-pick-control.is-disabled { color: #9aa0a6; background: #f1f3f4; border-color: #e0e3eb; }
.file-pick-control input:disabled { cursor: not-allowed; }
.file-pick-name { min-width: 0; color: var(--labos-muted); font-size: 12.5px; line-height: 20px; overflow-wrap: anywhere; }
@media (max-width: 767px) { .file-pick-control { height: 36px; min-height: 36px; } }
</style>
