<template>
  <section class="labos-workspace price-page" :aria-busy="loading || busy">
    <header class="price-head"><div><h1>{{ route.query.stockId ? '本批次入库明细' : '入库明细' }}</h1><p>按实际入库逐笔列出，待补优先。参考单价只计有确认金额的入库数量，不改变实际出库计价。</p></div><ElButton @click="router.push(route.query.from === 'inventory' ? '/materials/inventory' : '/materials/tools')">返回{{ route.query.from === 'inventory' ? '库存台账' : '物资维护' }}</ElButton></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <div class="price-toolbar"><ElSelect v-model="state" aria-label="金额状态" :disabled="loading || busy || uncertain" @change="changeState"><ElOption label="全部入库" value="all" /><ElOption label="待补金额" value="pending" /><ElOption label="已确认" value="confirmed" /></ElSelect><ElInput v-model="requestNo" clearable placeholder="按申报单号/入库单号过滤" style="width:220px;" :disabled="loading || busy || uncertain" @keydown.enter.prevent="changeState" @clear="changeState" /><ElButton :loading="loading" :disabled="busy || uncertain" @click="load">刷新</ElButton><span>共 {{ total }} 条</span></div>
    <div class="labos-table labos-record-table"><ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false" border empty-height="auto" empty-text="暂无符合条件的入库记录" column-settings-key="material-inbound-prices"
      :pagination="{ current: page, size: 20, total }" :pagination-options="{ layout: 'total, prev, pager, next', pagerCount: 5 }" @pagination:current-change="changePage">
      <template #name="{ row }"><strong>{{ row.name }}</strong><small class="labos-cell-caption">{{ row.spec }}</small></template>
      <template #date="{ row }">{{ row.date }}<small class="labos-cell-caption">{{ sourceName(row) }}</small></template>
      <template #warehouse="{ row }">{{ row.batch || '无批号' }}</template>
      <template #amountCents="{ row }">
        <template v-if="inline && inline.id === sourceId(row)"><ElInput v-model="inline.amount" inputmode="decimal" :aria-label="`${row.name}实际入库总额`" placeholder="本笔总额" :disabled="busy" @keydown.enter.prevent="reviewInline(row)" /></template>
        <template v-else-if="row.state === 'pending'"><ElTag size="small" type="warning">待补</ElTag><span v-if="row.sourceKind === 'opening'"> ／</span></template>
        <template v-else>{{ formatScaled(row.amountCents, 100) }}</template>
      </template>
      <template #actions="{ row }"><div class="labos-row-actions">
        <template v-if="inline?.id === sourceId(row)"><ElButton link type="primary" :disabled="busy" @click="reviewInline(row)">核对并确认</ElButton><ElButton link :disabled="busy" @click="inline = null">取消</ElButton></template>
        <template v-else>
          <ElButton v-if="row.priceVersion" link type="primary" :disabled="busy || uncertain" @click="row.state === 'pending' ? startInline(row) : open(row.openingItemId || row.receiptId, Boolean(row.openingItemId))">{{ row.state === 'pending' ? '补填金额' : '更正金额' }}</ElButton>
          <ElButton link :disabled="busy || uncertain" :title="row.requestNo" @click="row.openingItemId ? router.push({ path: '/materials/tools', query: { mode: 'openings', id: row.openingId } }) : router.push(`/materials/requests/${row.requestId}/workbench`)">查看单据</ElButton>
        </template>
      </div></template>
    </ArtTable></div>
    <ElDialog v-model="visible" :title="current?.openingItemId ? '确认期初或补录金额' : '确认验收金额'" width="min(720px, calc(100% - 24px))" :close-on-click-modal="false" :show-close="!busy && !uncertain" :before-close="closeDialog">
      <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
      <template v-if="current"><p>{{ current.name }} · {{ current.spec }} · {{ formatScaled(current.qtyM) }} {{ current.unit }}</p><p>当前：{{ current.state === 'pending' ? '金额待补' : formatScaled(current.amountCents,100) + ' 元' }}。确认后会核对相关发放、归还与库存流水。</p>
        <ElForm label-position="top" @submit.prevent="submit"><ElFormItem label="实际总金额（元）" required><ElInput v-model="amount" inputmode="decimal" aria-label="实际总金额" :disabled="busy || uncertain" @input="changed" /></ElFormItem><ElFormItem label="确认 / 更正原因" required><ElInput v-model="reason" type="textarea" :rows="3" maxlength="1000" aria-label="确认或更正原因" :disabled="busy || uncertain" @input="dirty=true; error=''" /></ElFormItem>
          <div class="return-review">
            <ElButton :disabled="busy || uncertain" @click="loadReturns">{{ returnRows === null ? '核对历史固定金额退库' : '重新读取退库记录' }}</ElButton>
            <template v-if="returnRows !== null">
              <p class="review-hint">仅在核实原固定金额有误时勾选并填写纠正后的退库总金额。原始记录不会删除；系统不会自动按比例改账。</p>
              <p v-if="returnRows.length === 0">当前批次没有固定金额退库记录。</p>
              <div v-for="row in returnRows" :key="row.adjustmentId" class="return-row">
                <ElCheckbox v-model="row.selected" :disabled="busy || uncertain" @change="changed">退库 #{{ row.adjustmentId }}（发放 #{{ row.issueId }}）</ElCheckbox>
                <span>{{ row.date }} · {{ formatScaled(row.qtyM) }} {{ current.unit }} · 当前 {{ formatScaled(row.amountCents,100) }} 元</span>
                <span v-if="row.reason">原原因：{{ row.reason }}</span>
                <ElInput v-if="row.selected" v-model="row.corrected" inputmode="decimal" :aria-label="`退库${row.adjustmentId}纠正金额`" placeholder="填写纠正后的总金额（元）" :disabled="busy || uncertain" @input="changed" />
              </div>
              <template v-if="hasReturns"><ElButton :disabled="busy || uncertain || conflict" @click="previewReturns">预演金额影响</ElButton>
                <ElAlert v-if="previewResult" type="info" :closable="false" :title="previewText" />
                <ElCheckbox v-if="previewResult" v-model="acknowledged" :disabled="busy || uncertain">我已核实以上退库金额及预演结果</ElCheckbox>
              </template>
            </template>
          </div>
          <ElAlert v-if="uncertain" type="warning" :closable="false" title="提交结果待确认，请按原内容重试，不要重新提交。" />
          <div class="price-actions"><ElButton v-if="uncertain" type="primary" :loading="busy" @click="run">按原内容重试</ElButton><ElButton v-else native-type="submit" type="primary" :loading="busy" :disabled="conflict || (hasReturns && (!previewResult || !acknowledged))">确认金额</ElButton><ElButton v-if="conflict && !uncertain" :disabled="busy" @click="refreshCurrent">读取最新版本</ElButton><ElButton :disabled="busy || uncertain" @click="cancel">取消</ElButton></div>
        </ElForm>
      </template>
    </ElDialog>
  </section>
