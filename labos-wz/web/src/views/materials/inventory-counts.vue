<template>
  <section class="labos-workspace count-page" :aria-busy="loading || busy">
    <header class="count-head"><div><h1>库存盘点</h1><p>先选择批次建立盘点单，再填写实盘；确认时系统核对所有批次版本并一次性登记差异。</p></div><ElButton :disabled="locked" @click="router.push('/materials/inventory')">返回库存</ElButton></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <ElAlert v-if="pending?.uncertain" type="warning" :closable="false" title="上次提交结果待确认，请按原内容重试，切勿另建操作。"><ElButton :loading="busy" @click="retry">原请求重试</ElButton></ElAlert>
    <template v-if="!current">
      <div class="count-toolbar"><ElButton type="primary" :disabled="locked" @click="openPicker(false)">新建盘点单</ElButton><ElButton :loading="loading" :disabled="locked" @click="loadList">刷新</ElButton><span>共 {{ total }} 条</span></div>
      <div class="labos-table labos-record-table">
        <ArtTable :data="sheets" :loading="loading" row-key="id" :show-table-header="false" border empty-height="auto" empty-text="暂无盘点单">
          <ElTableColumn prop="title" label="盘点单" min-width="136" class-name="labos-name-cell" />
          <ElTableColumn prop="id" label="编号" width="60" />
          <ElTableColumn label="状态" min-width="70"><template #default="{ row }">{{ statusName(row.status) }}</template></ElTableColumn>
          <ElTableColumn prop="lineCount" label="总项数" width="64" align="right" />
          <ElTableColumn prop="countedCount" label="已填写" width="64" align="right" />
          <ElTableColumn prop="creatorName" label="创建人" min-width="78" />
          <ElTableColumn prop="createdAt" label="创建时间" min-width="146"><template #default="{ row }">{{ countDateTime(row.createdAt) }}</template></ElTableColumn>
          <ElTableColumn label="操作" width="76" class-name="labos-action-cell"><template #default="{ row }"><div class="labos-row-actions"><ElButton link type="primary" :disabled="locked" @click="openSheet(row.id)">查看</ElButton></div></template></ElTableColumn>
        </ArtTable>
        <ElPagination v-if="total > 20 || page > 1" v-model:current-page="page" :disabled="locked" :page-size="20" :pager-count="5" :total="total" layout="total, prev, pager, next" @current-change="loadList" />
      </div>
    </template>
    <template v-else>
      <div class="count-toolbar"><ElButton :disabled="locked" @click="back">返回盘点列表</ElButton><strong>{{ current.title }} · {{ statusName(current.status) }} · v{{ current.version }}</strong><span class="labos-count">已实盘 {{ current.lines.filter((line: Row) => line.countedQtyM !== null).length }} / {{ current.lines.length }} 项</span><ElButton :disabled="locked" @click="openSheet(current.id)">刷新单据</ElButton><template v-if="current.status==='draft'"><ElButton :disabled="locked || current.lines.length>=200" @click="openPicker(true)">追加批次</ElButton><ElButton type="primary" :disabled="locked || current.lines.some((line: Row) => line.countedQtyM === null)" @click="submit">确认盘点并入账</ElButton><ElButton type="danger" plain :disabled="locked" @click="cancel">作废盘点单</ElButton></template></div>
      <ElAlert type="info" :closable="false" title="盘点快照与当前库存不一致时，请刷新对应明细并重新实盘；无差异也会保留盘点记录。" />
      <div class="labos-table labos-record-table">
        <ArtTable :data="current.lines" row-key="id" :show-table-header="false" border empty-height="auto" empty-text="暂无盘点明细">
          <ElTableColumn v-for="col in stockColumns" :key="col.prop" v-bind="col" />
          <ElTableColumn label="账面量" width="60" align="right"><template #default="{ row }">{{ formatScaled(row.bookQtyM) }}</template></ElTableColumn>
          <ElTableColumn label="实盘量" width="64" align="right"><template #default="{ row }">{{ row.countedQtyM === null ? '未填' : formatScaled(row.countedQtyM) }}</template></ElTableColumn>
          <ElTableColumn label="差异金额" width="78" align="right"><template #default="{ row }">{{ row.amountCents === null ? '—' : formatScaled(row.amountCents, 100) }}</template></ElTableColumn>
          <ElTableColumn label="状态" min-width="90"><template #default="{ row }"><ElTag v-if="row.currentStockVersion !== row.stockVersion && current.status === 'draft'" type="warning" size="small">库存已变化</ElTag><span v-else>{{ row.countedQtyM === null ? '待盘点' : row.adjustmentId ? '已入账' : current.status === 'completed' ? '无差异' : '已填写' }}</span></template></ElTableColumn>
          <ElTableColumn prop="reason" label="原因" min-width="72" show-overflow-tooltip />
          <ElTableColumn v-if="current.status === 'draft'" label="操作" width="144" class-name="labos-action-cell"><template #default="{ row }"><div class="labos-row-actions"><ElButton link type="primary" :disabled="locked" @click="edit(row)">填写</ElButton><ElButton v-if="row.currentStockVersion !== row.stockVersion" link :disabled="locked" @click="refresh(row)">刷新快照</ElButton><LabosRowMenu :disabled="locked"><ElDropdownItem v-if="row.currentStockVersion === row.stockVersion" @click="refresh(row)">刷新快照</ElDropdownItem><ElDropdownItem class="labos-danger-action" :disabled="current.lines.length <= 1" @click="remove(row)">移除</ElDropdownItem></LabosRowMenu></div></template></ElTableColumn>
        </ArtTable>
      </div>
    </template>
    <ElDialog v-model="picking" :title="adding ? '追加盘点批次' : '新建盘点单'" class="labos-fit-dialog count-picker-dialog" width="min(960px, calc(100% - 24px))" align-center :close-on-click-modal="false" :before-close="closePicker">
      <ElAlert v-if="error" type="error" :closable="false" :title="error" /><ElAlert v-if="pending?.uncertain" type="warning" :closable="false" title="提交结果待确认，请按原内容重试"><ElButton :loading="busy" @click="retry">原请求重试</ElButton></ElAlert>
      <ElForm label-position="top" @submit.prevent="searchStock"><ElFormItem v-if="!adding" label="盘点主题" required><ElInput v-model="title" maxlength="200" aria-label="盘点主题" :disabled="locked" /></ElFormItem><div class="count-toolbar"><ElInput v-model="search" placeholder="物资名称、编码或规格" aria-label="搜索批次" /><ElButton :disabled="locked" native-type="submit">查询</ElButton></div><p class="count-selection" role="status">已选 {{ selected.length }} 项 · 每单最多 200 项</p></ElForm>
      <div class="labos-table labos-record-table labos-checklist count-candidates" role="region" aria-label="候选批次" tabindex="0">
        <ArtTable ref="pickerTable" :data="stocks" :loading="stockLoading" row-key="id" border :show-table-header="false" empty-height="auto" @selection-change="selected = $event">
          <ElTableColumn type="selection" :selectable="(row: Row) => row.active && row.regionId && (!adding || !current?.lines.some((line: Row) => line.stockId === row.id))" :reserve-selection="true" width="44" />
          <ElTableColumn v-for="col in stockColumns" :key="col.prop" v-bind="col" />
          <ElTableColumn prop="location" label="库位" min-width="88" show-overflow-tooltip />
          <ElTableColumn label="在库" width="60" align="right"><template #default="{ row }">{{ formatScaled(row.qtyM) }}</template></ElTableColumn>
        </ArtTable>
      </div>
      <ElPagination v-if="stockTotal > 50 || stockPage > 1" v-model:current-page="stockPage" :disabled="locked" :page-size="50" :pager-count="5" :total="stockTotal" layout="prev, pager, next" @current-change="loadStocks" />
      <template #footer><ElButton :disabled="locked" @click="closePicker()">取消</ElButton><ElButton type="primary" :disabled="locked || !selected.length || selected.length+(adding ? (current?.lines.length || 0) : 0)>200" @click="create">{{ adding ? '追加批次' : '创建盘点单' }}</ElButton></template>
    </ElDialog>
    <ElDialog v-model="editing" title="填写实盘" width="min(600px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeEditor">
      <ElAlert v-if="error" type="error" :closable="false" :title="error" /><ElAlert v-if="pending?.uncertain" type="warning" :closable="false" title="提交结果待确认，请按原内容重试"><ElButton :loading="busy" @click="retry">原请求重试</ElButton></ElAlert>
      <p>{{ editRow?.name }} · {{ editRow?.spec }} · {{ editRow?.batch || '无批号' }} · {{ editRow?.manufacturer || '厂家未填' }} · {{ editRow?.regionName }} · {{ warehouseName(editRow?.warehouse) }} · {{ editRow?.expiryDate || '无有效期' }}</p><p>账面 {{ formatScaled(editRow?.bookQtyM) }} {{ editRow?.unit }}；{{ differenceText }}</p>
      <ElForm label-position="top" @submit.prevent="saveLine"><ElFormItem label="实盘数量" required><ElInput v-model="counted" aria-label="实盘数量" :disabled="locked" /></ElFormItem><template v-if="difference !== null && difference !== 0"><ElFormItem label="差异含税总金额（元）" required><ElInput v-model="amount" aria-label="差异含税总金额（元）" :disabled="locked" /></ElFormItem><ElFormItem label="差异原因" required><ElInput v-model="reason" type="textarea" maxlength="1000" aria-label="差异原因" :disabled="locked" /></ElFormItem><ElFormItem v-if="editRow?.trackingMode==='unit' && difference<0" label="盘亏单件码（每行一个）" required><ElInput v-model="unitCodes" type="textarea" aria-label="盘亏单件码" :disabled="locked" /></ElFormItem><p>差异金额须实际核定，未知金额不要填零冒充。逐件盘盈须先核对借还及单件身份。</p></template></ElForm>
      <template #footer><ElButton :disabled="locked" @click="closeEditor()">取消</ElButton><ElButton type="primary" :disabled="locked" @click="saveLine">保存实盘</ElButton></template>
    </ElDialog>
  </section>
