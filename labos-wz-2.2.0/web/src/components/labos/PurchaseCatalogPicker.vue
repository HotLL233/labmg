<template>
  <ElSelect :model-value="code" filterable remote clearable :remote-method="find" :loading="loading"
    placeholder="按公司编码、物资名称或规格搜索" aria-label="查询公司存货档案"
    :no-data-text="error || (searched ? '暂无匹配档案' : '请输入搜索词')" @change="choose">
    <ElOption v-if="code && !results.some(row => row.code === code)" :value="code" :label="code" />
    <ElOption v-for="row in results" :key="row.code" :value="row.code" :disabled="!row.purchasable"
      :label="`${row.code} · ${row.name} · ${row.spec || '档案未填规格'} · ${row.unit}${row.purchasable ? '' : '（不可采购）'}`" />
  </ElSelect>
  <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref, shallowRef } from 'vue'
import { listPurchaseCatalog, type PurchaseItem } from '@/api/purchase-catalog'

defineProps<{ code: string }>()
const emit = defineEmits<{ select: [row: PurchaseItem | null] }>()
const results = shallowRef<PurchaseItem[]>([]), loading = ref(false), searched = ref(false), error = ref('')
let ticket = 0
let debounceTimer: ReturnType<typeof setTimeout> | undefined
let activeCtrl: AbortController | undefined
function find(input: string) {
  const current = ++ticket
  if (debounceTimer) clearTimeout(debounceTimer)
  if (activeCtrl) { activeCtrl.abort(); activeCtrl = undefined }
  const query = input.trim()
  error.value = ''
  searched.value = Boolean(query)
  results.value = []
  if (!query) { loading.value = false; return }
  loading.value = true
  debounceTimer = setTimeout(async () => {
    const ctrl = new AbortController()
    activeCtrl = ctrl
    try {
      const data = await listPurchaseCatalog(query, 1, ctrl.signal)
      if (current === ticket) results.value = data.items
    } catch (caught) {
      if (current === ticket && !ctrl.signal.aborted) error.value = caught instanceof Error ? caught.message : '未能读取公司存货档案。'
    } finally {
      if (activeCtrl === ctrl) activeCtrl = undefined
      if (current === ticket) loading.value = false
    }
  }, 250)
}
function choose(value: string) {
  if (!value) emit('select', null)
  else {
    const row = results.value.find(item => item.code === value)
    if (row?.purchasable) emit('select', row)
  }
}
onBeforeUnmount(() => { ticket++; if (debounceTimer) clearTimeout(debounceTimer); activeCtrl?.abort() })
</script>
