<template>
  <div class="auth-thumb" :style="{ width: `${size}px`, height: `${size}px` }">
    <ElImage
      v-if="src"
      :src="src"
      :preview-src-list="previewSrc ? [previewSrc] : [src]"
      preview-teleported
      fit="cover"
      class="auth-thumb-img"
      @click.stop="ensurePreview"
    />
    <span v-else class="auth-thumb-empty">—</span>
  </div>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue'
import { loadAuthImageUrl } from '@/api/material-images'

const props = withDefaults(
  defineProps<{
    thumbUrl: string
    previewUrl?: string
    size?: number
  }>(),
  { size: 42 }
)

const src = ref('')
const previewSrc = ref('')

watch(
  () => props.thumbUrl,
  async url => {
    src.value = ''
    previewSrc.value = ''
    if (!url) return
    try {
      src.value = await loadAuthImageUrl(url)
    } catch {
      src.value = ''
    }
  },
  { immediate: true }
)

async function ensurePreview() {
  if (!props.previewUrl || previewSrc.value) return
  try {
    previewSrc.value = await loadAuthImageUrl(props.previewUrl)
  } catch {
    previewSrc.value = src.value
  }
}
</script>

<style scoped>
.auth-thumb {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 4px;
  overflow: hidden;
  border: 1px solid var(--el-border-color-lighter);
  background: var(--el-fill-color-lighter);
}
.auth-thumb-img {
  width: 100%;
  height: 100%;
  cursor: zoom-in;
}
.auth-thumb-empty {
  color: var(--el-text-color-placeholder);
  font-size: 12px;
}
</style>
