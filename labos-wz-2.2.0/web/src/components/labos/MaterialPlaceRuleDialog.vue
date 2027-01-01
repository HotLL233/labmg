<template>
  <ElDialog
    :model-value="modelValue"
    title="存放规则配置"
    width="min(680px, calc(100% - 24px))"
    class="labos-fit-dialog"
    destroy-on-close
    append-to-body
    @update:model-value="$emit('update:modelValue', $event)"
  >
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
    <ElForm v-loading="loading" label-position="top" @submit.prevent="save">
      <div class="rule-grid">
        <ElFormItem label="节点类型">
          <ElSelect v-model="form.nodeKind">
            <ElOption v-for="o in options.nodeKinds" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="关联自定义柜型（可选）">
          <ElSelect v-model="form.cabinetTypeId" clearable placeholder="不关联">
            <ElOption v-for="ct in cabinetTypes" :key="ct.id" :value="ct.id" :label="ct.name" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="常用就近区域（可选）">
          <ElSelect v-model="form.defaultRegionId" clearable placeholder="不绑定（房间独立）">
            <ElOption v-for="r in regions" :key="r.id" :value="r.id" :label="r.name" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="允许物态">
          <ElSelect v-model="form.physicalState">
            <ElOption v-for="o in options.physicalStates" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="允许危险标签（留空表示不限）" class="rule-wide">
          <ElSelect v-model="form.allowedHazards" multiple clearable filterable placeholder="留空表示不限定标签">
            <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="严禁放入标签" class="rule-wide">
          <ElSelect v-model="form.forbiddenHazards" multiple clearable filterable placeholder="选择禁放标签">
            <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="特殊存储条件" class="rule-wide">
          <ElSelect v-model="form.specialFlags" multiple clearable filterable placeholder="如避光、防漏托盘等">
            <ElOption v-for="o in options.storageFlags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="单瓶重量下限（克）">
          <ElInput v-model="form.minWeightG" clearable placeholder="如底层 2500" />
        </ElFormItem>
        <ElFormItem label="单瓶重量上限（克）">
          <ElInput v-model="form.maxWeightG" clearable placeholder="如顶层 500" />
        </ElFormItem>
        <ElFormItem label="容量上限（批次数）">
          <ElInputNumber v-model="form.capacityLimit" :min="1" :max="10000" controls-position="right" style="width: 100%" />
        </ElFormItem>
        <ElFormItem label="推荐优先级（越小越优先）">
          <ElInputNumber v-model="form.priority" :min="1" :max="9999" controls-position="right" style="width: 100%" />
        </ElFormItem>
        <ElFormItem label="属性开关" class="rule-wide">
          <div class="rule-switches">
            <ElCheckbox v-model="form.isRestricted">管控专柜 / 双人双锁</ElCheckbox>
            <ElCheckbox v-model="form.isQuarantine">未知试剂隔离暂存区</ElCheckbox>
          </div>
        </ElFormItem>
        <ElFormItem label="备注" class="rule-wide">
          <ElInput v-model="form.note" maxlength="300" placeholder="可选说明" />
        </ElFormItem>
      </div>
      <div class="rule-actions">
        <ElButton @click="$emit('update:modelValue', false)">取消</ElButton>
        <ElButton type="primary" :loading="saving" native-type="submit">保存规则</ElButton>
      </div>
    </ElForm>
  </ElDialog>
</template>

<script setup lang="ts">
import { reactive, ref, watch } from 'vue'
import {
  getPlaceRule,
  getStorageOptions,
  listCabinetTypes,
  savePlaceRule,
  type CabinetType,
  type StorageOptions
} from '@/api/storage-recommend'

const props = defineProps<{
  modelValue: boolean
  placeId: number | null
  regions: { id: number; name: string }[]
}>()

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
  saved: []
}>()

const loading = ref(false)
const saving = ref(false)
const error = ref('')
const cabinetTypes = ref<CabinetType[]>([])
const options = ref<StorageOptions>({
  physicalStates: [],
  nodeKinds: [],
  hazardTags: [],
  controlledTags: [],
  storageFlags: []
})

const form = reactive({
  nodeKind: 'unspecified',
  cabinetTypeId: null as number | null,
  defaultRegionId: null as number | null,
  physicalState: 'any',
  allowedHazards: [] as string[],
  forbiddenHazards: [] as string[],
  specialFlags: [] as string[],
  minWeightG: '',
  maxWeightG: '',
  capacityLimit: undefined as number | undefined,
  priority: 100,
  isRestricted: false,
  isQuarantine: false,
  note: ''
})

async function load() {
  if (!props.placeId) return
  loading.value = true
  error.value = ''
  try {
    const [opts, cts, detail] = await Promise.all([
      getStorageOptions(),
      listCabinetTypes('true'),
      getPlaceRule(props.placeId)
    ])
    options.value = opts
    cabinetTypes.value = cts.items
    form.nodeKind = detail.nodeKind || 'unspecified'
    form.cabinetTypeId = detail.cabinetTypeId ?? null
    form.defaultRegionId = detail.defaultRegionId ?? null
    form.physicalState = detail.rule.physicalState || 'any'
    form.allowedHazards = [...(detail.rule.allowedHazards || [])]
    form.forbiddenHazards = [...(detail.rule.forbiddenHazards || [])]
    form.specialFlags = [...(detail.rule.specialFlags || [])]
    form.minWeightG = detail.rule.minWeightG == null ? '' : String(detail.rule.minWeightG)
    form.maxWeightG = detail.rule.maxWeightG == null ? '' : String(detail.rule.maxWeightG)
    form.capacityLimit = detail.rule.capacityLimit ?? undefined
    form.priority = detail.rule.priority ?? 100
    form.isRestricted = Boolean(detail.rule.isRestricted)
    form.isQuarantine = Boolean(detail.rule.isQuarantine)
    form.note = detail.rule.note || ''
  } catch (e) {
    error.value = e instanceof Error ? e.message : '读取规则失败'
  } finally {
    loading.value = false
  }
}

watch(
  () => [props.modelValue, props.placeId],
  ([open]) => {
    if (open && props.placeId) void load()
  },
  { immediate: true }
)

function parseOptionalNum(raw: string, label: string): number | null {
  const t = raw.trim()
  if (!t) return null
  const n = Number(t)
  if (!Number.isFinite(n)) throw new Error(`${label}须为有效数字`)
  return n
}

async function save() {
  if (!props.placeId) return
  saving.value = true
  error.value = ''
  try {
    const minWeightG = parseOptionalNum(form.minWeightG, '单瓶重量下限')
    const maxWeightG = parseOptionalNum(form.maxWeightG, '单瓶重量上限')
    await savePlaceRule(props.placeId, {
      nodeKind: form.nodeKind,
      cabinetTypeId: form.cabinetTypeId || null,
      defaultRegionId: form.defaultRegionId || null,
      physicalState: form.physicalState,
      allowedHazards: form.allowedHazards,
      forbiddenHazards: form.forbiddenHazards,
      specialFlags: form.specialFlags,
      minWeightG,
      maxWeightG,
      capacityLimit: form.capacityLimit ?? null,
      priority: form.priority,
      isRestricted: form.isRestricted,
      isQuarantine: form.isQuarantine,
      note: form.note
    })
    emit('saved')
    emit('update:modelValue', false)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '保存规则失败'
  } finally {
    saving.value = false
  }
}
</script>

<style scoped>
.rule-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 14px;
}
.rule-wide {
  grid-column: 1 / -1;
}
.rule-switches {
  display: flex;
  gap: 20px;
  flex-wrap: wrap;
}
.rule-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 8px;
}
</style>
