<template>
  <ElDialog :model-value="Boolean(row)" title="验收详情" width="min(540px, calc(100% - 24px))"
    class="labos-fit-dialog" align-center append-to-body @update:model-value="visible => { if (!visible) row = null }">
    <template v-if="row">
      <div class="receipt-event-heading">
        <div><strong>{{ row.snapshot?.name || '物资未记录' }}</strong><small v-if="row.snapshot?.spec" class="labos-cell-caption">{{ row.snapshot.spec }}</small></div>
        <ElTag :type="row.reversed ? 'info' : row.type === 'acceptance' ? 'success' : 'warning'">
          {{ row.reversed ? '已撤销／冲正' : eventNames[row.type] || '验收记录' }}
        </ElTag>
      </div>
      <dl class="labos-fields receipt-event-fields">
        <div><dt>{{ quantityNames[row.type] || '数量' }}</dt><dd>{{ formatScaled(row.qtyM || row.rejectedQtyM || row.closedQtyM || 0) }} {{ row.snapshot?.unit }}</dd></div>
        <div><dt>验收日期</dt><dd>{{ row.date || '—' }}</dd></div>
        <div><dt>办理人</dt><dd>{{ row.actorName || '—' }}</dd></div>
        <template v-if="row.type === 'acceptance'">
          <div><dt>仓库</dt><dd>{{ warehouseName(row.snapshot?.warehouse) || '未记录' }}</dd></div>
          <div><dt>入库库位</dt><dd>{{ row.location || '未记录' }}</dd></div>
          <div v-if="viewAmount"><dt>实付金额</dt><dd>{{ row.amountPending ? '金额待补' : Number.isSafeInteger(row.amountCents) ? `${formatScaled(row.amountCents, 100)} 元` : '—' }}</dd></div>
        </template>
        <div v-if="row.reason || row.rejectedReason" class="labos-field-wide"><dt>原因</dt><dd>{{ row.reason || row.rejectedReason }}</dd></div>
        <div v-if="row.note" class="labos-field-wide"><dt>备注</dt><dd>{{ row.note }}</dd></div>
      </dl>
    </template>
    <template #footer>
      <slot v-if="row" name="actions" />
      <ElButton @click="row = null">关闭</ElButton>
      <ElButton v-if="row && canPrintReceipt(row)" :icon="Printer" type="primary" :disabled="locked" @click="row && emit('print', row)">打印标签</ElButton>
    </template>
  </ElDialog>
</template>

<script setup lang="ts">
import { Printer } from '@element-plus/icons-vue'
import { formatScaled } from '@/api/labos-client'
import { canPrintReceipt, type MaterialRecord } from '@/api/material-workbench'

const row = defineModel<MaterialRecord | null>({ required: true })
defineProps<{ warehouseName: (code: string) => string; viewAmount?: boolean; locked?: boolean }>()
const emit = defineEmits<{ print: [row: MaterialRecord] }>()
const eventNames: Record<string, string> = { acceptance: '合格入库', rejection: '拒收', close: '差缺结案', withdrawal: '验收撤销', reversal: '整笔冲正' }
const quantityNames: Record<string, string> = { acceptance: '合格数量', rejection: '拒收数量', close: '结案数量', withdrawal: '撤销数量', reversal: '冲正数量' }
</script>

<style scoped>
.receipt-event-heading { display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
.receipt-event-heading > div { min-width: 0; overflow-wrap: anywhere; }
.receipt-event-heading strong { font-size: 16px; color: var(--el-text-color-primary); }
.receipt-event-fields.labos-fields { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px 16px; margin: 12px 0 0; }
</style>
