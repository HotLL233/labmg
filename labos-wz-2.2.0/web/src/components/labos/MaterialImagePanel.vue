<template>
  <section class="mat-img-panel" :class="{ 'is-compact': compact, 'is-editable': editable }" :aria-busy="loading || uploading">
    <div v-if="!compact || items.length || editable" class="mat-img-head">
      <strong>{{ title }}<span v-if="items.length" class="mat-img-count">（{{ items.length }} 张）</span></strong>
      <div v-if="editable" class="mat-img-upload-bar">
        <ElSelect v-model="uploadScope" size="small" style="width: 150px">
          <ElOption value="spec" label="同品名规格通用" />
          <ElOption value="mfr" label="指定厂家专属" />
        </ElSelect>
        <ElInput
          v-if="uploadScope === 'mfr'"
          v-model="targetManufacturer"
          size="small"
          placeholder="填写厂家名称"
          style="width: 140px"
        />
        <ElInput v-model="captionInput" size="small" placeholder="图片说明（选填）" maxlength="120" style="width: 150px" />
        <LabosFilePicker label="选择照片" accept="image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp" :disabled="uploading" hide-file-name @change="onPick($event, 'upload')" />
        <ElButton size="small" :icon="Camera" :disabled="uploading" @click="openCamera">现场拍照</ElButton>
      </div>
    </div>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
    <p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <div v-if="loading && !items.length" class="mat-img-empty">正在读取照片…</div>
    <div v-else-if="!items.length && (!compact || editable)" class="mat-img-empty">暂无匹配照片</div>
    <div v-if="items.length" class="mat-img-grid">
      <div v-for="(img, idx) in items" :key="img.id" class="mat-img-card">
        <div class="mat-img-box">
          <ElImage
            v-if="thumbUrls[img.id]"
            :src="thumbUrls[img.id]"
            :preview-src-list="previewList"
            :initial-index="idx"
            preview-teleported
            fit="cover"
            class="mat-img-el"
            @click="ensureAllPreviews"
          />
          <span v-else class="mat-img-ph">加载中</span>
          <span class="mat-img-badge" :class="`is-${img.matchLevel}`">{{ img.matchLabel }}</span>
          <span v-if="img.isPrimary" class="mat-img-primary">主图</span>
        </div>
        <div v-if="!compact || editable" class="mat-img-meta">
          <div class="mat-img-cap" :title="img.caption || img.displayLabel">
            {{ img.caption || (img.manufacturer ? `厂家：${img.manufacturer}` : `${img.spec || '通用'}`) }}
          </div>
          <div v-if="editable" class="mat-img-actions">
            <ElButton v-if="!img.isPrimary" link type="primary" size="small" @click="setPrimary(img)">设主图</ElButton>
            <ElButton link type="danger" size="small" @click="remove(img)">删除</ElButton>
          </div>
        </div>
      </div>
    </div>
    <CameraCaptureSheet
      v-if="cameraLoaded"
      v-model="cameraOpen"
      title="拍摄物资照片"
      hint="对准试剂瓶或标签后点击快门拍照"
      file-prefix="material-photo"
      @captured="onCameraCaptured"
    />
  </section>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, reactive, ref, watch } from 'vue'
import { Camera } from '@element-plus/icons-vue'
import LabosFilePicker from './LabosFilePicker.vue'
const CameraCaptureSheet = defineAsyncComponent(() => import('./CameraCaptureSheet.vue'))
import {
  deleteMaterialImage,
  evictAuthImageCache,
  listMaterialImages,
  loadAuthImageUrl,
  patchMaterialImage,
  uploadMaterialImage,
  type MaterialImageItem
} from '@/api/material-images'

const props = withDefaults(
  defineProps<{
    catalogId?: number | string | null
    name?: string
    spec?: string
    materialType?: string
    manufacturer?: string
    editable?: boolean
    compact?: boolean
    title?: string
  }>(),
  { editable: false, compact: false, title: '物资照片' }
)

