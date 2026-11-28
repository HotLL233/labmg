<template>
  <section class="labos-workspace price-page" :aria-busy="loading || busy">
    <header class="price-head"><div><h1>入库金额</h1><p>金额待补不影响库存与借还；确认金额后，系统按原流水核对并更正相关金额。</p></div><ElButton @click="router.push('/materials/acceptance')">返回验收</ElButton></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <div class="price-toolbar"><ElSelect v-model="state" aria-label="金额状态" @change="changeState"><ElOption label="待补金额" value="pending" /><ElOption label="已确认" value="confirmed" /><ElOption label="全部" value="all" /></ElSelect><ElButton :loading="loading" :disabled="busy || uncertain" @click="load">刷新</ElButton><span>共 {{ total }} 条</span></div>
    <div class="labos-table labos-record-table"><ArtTable :data="rows" :loading="loading" :show-table-header="false" border empty-height="auto" empty-text="暂无符合条件的入库记录"
      :pagination="{ current: page, size: 20, total }" :pagination-options="{ layout: 'total, prev, pager, next', pagerCount: 5 }" @pagination:current-change="changePage">
      <ElTableColumn prop="name" label="物资名称" min-width="114" class-name="labos-name-cell" />
      <ElTableColumn prop="spec" label="规格" min-width="90" show-overflow-tooltip />
      <ElTableColumn label="数量" width="60" align="right"><template #default="{ row }">{{ formatScaled(row.qtyM) }}</template></ElTableColumn>
      <ElTableColumn prop="unit" label="单位" width="44" />
      <ElTableColumn label="来源" width="74"><template #default="{ row }">{{ row.sourceKind === 'opening' ? '期初' : row.sourceKind === 'supplement' ? '存量补录' : '验收' }}</template></ElTableColumn>
      <ElTableColumn label="明细号" width="64"><template #default="{ row }">{{ row.openingItemId || row.receiptId }}</template></ElTableColumn>
      <ElTableColumn label="单据" min-width="100"><template #default="{ row }">{{ row.requestNo || row.requestTitle || '—' }}</template></ElTableColumn>
      <ElTableColumn label="批次" min-width="90"><template #default="{ row }">{{ row.batch || '—' }}</template></ElTableColumn>
      <ElTableColumn label="厂家" min-width="72"><template #default="{ row }">{{ row.manufacturer || '—' }}</template></ElTableColumn>
      <ElTableColumn label="金额状态" width="72"><template #default="{ row }"><ElTag size="small" :type="row.state === 'pending' ? 'warning' : 'success'">{{ row.state === 'pending' ? '待补' : '已确认' }}</ElTag></template></ElTableColumn>
      <ElTableColumn label="金额（元）" width="86" align="right"><template #default="{ row }">{{ row.state === 'pending' ? '—' : formatScaled(row.amountCents,100) }}</template></ElTableColumn>
      <ElTableColumn label="操作" width="150" class-name="labos-action-cell"><template #default="{ row }"><div class="labos-row-actions"><ElButton link type="primary" :disabled="busy || uncertain" @click="open(row.openingItemId || row.receiptId, Boolean(row.openingItemId))">{{ row.state === 'pending' ? '补填金额' : '更正金额' }}</ElButton><ElButton link :disabled="busy || uncertain" @click="row.openingItemId ? router.push({ path: '/materials/tools', query: { mode: 'openings', id: row.openingId } }) : router.push(`/materials/requests/${row.requestId}/workbench`)">{{ row.openingItemId ? '查看单据' : '查看申报' }}</ElButton></div></template></ElTableColumn>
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
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import { formatScaled, LabosError, request } from '@/api/labos-client'
import { materialId, requiredText, scaledDecimal, sendWorkOperation, workOperation, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
const route=useRoute(),router=useRouter(),rows=ref<MaterialRecord[]>([]),total=ref(0),page=ref(1),state=ref('pending')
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
useUnsavedChanges({dirty:()=>visible.value&&dirty.value,busy,uncertain,onBlocked:message=>{error.value=message}})
async function load(){if(loading.value||busy.value||uncertain.value)return;loading.value=true;error.value='';try{const data=await request<{items:MaterialRecord[];total:number}>(`/api/lab/materials/prices?page=${page.value}&pageSize=20&state=${state.value}`);rows.value=data.items;total.value=data.total}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}finally{loading.value=false}}
function changeState(){if(busy.value||uncertain.value)return;page.value=1;void load()}
function changePage(value:number){if(busy.value||uncertain.value)return;page.value=value;void load()}
async function open(id:unknown, opening=false){if(busy.value||uncertain.value)return;error.value='';try{const data=await request<MaterialRecord>(pricePath(id,opening));current.value=data;amount.value=data.state==='confirmed'?formatScaled(data.amountCents,100):'';reason.value='';conflict.value=false;dirty.value=false;operation.value=null;returnRows.value=null;previewResult.value=null;acknowledged.value=false;visible.value=true}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}}
async function refreshCurrent(){if(!current.value||busy.value||uncertain.value)return;try{current.value=await request<MaterialRecord>(currentPath());conflict.value=false;returnRows.value=null;previewResult.value=null;acknowledged.value=false;error.value='';notice.value='已读取最新版本，请核对金额后再次确认。'}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}}
function canClose(){return !busy.value&&!uncertain.value&&(!dirty.value||window.confirm('金额尚未确认，确定放弃输入？'))}
function closeDialog(done:()=>void){if(canClose()){dirty.value=false;done()}}
function cancel(){if(canClose()){dirty.value=false;visible.value=false}}
async function submit(){if(!current.value||busy.value||operation.value)return;try{const body=bodyForPreview();if(hasReturns.value&&(!previewResult.value||!acknowledged.value))throw Error('请先预演并确认已核实退库金额。');const why=requiredText(reason.value,'确认或更正原因',1000);operation.value=workOperation(currentPath(),{...body,reason:why},true);await run()}catch(e){error.value=e instanceof Error?e.message:'提交失败。'}}
async function run(){const op=operation.value;if(!op||busy.value)return;busy.value=true;error.value='';try{const result=await sendWorkOperation<MaterialRecord>(op);if(result.state!=='confirmed'||!Number.isSafeInteger(result.amountCents)||typeof result.stockAmountPending!=='boolean'){op.uncertain=true;throw new Error('服务器返回的金额状态无效，请按原内容重试并核对记录。')}
  const intended=scaledDecimal(JSON.parse(op.body).amount,2,'实际总金额',true);operation.value=null;dirty.value=false;visible.value=false;current.value=null;
  notice.value=result.amountCents!==intended?`该请求此前已处理；记录当前金额为 ${formatScaled(result.amountCents,100)} 元，请核对后再操作。`:result.stockAmountPending?'本次金额已确认；同批次仍有金额待补。':'金额已确认；相关库存、发放和归还金额已重新核对。';busy.value=false;await load()}catch(e){error.value=e instanceof Error?e.message:'提交失败。';conflict.value=e instanceof LabosError&&e.status===409;if(!op.uncertain)operation.value=null}finally{busy.value=false}}
onMounted(async()=>{await load();if(route.query.openingItemId!==undefined)await open(route.query.openingItemId,true);else if(route.query.receiptId!==undefined)await open(route.query.receiptId)})
</script>
<style scoped>.price-head{display:flex;justify-content:space-between;align-items:start;gap:16px}.price-head h1{margin:0;font-size:21px}.price-head p{color:var(--el-text-color-secondary);margin:8px 0 16px}.price-toolbar,.price-actions{display:flex;align-items:center;gap:10px;flex-wrap:wrap;margin:14px 0}.price-toolbar .el-select{width:170px}.price-toolbar span{color:var(--el-text-color-secondary)}.price-page :deep(.el-pagination){margin-top:14px;justify-content:flex-end}.price-page :deep(.el-alert){margin:10px 0}.return-review{margin:12px 0}.review-hint{color:var(--el-text-color-secondary);font-size:13px;line-height:1.5}.return-row{display:flex;flex-direction:column;align-items:start;gap:5px;padding:10px 0;border-bottom:1px solid var(--el-border-color-lighter)}.return-row span{color:var(--el-text-color-secondary);font-size:13px}@media(max-width:767px){.price-head{flex-wrap:wrap}}</style>
