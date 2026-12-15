<template>
  <section class="labos-workspace guest-admin" :aria-busy="loading || busy">
    <header class="guest-header"><div><h1>无账号领用申请</h1><p>负责人确认发放后扣减库存。归还申请须核对实物后办理。</p></div><ElButton :icon="Refresh" :loading="loading" :disabled="busy || uncertain" @click="load">刷新</ElButton></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <ElAlert v-if="uncertain" type="warning" :closable="false" title="本次操作结果待确认，库存可能已变化；请按原内容重试，不要重新创建。"><ElButton type="primary" :disabled="busy" @click="runPending">按原内容重试</ElButton></ElAlert>
    <div class="labos-table labos-record-table"><ArtTable :data="rows" :columns="columns" :loading="loading" :border="true" :show-table-header="false" empty-height="auto" empty-text="暂无无账号领用申请" row-key="id" column-settings-key="material-guest-borrows"
      :pagination="{ current: page, size: 20, total }" :pagination-options="{ layout: 'total, prev, pager, next', pagerCount: 5 }" @pagination:current-change="changePage">
      <template #status="{ row }"><ElTag size="small" :type="row.status === 'pending' ? 'warning' : row.status === 'rejected' ? 'danger' : 'success'">{{ row.status === 'issued' && row.borrowedQtyM === 0 && (row.damagedQtyM || row.lostQtyM) ? '异常已登记' : statusName(row.status) }}</ElTag></template>
      <template #actions="{ row }"><div class="labos-row-actions"><template v-if="row.status === 'pending'"><ElButton type="primary" link :disabled="busy || uncertain" @click="approve(row)">批准并发放</ElButton><ElButton type="danger" link :disabled="busy || uncertain" @click="beginReject(row)">驳回</ElButton></template><ElButton v-if="row.issueId && row.returnRequestedM" link type="primary" :disabled="busy || uncertain" @click="returnIssueId = String(row.issueId)">核对归还</ElButton><ElButton v-else-if="row.issueId" link type="primary" :disabled="busy || uncertain" @click="openIssue(row)">查看领用</ElButton></div></template>
    </ArtTable></div>
    <ElDialog v-model="rejectVisible" title="驳回领用申请" width="min(520px, calc(100% - 24px))" :close-on-click-modal="false"><ElForm label-position="top" @submit.prevent="reject"><ElFormItem label="驳回原因" required><ElInput v-model="rejectReason" type="textarea" maxlength="300" aria-label="驳回原因" /></ElFormItem><ElButton native-type="submit" type="primary" :disabled="busy || uncertain">确认驳回</ElButton><ElButton :disabled="busy || uncertain" @click="rejectVisible=false">取消</ElButton></ElForm></ElDialog>
    <ElDialog v-if="returnIssueId" :model-value="true" title="核对归还" class="labos-fit-dialog" width="min(600px, calc(100% - 24px))" append-to-body :close-on-click-modal="false" :close-on-press-escape="false" :show-close="false"><MaterialReturnForm :issue-id="returnIssueId" @close="returnIssueId = ''" @returned="returnApplied" /></ElDialog>
  </section>
</template>
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { Refresh } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import MaterialReturnForm from '@/components/labos/MaterialReturnForm.vue'
import { request, formatScaled } from '@/api/labos-client'
import { workOperation, sendWorkOperation, type WorkOperation } from '@/api/material-workbench'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import type { ColumnOption } from '@/types/component'
const router=useRouter(),rows=ref<Record<string,any>[]>([]),page=ref(1),total=ref(0),loading=ref(false),busy=ref(false),error=ref(''),notice=ref('')
const pending=ref<WorkOperation|null>(null),uncertain=computed(()=>Boolean(pending.value?.uncertain)),rejectVisible=ref(false),rejectReason=ref(''),rejectRow=ref<Record<string,any>|null>(null)
const returnIssueId=ref('')
useUnsavedChanges({dirty:()=>false,busy,uncertain,onBlocked:value=>{error.value=value}})
const columns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 98, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 80, showOverflowTooltip: true },
  { prop: 'manufacturer', label: '厂家', minWidth: 72, formatter: row => row.manufacturer || '—' },
  { prop: 'borrowerName', label: '领用人', minWidth: 64 }, { prop: 'contact', label: '联系方式', minWidth: 104 },
  { prop: 'quantityM', label: '申请量', width: 60, align: 'right', formatter: row => formatScaled(row.quantityM) },
  { prop: 'returnRequestedM', label: '申请归还', width: 72, align: 'right', formatter: row => formatScaled(row.returnRequestedM || 0) },
  { prop: 'unit', label: '单位', width: 44 }, { prop: 'purpose', label: '用途', minWidth: 72, showOverflowTooltip: true },
  { prop: 'status', label: '状态', minWidth: 82, useSlot: true },
  { prop: 'reason', label: '办理原因', minWidth: 74, showOverflowTooltip: true, formatter: row => row.reason || '—' },
  { prop: 'actions', label: '操作', width: 130, useSlot: true, className: 'labos-action-cell' }
]
const statusName=(s:string)=>({pending:'待处理',issued:'已发放',returned:'已归还',rejected:'已驳回'} as Record<string,string>)[s]||s
async function load(){if(loading.value || busy.value || uncertain.value)return;loading.value=true;error.value='';try{const data=await request<{items:Record<string,any>[];total:number}>(`/api/lab/materials/guest-borrows?page=${page.value}&pageSize=20`);rows.value=data.items;total.value=data.total}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}finally{loading.value=false}}
function changePage(n:number){if(busy.value || uncertain.value)return;page.value=n;void load()}
async function runPending(){const op=pending.value;if(!op||busy.value)return;busy.value=true;error.value='';try{await sendWorkOperation(op);pending.value=null;rejectVisible.value=false;notice.value='已处理申请。';busy.value=false;await load()}catch(e){error.value=e instanceof Error?e.message:'操作失败。';if(!op.uncertain)pending.value=null}finally{busy.value=false}}
async function start(row:Record<string,any>,action:'approve'|'reject',reason=''){if(busy.value || pending.value)return;try{pending.value=workOperation(`/api/lab/materials/guest-borrows/${row.id}/${action}`,{version:row.version,...(action==='reject'?{reason}: {})},true);await runPending()}catch(e){error.value=e instanceof Error?e.message:'操作失败。'}}
function approve(row:Record<string,any>){if(window.confirm(`确认核对实物并发放给 ${row.borrowerName}？确认后库存将减少。`))void start(row,'approve')}
function beginReject(row:Record<string,any>){rejectRow.value=row;rejectReason.value='';rejectVisible.value=true}
function reject(){if(!rejectRow.value)return;const value=rejectReason.value.trim();if(!value){error.value='请填写驳回原因。';return}void start(rejectRow.value,'reject',value)}
function openIssue(row:Record<string,any>){if(!row.issueId)return;router.push(`/materials/issues/${row.issueId}/workbench`)}
function returnApplied(){returnIssueId.value='';notice.value='归还已办理。';void load()}
onMounted(load)
</script>
<style scoped>.guest-header{display:flex;justify-content:space-between;gap:16px;align-items:start}.guest-header h1{font-size:21px;margin:0}.guest-header p{color:var(--el-text-color-secondary)}.guest-admin :deep(.el-alert){margin:12px 0}@media(max-width:767px){.guest-header{flex-wrap:wrap}}</style>