const emit = defineEmits<{
  changed: [count: number]
}>()

const loading = ref(false)
const uploading = ref(false)
const error = ref('')
const notice = ref('')
const items = ref<(MaterialImageItem & { displayLabel: string })[]>([])
const thumbUrls = reactive<Record<number, string>>({})
const previewUrls = reactive<Record<number, string>>({})

const uploadScope = ref<'spec' | 'mfr'>(props.manufacturer?.trim() ? 'mfr' : 'spec')
const targetManufacturer = ref(props.manufacturer?.trim() || '')
const captionInput = ref('')
const cameraOpen = ref(false)
const cameraLoaded = ref(false)

const previewList = computed(() =>
  items.value.map(img => previewUrls[img.id] || thumbUrls[img.id] || '').filter(Boolean)
)

async function loadThumbs(list: MaterialImageItem[]) {
  await Promise.all(
    list.map(async img => {
      if (thumbUrls[img.id]) return
      try {
        thumbUrls[img.id] = await loadAuthImageUrl(img.thumbUrl)
      } catch {
        // leave empty on failure
      }
    })
  )
}

async function ensureAllPreviews() {
  await Promise.all(
    items.value.map(async img => {
      if (previewUrls[img.id]) return
      try {
        previewUrls[img.id] = await loadAuthImageUrl(img.previewUrl)
      } catch {
        previewUrls[img.id] = thumbUrls[img.id] || ''
      }
    })
  )
}

let loadTicket = 0

async function load() {
  const t = ++loadTicket
  if (!props.catalogId && !props.name?.trim()) {
    items.value = []
    return
  }
  loading.value = true
  error.value = ''
  try {
    const res = await listMaterialImages({
      catalogId: props.catalogId,
      name: props.name,
      spec: props.spec,
      materialType: props.materialType,
      manufacturer: props.manufacturer
    })
    if (t !== loadTicket) return
    items.value = res.items.map(x => ({
      ...x,
      displayLabel: [x.name, x.spec, x.manufacturer].filter(Boolean).join(' · ')
    }))
    emit('changed', items.value.length)
    void loadThumbs(res.items)
  } catch (e) {
    if (t === loadTicket) error.value = e instanceof Error ? e.message : '读取照片失败'
  } finally {
    if (t === loadTicket) loading.value = false
  }
}

watch(
  () => [props.catalogId, props.name, props.spec, props.materialType, props.manufacturer],
  () => {
    targetManufacturer.value = props.manufacturer?.trim() || ''
    uploadScope.value = targetManufacturer.value ? 'mfr' : 'spec'
    void load()
  },
  { immediate: true }
)

function openCamera() {
  if (uploading.value) return
  if (uploadScope.value === 'mfr' && !targetManufacturer.value.trim()) {
    error.value = '选择「指定厂家专属」时请填写厂家名称'
    return
  }
  error.value = ''
  cameraLoaded.value = true
  cameraOpen.value = true
}

async function uploadFile(file: File, source: 'upload' | 'camera') {
  if (uploadScope.value === 'mfr' && !targetManufacturer.value.trim()) {
    error.value = '选择「指定厂家专属」时请填写厂家名称'
    return
  }
  uploading.value = true
  error.value = ''
  notice.value = ''
  try {
    await uploadMaterialImage({
      file,
      catalogId: props.catalogId,
      name: props.name,
      spec: props.spec,
      materialType: props.materialType,
      manufacturer: uploadScope.value === 'mfr' ? targetManufacturer.value.trim() : '',
      caption: captionInput.value.trim(),
      source
    })
    captionInput.value = ''
    notice.value = '照片已保存到部署主机'
    await load()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '上传照片失败'
  } finally {
    uploading.value = false
  }
}

async function onPick(event: Event, source: 'upload' | 'camera') {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  await uploadFile(file, source)
}

