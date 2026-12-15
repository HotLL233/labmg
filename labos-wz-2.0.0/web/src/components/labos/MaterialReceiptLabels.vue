<template>
  <ElDialog :model-value="true" title="打印验收标签" class="labos-fit-dialog" width="min(900px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :before-close="close" destroy-on-close>
    <p v-if="loading" role="status">正在读取本次验收标签…</p>
    <ElAlert v-else-if="error" type="error" :closable="false" :title="error"><ElButton @click="load">重试</ElButton></ElAlert>
    <MaterialLabels v-else ref="editor" :rows="rows" compact />
  </ElDialog>
</template>
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import MaterialLabels from './MaterialLabels.vue'
import { allRows, type Meta, type Query } from '@/api/materials'
import { receiptLabelRoute, type MaterialRecord } from '@/api/material-workbench'

const props = defineProps<{ receipt: MaterialRecord; meta: Meta | null }>()
const emit = defineEmits<{ close: [] }>()
const editor = ref<InstanceType<typeof MaterialLabels>>()
const rows = ref<MaterialRecord[]>([]), loading = ref(false), error = ref('')
function close() { if (!editor.value || editor.value.confirmClose()) emit('close') }
async function load() {
  loading.value = true; error.value = ''
  try {
    const target = receiptLabelRoute(props.receipt)
    if (!target) throw new Error('本次验收没有可打印的标签。')
    const query = target.query
    if (query.mode === 'units') {
      rows.value = (await allRows<MaterialRecord>('/api/materials/stock/units', { receiptId: query.receiptId })).filter(row => row.status !== 'void').map(row => ({ ...row, catalogCode: row.catalogCode || row.catalog?.code, warehouseName: props.meta?.warehouses.find(item => item.code === row.warehouse)?.name }))
      if (!rows.value.length || rows.value.length > 1000) throw new Error('没有可打印的单件标签，或标签超过1000件。')
    } else {
      const filters: Query = { catalogId: query.catalogId, regionId: query.regionId, warehouse: query.warehouse, batch: query.batch, expiryDate: query.expiryDate, manufacturer: query.manufacturer, receiptId: query.labelReceiptId, detail: 1 }
      const batches = await allRows<MaterialRecord>('/api/lab/materials/stock/batches', filters)
      if (batches.length !== 1) throw new Error('无法唯一匹配本次验收的库存批次，请核对库存后重试。')
      const batch = batches[0]
      rows.value = [{ ...batch, catalogCode: batch.code, warehouseName: props.meta?.warehouses.find(item => item.code === batch.warehouse)?.name,
        qrPayload: 'LABOS-STOCK:2:' + JSON.stringify({ stockId: batch.id, catalogId: batch.catalogId, catalogCode: batch.code }), suggestedCopies: query.copies }]
    }
  } catch (caught) { error.value = caught instanceof Error ? caught.message : '读取标签失败。' } finally { loading.value = false }
}
onMounted(load)
</script>