</template>
<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { formatScaled, LabosError, request } from '@/api/labos-client'
import { getMeta, type Meta } from '@/api/materials'
import { materialId, requiredText, scaledDecimal, sendWorkOperation, workOperation, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
const route=useRoute(),router=useRouter(),rows=shallowRef<MaterialRecord[]>([]),total=ref(0),page=ref(1),state=ref('all'),meta=ref<Meta|null>(null)
const inline=ref<{id:number;amount:string}|null>(null)
const sourceId=(row:MaterialRecord)=>row.openingItemId ? -row.openingItemId : row.receiptId
const sourceName=(row:MaterialRecord)=>row.sourceKind === 'opening' ? '期初' : row.sourceKind === 'supplement' ? '存量补录' : '验收'
const columns = computed<ColumnOption[]>(() => [
  { prop: 'name', label: '物资', minWidth: 142, useSlot: true, className: 'labos-name-cell' },
  { prop: 'date', label: '入库日期', width: 110, useSlot: true },
  { prop: 'qtyM', label: '数量', minWidth: 76, align: 'right', formatter: row => `${formatScaled(row.qtyM)} ${row.unit}` },
  { prop: 'warehouse', label: '批次', minWidth: 110, useSlot: true },
  { prop: 'amountCents', label: '入库金额（元）', minWidth: 126, useSlot: true, disabled: inline.value !== null },
  { prop: 'referenceUnitPrice', label: '参考单价（元）', width: 112, formatter: row => row.referenceUnitPrice == null ? '/' : `${row.referenceUnitPrice} / ${row.unit}` },
  { prop: 'actions', label: '操作', width: 164, useSlot: true, className: 'labos-action-cell' }
])
function startInline(row:MaterialRecord){if(inline.value?.amount.trim()&&!window.confirm('放弃上一笔未确认的金额？'))return;inline.value={id:sourceId(row),amount:''}}
async function reviewInline(row:MaterialRecord){if(!inline.value||inline.value.id!==sourceId(row))return;try{scaledDecimal(inline.value.amount,2,'实际总金额',true);await open(row.openingItemId || row.receiptId,Boolean(row.openingItemId),inline.value.amount)}catch(caught){error.value=caught instanceof Error?caught.message:'金额无效。'}}
const loading=ref(false),busy=ref(false),visible=ref(false),error=ref(''),notice=ref(''),current=ref<MaterialRecord|null>(null),amount=ref(''),reason=ref(''),conflict=ref(false),dirty=ref(false),operation=ref<WorkOperation|null>(null)
type ReturnRow = { adjustmentId:number;issueId:number;qtyM:number;amountCents:number;date:string;reason:string;selected:boolean;corrected:string }
type Preview = { stockChangeCents:number;issueChanges:number;returnChanges:number;reversalChanges:number;complete:boolean }
const returnRows=ref<ReturnRow[]|null>(null),previewResult=ref<Preview|null>(null),acknowledged=ref(false)
const hasReturns=computed(()=>Boolean(returnRows.value?.some(row=>row.selected)))
const previewText=computed(()=>{const p=previewResult.value;if(!p)return '';const n=p.stockChangeCents;return `库存金额${n<0?'减少':'增加'} ${formatScaled(Math.abs(n),100)} 元；影响发放 ${p.issueChanges} 笔、退库 ${p.returnChanges} 笔、冲正 ${p.reversalChanges} 笔。${p.complete?'':'同批次仍有金额待补。'}`})
function changed(){dirty.value=true;error.value='';previewResult.value=null;acknowledged.value=false}
function pricePath(id:unknown,opening=false){return `/api/lab/materials/${opening?'opening-items':'receipts'}/${materialId(id)}/price`}
function currentPath(){const row=current.value;if(!row)throw Error('请重新读取入库记录。');return pricePath(row.openingItemId || row.receiptId, Boolean(row.openingItemId))}
function bodyForPreview(){if(!current.value)throw Error('请重新读取入库记录。');scaledDecimal(amount.value,2,'实际总金额',true);const selected=(returnRows.value||[]).filter(row=>row.selected).map(row=>{scaledDecimal(row.corrected,2,'纠正后的退库金额',true);return {adjustmentId:row.adjustmentId,amount:row.corrected.trim()}});return {stockId:Number(materialId(current.value.stockId)),stockVersion:Number(current.value.stockVersion),priceVersion:Number(current.value.priceVersion),amount:amount.value.trim(),returnOverrides:selected}}
async function loadReturns(){if(!current.value||busy.value||uncertain.value)return;if(hasReturns.value&&!window.confirm('重新读取会清除已填写的退库金额，确定继续？'))return;busy.value=true;error.value='';try{const data=await request<{items:ReturnRow[];stockVersion:number;priceVersion:number}>(currentPath()+'/returns');if(data.stockVersion!==current.value.stockVersion||data.priceVersion!==current.value.priceVersion){conflict.value=true;throw Error('库存或价格已变化，请先读取最新版本。')}returnRows.value=data.items.map(row=>({...row,selected:false,corrected:''}));previewResult.value=null;acknowledged.value=false}catch(e){error.value=e instanceof Error?e.message:'读取退库记录失败。'}finally{busy.value=false}}
async function previewReturns(){if(!current.value||busy.value||uncertain.value)return;try{const body=bodyForPreview();busy.value=true;error.value='';previewResult.value=await request<Preview>(currentPath()+'/preview',{method:'POST',body:JSON.stringify(body)});acknowledged.value=false}catch(e){error.value=e instanceof Error?e.message:'预演失败。';conflict.value=e instanceof LabosError&&e.status===409;previewResult.value=null}finally{busy.value=false}}
const uncertain=computed(()=>Boolean(operation.value?.uncertain))
useUnsavedChanges({dirty:()=>visible.value&&dirty.value||Boolean(inline.value?.amount.trim()),busy,uncertain,onBlocked:message=>{error.value=message}})
const requestNo=ref('')
async function load(){if(loading.value||busy.value||uncertain.value)return;loading.value=true;error.value='';try{const params=new URLSearchParams({page:String(page.value),pageSize:'20',state:state.value});if(route.query.stockId!==undefined)params.set('stockId',materialId(route.query.stockId));if(requestNo.value.trim())params.set('requestNo',requestNo.value.trim());const data=await request<{items:MaterialRecord[];total:number}>(`/api/lab/materials/inbound?${params}`);rows.value=data.items;total.value=data.total}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}finally{loading.value=false}}
function changeState(){if(busy.value||uncertain.value)return;page.value=1;void load()}
function changePage(value:number){if(busy.value||uncertain.value)return;page.value=value;void load()}
async function open(id:unknown, opening=false, intended?:string){if(busy.value||uncertain.value)return;busy.value=true;error.value='';try{const data=await request<MaterialRecord>(pricePath(id,opening));if(intended!==undefined&&data.state!=='pending')throw Error('该笔金额已确认，请刷新明细后核对。');current.value=data;amount.value=intended??(data.state==='confirmed'?formatScaled(data.amountCents,100):'');reason.value='';conflict.value=false;dirty.value=false;operation.value=null;returnRows.value=null;previewResult.value=null;acknowledged.value=false;visible.value=true}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}finally{busy.value=false}}
async function refreshCurrent(){if(!current.value||busy.value||uncertain.value)return;try{current.value=await request<MaterialRecord>(currentPath());conflict.value=false;returnRows.value=null;previewResult.value=null;acknowledged.value=false;error.value='';notice.value='已读取最新版本，请核对金额后再次确认。'}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}}
function canClose(){return !busy.value&&!uncertain.value&&(!dirty.value||window.confirm('金额尚未确认，确定放弃输入？'))}
function closeDialog(done:()=>void){if(canClose()){dirty.value=false;done()}}
function cancel(){if(canClose()){dirty.value=false;visible.value=false}}
async function submit(){if(!current.value||busy.value||operation.value)return;try{const body=bodyForPreview();if(hasReturns.value&&(!previewResult.value||!acknowledged.value))throw Error('请先预演并确认已核实退库金额。');const why=requiredText(reason.value,'确认或更正原因',1000);operation.value=workOperation(currentPath(),{...body,reason:why},true);await run()}catch(e){error.value=e instanceof Error?e.message:'提交失败。'}}
async function run(){const op=operation.value;if(!op||busy.value)return;busy.value=true;error.value='';try{const result=await sendWorkOperation<MaterialRecord>(op);if(result.state!=='confirmed'||!Number.isSafeInteger(result.amountCents)||typeof result.stockAmountPending!=='boolean'){op.uncertain=true;throw new Error('服务器返回的金额状态无效，请按原内容重试并核对记录。')}
  const intended=scaledDecimal(JSON.parse(op.body).amount,2,'实际总金额',true);if(current.value&&inline.value?.id===sourceId(current.value))inline.value=null;operation.value=null;dirty.value=false;visible.value=false;current.value=null;
  notice.value=result.amountCents!==intended?`该请求此前已处理；记录当前金额为 ${formatScaled(result.amountCents,100)} 元，请核对后再操作。`:result.stockAmountPending?'本次金额已确认；同批次仍有金额待补。':'金额已确认；相关库存、发放和归还金额已重新核对。';busy.value=false;await load()}catch(e){error.value=e instanceof Error?e.message:'提交失败。';conflict.value=e instanceof LabosError&&e.status===409;if(!op.uncertain)operation.value=null}finally{busy.value=false}}