async function onCameraCaptured(file: File) {
  await uploadFile(file, 'camera')
}

async function setPrimary(img: MaterialImageItem) {
  error.value = ''
  try {
    await patchMaterialImage(img.id, { isPrimary: true })
    await load()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '设为主图失败'
  }
}

async function remove(img: MaterialImageItem) {
  error.value = ''
  try {
    await deleteMaterialImage(img.id)
    evictAuthImageCache(img.id)
    delete thumbUrls[img.id]
    delete previewUrls[img.id]
    notice.value = '照片已删除'
    await load()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '删除失败'
  }
}
</script>

<style scoped>
.mat-img-panel {
  display: grid;
  gap: 8px;
  padding: 10px 14px;
  border: 1px solid var(--labos-border-subtle);
  border-radius: 12px;
  background: var(--labos-surface-soft);
}
.mat-img-panel.is-compact {
  padding: 8px 12px;
  margin-bottom: 10px;
}
.mat-img-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.mat-img-count {
  color: var(--labos-muted);
  font-weight: 400;
  font-size: 12.5px;
}
.mat-img-upload-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.mat-img-upload-bar :deep(.el-select__wrapper),
.mat-img-upload-bar :deep(.el-input__wrapper) {
  height: 32px !important;
  min-height: 32px !important;
  border-radius: 9999px !important;
  background: #fff;
  padding-inline: 12px;
}
.mat-img-upload-bar :deep(.el-button) {
  height: 32px !important;
  min-height: 32px !important;
  border-radius: 9999px !important;
  padding-inline: 13px !important;
  font-size: 13px !important;
}
@media (max-width: 767px) {
  .mat-img-upload-bar :deep(.el-select__wrapper),
  .mat-img-upload-bar :deep(.el-input__wrapper),
  .mat-img-upload-bar :deep(.el-button),
  .mat-img-upload-bar :deep(.file-pick-control) {
    height: 36px !important;
    min-height: 36px !important;
  }
}
.mat-img-empty {
  color: var(--el-text-color-secondary);
  font-size: 13px;
}
.mat-img-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}
.mat-img-card {
  width: 118px;
  display: grid;
  gap: 4px;
}
.mat-img-panel.is-compact:not(.is-editable) .mat-img-card {
  width: 78px;
}
.mat-img-box {
  position: relative;
  width: 100%;
  aspect-ratio: 1 / 1;
  border-radius: 6px;
  overflow: hidden;
  border: 1px solid var(--el-border-color-lighter);
  background: var(--el-fill-color-lighter);
  display: flex;
  align-items: center;
  justify-content: center;
}
.mat-img-el {
  width: 100%;
  height: 100%;
  cursor: zoom-in;
}
.mat-img-ph {
  font-size: 12px;
  color: var(--el-text-color-secondary);
}
.mat-img-badge {
  position: absolute;
  left: 4px;
  bottom: 4px;
  font-size: 10px;
  line-height: 1.2;
  padding: 2px 6px;
  border-radius: 9999px;
  background: rgba(31, 31, 31, 0.72);
  color: #fff;
}
.mat-img-badge.is-exact {
  background: rgba(19, 115, 51, 0.88);
}
.mat-img-badge.is-spec {
  background: rgba(26, 115, 232, 0.88);
}
.mat-img-badge.is-family {
  background: rgba(176, 96, 0, 0.9);
}
.mat-img-primary {
  position: absolute;
  right: 4px;
  top: 4px;
  font-size: 10px;
  line-height: 1.2;
  padding: 2px 6px;
  border-radius: 9999px;
  background: var(--labos-primary);
  color: #fff;
}
.mat-img-meta {
  display: grid;
  gap: 2px;
}
.mat-img-cap {
  font-size: 12px;
  color: var(--el-text-color-regular);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.mat-img-actions {
  display: flex;
  gap: 6px;
}
</style>