</template>
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
import { formatScaled, LabosError } from '@/api/labos-client'
import { materialApi, materialQuery, type Row } from '@/api/material-tools'
import { getMeta } from '@/api/materials'
import { localDate, scaledDecimal, requiredText, workOperation, sendWorkOperation, type WorkOperation } from '@/api/material-workbench'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
const router=useRouter(),loading=ref(false),stockLoading=ref(false),busy=ref(false),error=ref(''),notice=ref(''),pending=ref<WorkOperation|null>(null)
const locked=computed(()=>busy.value||loading.value||stockLoading.value||Boolean(pending.value?.uncertain)),current=ref<Row|null>(null),sheets=ref<Row[]>([]),total=ref(0),page=ref(1),warehouses=ref<Row[]>([])
const picking=ref(false),adding=ref(false),editing=ref(false),pickerTable=ref<any>(),title=ref(''),search=ref(''),stockPage=ref(1),stockTotal=ref(0),stocks=ref<Row[]>([]),selected=ref<Row[]>([])
const editRow=ref<Row|null>(null),counted=ref(''),amount=ref(''),reason=ref(''),unitCodes=ref(''),editBaseline=ref('')
const editState=()=>JSON.stringify([counted.value,amount.value,reason.value,unitCodes.value])
const dirty=computed(()=>(editing.value&&editState()!==editBaseline.value)||(picking.value&&selected.value.length>0))
useUnsavedChanges({dirty,busy,uncertain:computed(()=>Boolean(pending.value?.uncertain)),onBlocked:(m:string)=>{error.value=m}})
const warehouseName=(code:string)=>warehouses.value.find(row=>row.code===code)?.name || code
function countDateTime(value: string | null) {
  return value ? value.replace('T', ' ').slice(0, 19) : '—'
}
const stockColumns = [
  { prop: 'name', label: '物资名称', minWidth: 104, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 80, showOverflowTooltip: true },
  { prop: 'unit', label: '单位', width: 44 },
  { prop: 'batch', label: '批次', minWidth: 88, formatter: (row: Row) => row.batch || '—' },
  { prop: 'manufacturer', label: '厂家', minWidth: 72, formatter: (row: Row) => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', minWidth: 62 },
  { prop: 'warehouse', label: '仓库', minWidth: 60, formatter: (row: Row) => warehouseName(row.warehouse) },
  { prop: 'expiryDate', label: '有效期', width: 94, formatter: (row: Row) => row.expiryDate || '—' }
]
const statusName=(value:string)=>({draft:'盘点中',completed:'已完成',cancelled:'已作废'} as Row)[value]||value
const difference=computed<number|null>(()=>{try{return scaledDecimal(counted.value,3,'实盘数量',true)-Number(editRow.value?.bookQtyM)}catch{return null}})
const differenceText=computed(()=>difference.value===null?'请输入实盘数量':difference.value===0?'无差异':`${difference.value>0?'盘盈':'盘亏'} ${formatScaled(Math.abs(difference.value))} ${editRow.value?.unit || ''}`)
let alive=true,readTicket=0,stockTicket=0
const errorText=(e:unknown)=>e instanceof Error?e.message:'读取失败'
async function loadList(){const ticket=++readTicket;loading.value=true;error.value='';try{const data=await materialApi<Row>(`/inventory-counts?page=${page.value}&pageSize=20`);if(alive&&ticket===readTicket){sheets.value=data.items;total.value=data.total}}catch(e){if(alive&&ticket===readTicket)error.value=errorText(e)}finally{if(alive&&ticket===readTicket)loading.value=false}}
async function openSheet(id:number){if(locked.value)return;const ticket=++readTicket;loading.value=true;error.value='';try{const data=await materialApi<Row>(`/inventory-counts/${id}`);if(alive&&ticket===readTicket)current.value=data}catch(e){if(alive&&ticket===readTicket)error.value=errorText(e)}finally{if(alive&&ticket===readTicket)loading.value=false}}
async function back(){if(locked.value)return;current.value=null;await loadList()}
async function loadStocks(){const ticket=++stockTicket;stockLoading.value=true;error.value='';try{const data=await materialQuery('/stock/batches',{detail:1,page:stockPage.value,pageSize:50,q:search.value});if(alive&&ticket===stockTicket){stocks.value=data.items;stockTotal.value=data.total}}catch(e){if(alive&&ticket===stockTicket)error.value=errorText(e)}finally{if(alive&&ticket===stockTicket)stockLoading.value=false}}
async function openPicker(append:boolean){adding.value=append;title.value=`库存盘点 ${localDate()}`;search.value='';stockPage.value=1;selected.value=[];picking.value=true;await loadStocks();pickerTable.value?.elTableRef?.clearSelection()}
function searchStock(){stockPage.value=1;void loadStocks()}
function closePicker(done?:()=>void){if(locked.value)return;if(selected.value.length&&!window.confirm('放弃已选择的批次？'))return;picking.value=false;done?.()}
function edit(row:Row){editRow.value=row;counted.value=row.countedQtyM===null?'':formatScaled(row.countedQtyM);amount.value=row.amountCents===null?'':formatScaled(row.amountCents,100);reason.value=row.reason||'';unitCodes.value=(row.unitCodes||[]).join('\n');editBaseline.value=editState();editing.value=true}
function closeEditor(done?:()=>void){if(locked.value)return;if(dirty.value&&!window.confirm('放弃尚未保存的实盘输入？'))return;editing.value=false;done?.()}
async function run(op:WorkOperation){busy.value=true;error.value='';notice.value='';pending.value=op;try{const result=await sendWorkOperation<Row>(op);if(!result||!Number.isSafeInteger(result.id)||!Array.isArray(result.lines)){op.uncertain=true;throw new Error('响应无效，请按原内容重试并核对单据。')}current.value=result;pending.value=null;editing.value=false;picking.value=false;notice.value=result.status==='completed'?'盘点已确认，差异已入账，无差异明细已留存。':'盘点单已保存。'}catch(e){error.value=e instanceof Error?e.message:'操作失败';if(!op.uncertain&&!(e instanceof LabosError&&e.uncertain))pending.value=null}finally{busy.value=false}}
function retry(){if(pending.value?.uncertain)void run(pending.value)}
function create(){try{const ids=selected.value.map(r=>r.id);if(!ids.length||ids.length+(adding.value?(current.value?.lines.length||0):0)>200)throw Error('盘点单须包含1至200个批次。');if(adding.value){if(!current.value)throw Error('盘点单不存在，请刷新。');void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/lines`,{version:current.value.version,stockIds:ids},true))}else void run(workOperation('/api/materials/inventory-counts',{title:requiredText(title.value,'盘点主题',200),stockIds:ids},true))}catch(e){error.value=(e as Error).message}}
function saveLine(){try{if(!current.value||!editRow.value||difference.value===null)throw Error('请输入有效的实盘数量。');const d=difference.value;if(editRow.value.trackingMode==='unit'&&(d%1000!==0||d>0))throw Error('逐件数量须为整数；盘盈请先核对借还及单件码。');const codes=editRow.value.trackingMode==='unit'&&d<0?unitCodes.value.split(/\s+/).filter(Boolean):[];if(new Set(codes).size!==codes.length||codes.length>1000)throw Error('单件码重复或超过1000件。');void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/lines/${editRow.value.id}`,{version:current.value.version,countedQuantity:counted.value,...(d!==0?{amount:requiredText(amount.value,'差异金额',30),reason:requiredText(reason.value,'差异原因',1000)}:{}),unitCodes:codes},true,'PUT'))}catch(e){error.value=(e as Error).message}}
function remove(row:Row){if(!current.value||!window.confirm(`移除 ${row.name} · ${row.batch || '无批号'}？该明细已填写的实盘数据将一并删除。`))return;void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/lines/${row.id}/remove`,{version:current.value.version},true))}
function refresh(row:Row){if(!current.value||!window.confirm('刷新后将清除该明细已填写的实盘和差异，请重新盘点。继续吗？'))return;void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/lines/${row.id}/refresh`,{version:current.value.version},true))}
function submit(){if(!current.value||!window.confirm('确认各批次已完成实盘？差异将一次性入账。'))return;void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/submit`,{version:current.value.version,date:localDate()},true))}
function cancel(){if(!current.value||!window.confirm('作废后不可继续填写；未提交的差异不会入账。继续吗？'))return;void run(workOperation(`/api/materials/inventory-counts/${current.value.id}/cancel`,{version:current.value.version},true))}
onMounted(async()=>{try{const meta=await getMeta();if(alive)warehouses.value=meta.warehouses}catch{/* List reports its own access/network error. */}if(alive)await loadList()})
onBeforeUnmount(()=>{alive=false;readTicket++;stockTicket++})
</script>
<style scoped>.count-head{display:flex;justify-content:space-between;align-items:start;gap:8px}.count-head h1{margin:0;font-size:18px}.count-head p{color:var(--el-text-color-secondary);margin:4px 0}.count-toolbar{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:8px 0}.count-toolbar .el-input{flex:0 1 260px;min-width:130px;width:auto}.count-toolbar .el-button{margin-left:0}.count-page :deep(.el-alert){margin:8px 0}@media(max-width:767px){.count-head{flex-wrap:wrap}.count-toolbar .el-input{flex:1}}</style>