onMounted(async()=>{await Promise.all([getMeta().then(m=>{meta.value=m}).catch(caught=>{error.value=caught instanceof Error?caught.message:'读取基础字典失败。'}),load()]);if(route.query.openingItemId!==undefined)await open(route.query.openingItemId,true);else if(route.query.receiptId!==undefined)await open(route.query.receiptId)})
</script>
<style scoped>.price-head{display:flex;justify-content:space-between;align-items:start;gap:12px}.price-head h1{margin:0;font-size:18px;font-weight:600}.price-head p{color:var(--labos-muted);font-size:12.5px;margin:4px 0 8px}.price-toolbar,.price-actions{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:8px 0}.price-toolbar .el-select{width:156px}.price-toolbar :deep(.el-select__wrapper){border-radius:9999px;background:var(--labos-surface-soft)}.price-toolbar :deep(.el-input__wrapper){border-radius:9999px;background:var(--labos-surface-subtle);box-shadow:0 0 0 1px transparent inset;padding-inline:14px}.price-toolbar span{color:var(--labos-muted);font-size:12px}.price-page :deep(.el-pagination){margin-top:10px;justify-content:flex-end}.price-page :deep(.el-alert){margin:8px 0}.return-review{margin:10px 0}.review-hint{color:var(--labos-muted);font-size:12.5px;line-height:1.5}.return-row{display:flex;flex-direction:column;align-items:start;gap:5px;padding:10px 0;border-bottom:1px solid var(--labos-border-subtle)}.return-row span{color:var(--labos-muted);font-size:12.5px}@media(max-width:767px){.price-head{flex-wrap:wrap}}</style>
