<template>
  <section class="labos-workspace incident-page" :aria-busy="loading || busy">
    <header class="incident-head"><div><h1>物资异常处理</h1><p>由物资负责人登记损坏、丢失，维修完成后确认回库；无需另设审批。</p></div><ElButton :disabled="locked" @click="router.push('/materials/inventory')">返回库存</ElButton></header>
    <ElAlert v-if="error && !editing" type="error" :closable="false" show-icon :title="error" /><ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <template v-if="!issue && !stock">
      <div class="incident-toolbar"><ElSelect v-model="state" aria-label="异常状态" :disabled="locked" @change="changeState"><ElOption label="待处理／未找回" value="open" /><ElOption label="全部异常" value="all" /></ElSelect><ElButton :loading="loading" :disabled="locked" @click="loadList">刷新</ElButton><span>共 {{ total }} 条</span></div>
      <div class="labos-table labos-record-table"><ArtTable :data="rows" :columns="incidentColumns" :loading="loading" :show-table-header="false" border empty-height="auto" empty-text="暂无异常记录" column-settings-key="material-incidents"
        :pagination="{ current: page, size: 20, total }" :pagination-options="{ layout: 'total, prev, pager, next', pagerCount: 5 }" @pagination:current-change="page = $event; loadList()">
        <template #actions="{ row }"><ElButton link type="primary" :disabled="locked" @click="loadIssue(row.issueId)">{{ row.openQtyM ? '查看处理' : '查看记录' }}</ElButton></template>
      </ArtTable></div>
    </template>
    <template v-else-if="stock">
      <div class="incident-toolbar"><ElButton :disabled="locked" @click="back">返回异常列表</ElButton><strong>{{ stock.name }} · {{ stock.spec }} · {{ stock.manufacturer || '厂家未填' }}</strong><ElButton :disabled="locked" @click="loadStock(stock.id)">刷新库存</ElButton><ElButton type="primary" :disabled="locked || !stock.active || !stock.regionId || stock.qtyM<=0" @click="openReport">登记损坏或丢失</ElButton></div>
      <ElAlert type="info" :closable="false" :title="`在库 ${formatScaled(stock.qtyM)} ${stock.unit}；登记后自动隔离，不会再次扣减。`" />
      <p>区域 {{ stock.regionName }} · 仓库 {{ warehouseName(stock.warehouse) }} · 批次 {{ stock.batch || '无批号' }} · 有效期 {{ stock.expiryDate || '未填写' }}</p>
    </template>
    <template v-else-if="issue">
      <div class="incident-toolbar"><ElButton :disabled="locked" @click="back">返回异常列表</ElButton><strong>{{ issue.stockIncident ? '库内异常隔离' : '领用单 #' + issue.id }} · {{ issue.snapshot?.name }} · {{ issue.snapshot?.spec }}</strong><ElButton :disabled="locked" @click="loadIssue(issue.id)">刷新记录</ElButton><ElButton v-if="issue.borrow && issue.status==='issued' && issue.borrowedQtyM>0" type="primary" :disabled="locked" @click="openReport">登记损坏或丢失</ElButton></div>
      <p>损坏待处理 {{ formatScaled(issue.damagedQtyM) }} · 丢失／报废 {{ formatScaled(issue.lostQtyM) }} · 已回库 {{ formatScaled(issue.returnedQtyM) }} {{ issue.snapshot?.unit }}</p>
      <ElAlert type="info" :closable="false" title="损坏或丢失不会重复扣库存；维修完成或实物找回后才回库，原异常记录会保留。" />
      <div class="labos-table labos-record-table"><ArtTable :data="reports" :columns="reportColumns" :show-table-header="false" border empty-height="auto" empty-text="该单暂无损坏或丢失记录" column-settings-key="material-incident-reports">
        <template #actions="{ row }"><ElButton v-if="row.openQtyM>0" link type="primary" :disabled="locked" @click="openResolve(row)">{{ row.kind==='damage' ? '维修 / 报废' : '找回入库' }}</ElButton><span v-else>已结束</span></template>
      </ArtTable></div>
      <details v-if="events.length" class="incident-history"><summary>查看处理流水（{{ events.length }}）</summary><ul><li v-for="event in events" :key="event.id">#{{ event.sequence }} · {{ kindName(event.kind) }} · {{ formatScaled(event.qtyM) }} {{ issue.snapshot?.unit }} · {{ event.actorName }} · {{ event.reason || '—' }}<span v-if="event.unitCodes?.length"> · {{ event.unitCodes.join('、') }}</span></li></ul></details>
    </template>
    <ElDialog v-model="editing" :title="mode==='resolve' ? (selectedReport?.kind==='damage' ? '处理损坏物资' : '找回物资入库') : '登记损坏或丢失'" width="min(620px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeEditor">
      <ElAlert v-if="error" type="error" :closable="false" :title="error" /><ElAlert v-if="pending?.uncertain" type="warning" :closable="false" title="提交结果待确认，请按原内容重试"><ElButton :loading="busy" @click="retry">原请求重试</ElButton></ElAlert>
      <p>{{ targetName }} · {{ targetSpec }} · {{ targetBatch || '无批号' }} · {{ targetManufacturer || '厂家未填' }}</p>
      <ElForm label-position="top" @submit.prevent="save"><ElFormItem v-if="mode==='resolve' && selectedReport?.kind!=='damage'" label="处理方式"><strong>找回并入库</strong></ElFormItem><ElFormItem v-else :label="mode==='resolve' ? '处理方式' : '异常类型'" required><ElSelect v-model="kind" :disabled="locked" :aria-label="mode==='resolve' ? '处理方式' : '异常类型'"><ElOption v-if="mode==='resolve'" label="维修完成并回库" value="repair" /><ElOption v-if="mode==='resolve'" label="无法维修，确认报废" value="writeoff" /><ElOption v-if="mode!=='resolve'" label="损坏待处理" value="damage" /><ElOption v-if="mode!=='resolve'" label="丢失" value="loss" /></ElSelect></ElFormItem>
        <ElFormItem label="数量" required><ElInput v-model="quantity" inputmode="decimal" aria-label="异常数量" :disabled="locked" /></ElFormItem><ElFormItem label="原因" required><ElInput v-model="reason" maxlength="500" aria-label="异常原因" :disabled="locked" /></ElFormItem>
        <ElFormItem v-if="unitTracked" label="单件码（每行一个）" required><ElInput v-model="unitCodes" type="textarea" aria-label="异常单件码" :disabled="locked" /><ElButton :icon="Camera" :disabled="locked" @click="scanner=true">扫描单件标签</ElButton></ElFormItem><p v-if="mode==='resolve' && selectedReport?.openUnitCodes?.length">待处理单件：{{ selectedReport.openUnitCodes.join('、') }}</p>
        <p v-if="mode==='resolve' && (kind==='repair' || kind==='found')">确认收到修复或找回的实物后才回库；金额按原发放比例处理，待补金额不会当作零价。</p><p v-else-if="kind==='loss' || kind==='writeoff'">请核实后登记；丢失或报废不会自动回库，找回时会另留纠正记录。</p>
      </ElForm>
      <template #footer><ElButton :disabled="locked" @click="closeEditor()">取消</ElButton><ElButton v-if="conflict" :disabled="locked" @click="refreshContext">读取最新记录</ElButton><ElButton type="primary" :disabled="locked || conflict" @click="save">确认登记</ElButton></template>
    </ElDialog><MaterialScanner v-if="scanner" v-model="scanner" @scanned="scanUnit" />
  </section>
</template>
<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Camera } from '@element-plus/icons-vue'
const MaterialScanner = defineAsyncComponent(() => import('@/components/labos/MaterialScanner.vue'))
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { getMeta } from '@/api/materials'
import { request, formatScaled, LabosError } from '@/api/labos-client'
import { localDate, materialId, mobileMaterialLabel, requiredText, scaledDecimal, sendWorkOperation, workOperation, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
const router=useRouter(),route=useRoute(),loading=ref(false),busy=ref(false),scanning=ref(false),error=ref(''),notice=ref(''),pending=ref<WorkOperation|null>(null),conflict=ref(false)
const locked=computed(()=>loading.value||busy.value||scanning.value||Boolean(pending.value?.uncertain)),rows=shallowRef<MaterialRecord[]>([]),total=ref(0),page=ref(1),state=ref('open'),warehouses=ref<MaterialRecord[]>([])
const issue=ref<MaterialRecord|null>(null),stock=ref<MaterialRecord|null>(null),events=ref<MaterialRecord[]>([]),editing=ref(false),scanner=ref(false),mode=ref<'report'|'resolve'>('report'),selectedReport=ref<MaterialRecord|null>(null)
const kind=ref('damage'),quantity=ref(''),reason=ref(''),unitCodes=ref(''),baseline=ref('')
const formState=()=>JSON.stringify([kind.value,quantity.value,reason.value,unitCodes.value])
const dirty=computed(()=>editing.value&&formState()!==baseline.value)
useUnsavedChanges({dirty,busy:computed(()=>busy.value||scanning.value),uncertain:computed(()=>Boolean(pending.value?.uncertain)),onBlocked:(m:string)=>{error.value=m}})
const reports=computed(()=>events.value.filter(e=>e.kind==='damage'||e.kind==='loss'||e.kind==='writeoff'))
const unitTracked=computed(()=>(stock.value?.trackingMode||issue.value?.trackingMode)==='unit')
const targetName=computed(()=>stock.value?.name||issue.value?.snapshot?.name||''),targetSpec=computed(()=>stock.value?.spec||issue.value?.snapshot?.spec||''),targetBatch=computed(()=>stock.value?.batch||issue.value?.batch||''),targetManufacturer=computed(()=>stock.value?.manufacturer||issue.value?.manufacturer||'')
const kindName=(k:string)=>({return:'归还',damage:'损坏',loss:'丢失',repair:'维修回库',writeoff:'报废',found:'找回入库'} as MaterialRecord)[k]||k
const warehouseName=(code:string)=>warehouses.value.find(x=>x.code===code)?.name||code
const kindColumn: ColumnOption = { prop: 'kind', label: '类型', minWidth: 72, formatter: row => kindName(row.kind) }
const qtyColumn: ColumnOption = { prop: 'qtyM', label: '登记量', width: 60, align: 'right', formatter: row => formatScaled(row.qtyM) }
const openQtyColumn: ColumnOption = { prop: 'openQtyM', label: '待处理量', width: 88, align: 'right', formatter: row => formatScaled(row.openQtyM) }
const actionsColumn = { prop: 'actions', label: '操作', width: 120, useSlot: true, className: 'labos-action-cell' }
const incidentColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 110, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 84, showOverflowTooltip: true },
  { prop: 'unit', label: '单位', width: 44 },
  { prop: 'batch', label: '批次', minWidth: 88, formatter: row => row.batch || '—' },
  { prop: 'manufacturer', label: '厂家', minWidth: 72, formatter: row => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', minWidth: 64 },
  kindColumn,
  { prop: 'source', label: '来源', minWidth: 92, formatter: row => row.stockIncident ? '库内隔离' : '领用单 #' + row.issueId },
  qtyColumn, openQtyColumn,
  { prop: 'reason', label: '原因', minWidth: 144, showOverflowTooltip: true },
  actionsColumn
]
const reportColumns: ColumnOption[] = [
  { ...kindColumn, width: 84 }, qtyColumn, { ...openQtyColumn, width: 74 },
  { prop: 'reason', label: '原因', minWidth: 150 },
  { prop: 'unitCodes', label: '单件码', minWidth: 170, formatter: row => (row.openUnitCodes || row.unitCodes || []).join('、') || '—' },
  { ...actionsColumn, width: 110 }
]
let alive=true,ticket=0
const messageOf=(e:unknown)=>e instanceof Error?e.message:'操作失败，请重试。'
async function loadList(){const t=++ticket;loading.value=true;error.value='';try{const d=await request<MaterialRecord>(`/api/materials/incidents?page=${page.value}&pageSize=20&state=${state.value}`);if(alive&&t===ticket){rows.value=d.items;total.value=d.total}}catch(e){if(alive&&t===ticket)error.value=messageOf(e)}finally{if(alive&&t===ticket)loading.value=false}}
async function fetchIssue(id:unknown){const n=materialId(id);const d=await request<MaterialRecord>(`/api/materials/incidents/issues/${n}`);if(!d.issue||!Array.isArray(d.events))throw Error('异常记录格式无效。');return d}
async function fetchStock(id:unknown){return request<MaterialRecord>(`/api/materials/incidents/stocks/${materialId(id)}`)}
async function loadIssue(id:unknown){if(locked.value)return;const t=++ticket;loading.value=true;error.value='';try{const d=await fetchIssue(id);if(alive&&t===ticket){stock.value=null;issue.value=d.issue;events.value=d.events}}catch(e){if(alive&&t===ticket)error.value=messageOf(e)}finally{if(alive&&t===ticket)loading.value=false}}
async function loadStock(id:unknown){if(locked.value)return;const t=++ticket;loading.value=true;error.value='';try{const d=await fetchStock(id);if(alive&&t===ticket){issue.value=null;events.value=[];stock.value=d}}catch(e){if(alive&&t===ticket)error.value=messageOf(e)}finally{if(alive&&t===ticket)loading.value=false}}
function changeState(){page.value=1;void loadList()}
async function back(){if(locked.value)return;issue.value=null;stock.value=null;events.value=[];await router.replace({path:'/materials/incidents'});await loadList()}
function openReport(){if(locked.value)return;mode.value='report';selectedReport.value=null;kind.value='damage';quantity.value=unitTracked.value&&stock.value&&route.query.unitCode?'1':'';reason.value='';unitCodes.value=unitTracked.value&&stock.value?String(route.query.unitCode||''):'';error.value='';conflict.value=false;baseline.value=formState();editing.value=true}
function openResolve(row:MaterialRecord){if(locked.value)return;mode.value='resolve';selectedReport.value=row;kind.value=row.kind==='damage'?'repair':'found';quantity.value=formatScaled(row.openQtyM);reason.value='';unitCodes.value=(row.openUnitCodes||[]).join('\n');error.value='';conflict.value=false;baseline.value=formState();editing.value=true}
function closeEditor(done?:()=>void){if(locked.value)return;if(dirty.value&&!window.confirm('放弃尚未保存的异常输入？'))return;editing.value=false;done?.()}
async function refreshContext(){if(locked.value)return;loading.value=true;error.value='';try{if(issue.value){const d=await fetchIssue(issue.value.id);issue.value=d.issue;events.value=d.events;if(mode.value==='resolve'){const fresh=d.events.find((e:MaterialRecord)=>e.id===selectedReport.value?.id);if(!fresh||fresh.openQtyM<=0)throw Error('该异常已无待处理数量，请关闭窗口后查看记录。');selectedReport.value=fresh}}else if(stock.value)stock.value=await fetchStock(stock.value.id);conflict.value=false;notice.value='已读取最新状态，请重新核对数量和实物，输入仍保留。'}catch(e){error.value=messageOf(e)}finally{loading.value=false}}
async function run(op:WorkOperation){busy.value=true;error.value='';notice.value='';pending.value=op;try{const d=await sendWorkOperation<MaterialRecord>(op);if(!d||!Number.isSafeInteger(d.eventId)){op.uncertain=true;throw Error('响应无效，请按原内容重试并核对记录。')}const fromStock=Boolean(stock.value),id=fromStock?d.issueId:issue.value?.id;if(!Number.isSafeInteger(id)){op.uncertain=true;throw Error('记录编号无效，请按原内容重试。')}pending.value=null;editing.value=false;conflict.value=false;stock.value=null;busy.value=false;if(fromStock)await router.replace({path:'/materials/incidents',query:{issueId:String(id)}});await loadIssue(id);notice.value='异常处理已保存，请核对实物及记录。'}catch(e){error.value=messageOf(e);conflict.value=e instanceof LabosError&&e.status===409;if(!op.uncertain&&!(e instanceof LabosError&&e.uncertain))pending.value=null}finally{busy.value=false}}
function retry(){if(pending.value?.uncertain)void run(pending.value)}
function save(){try{const n=scaledDecimal(quantity.value,3,'数量');const limit=mode.value==='resolve'?selectedReport.value?.openQtyM:stock.value?.qtyM ?? issue.value?.borrowedQtyM;if(!Number.isSafeInteger(limit)||n>limit)throw Error('数量超过当前可处理数量，请刷新后核对。');const why=requiredText(reason.value,'原因',500);if(/[\x00-\x1f\x7f]/.test(why))throw Error('原因请使用单行文字。');const codes=unitCodes.value.split(/\s+/).filter(Boolean);if(new Set(codes).size!==codes.length||codes.length>1000)throw Error('单件码重复或超过1000件。');if(unitTracked.value?(n%1000!==0||codes.length!==n/1000):codes.length>0)throw Error('逐件物资的单件码数量须与处理数量一致。');if(mode.value==='resolve'&&unitTracked.value&&codes.some(code=>!selectedReport.value?.openUnitCodes?.includes(code)))throw Error('单件码不属于该待处理记录。');
 let path:string,body:MaterialRecord={kind:kind.value,quantity:quantity.value,reason:why,unitCodes:codes};if(mode.value==='resolve'){if(!issue.value||!selectedReport.value)throw Error('异常记录不存在。');path=`/api/materials/incidents/issues/${materialId(issue.value.id)}/reports/${materialId(selectedReport.value.id)}/resolve`;body={...body,version:issue.value.version,...(['repair','found'].includes(kind.value)?{date:localDate()}:{})}}else if(stock.value){path='/api/materials/incidents/stock/report';body={...body,stockId:stock.value.id,stockVersion:stock.value.version}}else{if(!issue.value)throw Error('领用记录不存在。');path=`/api/materials/incidents/issues/${materialId(issue.value.id)}/report`;body={...body,version:issue.value.version}}void run(workOperation(path,body,true))}catch(e){error.value=messageOf(e)}}
async function scanUnit(raw:string){if(locked.value||!editing.value||!unitTracked.value)return;scanning.value=true;error.value='';try{const mobile=mobileMaterialLabel(raw);let code=raw;if(mobile){if(mobile.kind!=='unit')throw Error('请扫描单件标签。');const item=await request<MaterialRecord>(`/api/lab/public-borrow/items/unit/${mobile.code}`);code=String(item.unitCode||'');if(!code)throw Error('标签未返回单件码。')}const found=await request<MaterialRecord>('/api/materials/scan/resolve',{method:'POST',body:JSON.stringify({code})});const target=stock.value?.id||issue.value?.stockId;if(found.kind!=='unit'||found.unit?.stockId!==target)throw Error('单件不属于当前库存批次。');const expected=mode.value==='resolve'?(selectedReport.value?.kind==='damage'?'damaged':'lost'):stock.value?'in_stock':'issued';if(found.unit.status!==expected)throw Error('该单件当前状态不符合本次操作。');const list=unitCodes.value.split(/\s+/).filter(Boolean);if(list.includes(found.unit.code))throw Error('该单件码已添加。');list.push(found.unit.code);unitCodes.value=list.join('\n')}catch(e){error.value=messageOf(e)}finally{scanning.value=false}}
onMounted(async()=>{const metaTask=getMeta().then(m=>{if(alive)warehouses.value=m.warehouses}).catch(()=>{/* Main requests show access errors. */});if(route.query.issueId)await Promise.all([metaTask,loadIssue(route.query.issueId)]);else if(route.query.stockId){await Promise.all([metaTask,loadStock(route.query.stockId)]);if(stock.value?.active&&stock.value?.qtyM>0)openReport()}else await Promise.all([metaTask,loadList()])})
onBeforeUnmount(()=>{alive=false;ticket++})
</script>
<style scoped>.incident-head{display:flex;justify-content:space-between;align-items:start;gap:12px}.incident-head h1{margin:0;font-size:18px;font-weight:600}.incident-head p{color:var(--labos-muted);font-size:12.5px;margin:4px 0 8px}.incident-toolbar{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin:8px 0}.incident-toolbar .el-select{width:156px}.incident-toolbar :deep(.el-select__wrapper){border-radius:9999px;background:var(--labos-surface-soft)}.incident-page :deep(.el-pagination){justify-content:flex-end;margin-top:10px}.incident-page :deep(.el-alert){margin:8px 0}.incident-history{margin:12px 0;line-height:1.7}@media(max-width:767px){.incident-head{flex-wrap:wrap}}</style>
