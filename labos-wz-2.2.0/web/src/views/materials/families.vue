<template>
  <section class="labos-workspace family-page" :aria-busy="loading || busy">
    <header class="family-head"><div><h1>按品种汇总库存</h1><p>同类物资按品种查看；不同规格、厂家和批次仍分别记录，领用时选择实际库存。</p></div><div class="family-actions"><ElButton @click="router.push('/materials/inventory')">返回批次库存</ElButton><ElButton v-if="meta?.capabilities.manageCatalog" type="primary" plain @click="openManager">管理品种关联</ElButton></div></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <ElAlert v-if="uncertain" type="warning" :closable="false" title="本次关联操作结果待确认，请按原内容重试，不要重新提交。"><ElButton type="primary" :disabled="busy" @click="runPending">按原内容重试</ElButton></ElAlert>
    <div class="family-filter"><ElInput v-model="q" clearable placeholder="搜索品种、名称、规格、编码或厂家" aria-label="搜索品种库存" @keyup.enter="search" /><ElSelect v-model="region" clearable placeholder="全部区域" aria-label="归属区域"><ElOption v-for="r in regions" :key="r.id" :value="String(r.id)" :label="r.name" /></ElSelect><ElButton type="primary" :loading="loading" @click="search">查询</ElButton><ElButton :disabled="loading" @click="reset">重置</ElButton></div>
    <p class="family-hint">搜索匹配任一规格或厂家后，展示该品种在当前区域范围内的全部批次；在库数量按单位分别汇总。</p>
    <p v-if="!loading && !groups.length" class="family-empty">暂无符合条件的库存。</p>
    <div v-loading="loading" class="family-list"><article v-for="group in groups" :key="group.id" class="family-card">
      <div class="family-card-head"><div><strong>{{ group.name }}</strong><ElTag v-if="!group.familyId" size="small" type="info">未归组</ElTag><span class="family-summary">{{ group.variantCount }}种在库规格 · {{ group.batchCount }}条库存</span><div class="family-quantities"><span v-for="quantity in group.quantities" :key="quantity.unit">{{ formatScaled(quantity.qtyM) }} {{ quantity.unit }}</span></div></div><ElButton link type="primary" @click="toggle(group)">{{ expanded.includes(group.id) ? '收起批次' : '展开批次' }}</ElButton></div>
      <div v-if="expanded.includes(group.id)" class="family-details labos-table labos-record-table">
        <p v-if="details[group.id]?.error" role="alert" class="labos-error">{{ details[group.id].error }}</p>
        <ArtTable :data="details[group.id]?.items || []" :columns="batchColumns" :loading="details[group.id]?.loading" row-key="id" border :show-table-header="false" empty-height="auto" empty-text="暂无库存明细" column-settings-key="material-family-batches">
          <template #name="{ row }"><ElButton link type="primary" class="labos-name" @click="openStock(row)">{{ row.name }}</ElButton></template>
          <template #qtyM="{ row }"><strong>{{ formatScaled(row.qtyM) }}</strong></template>
          <template #actions="{ row }"><div class="labos-row-actions"><ElButton v-if="meta?.capabilities.createIssue && row.qtyM > 0" link type="primary" @click="openIssue(row)">领用</ElButton></div></template>
        </ArtTable>
        <ElPagination v-if="(details[group.id]?.total || 0) > 20" :current-page="details[group.id]?.page || 1" :page-size="20" :total="details[group.id]?.total || 0" layout="total, prev, next" @current-change="loadDetails(group, $event)" />
      </div>
    </article></div>
    <ElPagination v-if="total>20" :current-page="page" :page-size="20" :total="total" layout="total, prev, pager, next" @current-change="changePage" />
    <ElDialog v-model="manageVisible" title="管理物资品种" width="min(760px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeManager">
      <ElAlert type="info" :closable="false" title="品种关联仅改变汇总展示，不合并库存、厂家、批次或历史流水。请先核对 CAS、纯度及用途是否确为同类。" />
      <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
      <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
      <ElAlert v-if="uncertain" type="warning" :closable="false" title="本次操作结果待确认，请按原内容重试。"><ElButton type="primary" :disabled="busy" @click="runPending">按原内容重试</ElButton></ElAlert>
      <div class="family-manage-row"><ElInput v-model="newName" maxlength="100" placeholder="新品种名称，例如甲醇" aria-label="新品种名称" /><ElButton type="primary" :disabled="busy || uncertain || !newName.trim()" @click="createFamily">创建品种</ElButton></div>
      <ElForm label-position="top"><ElFormItem label="选择物资档案"><ElSelect v-model="selectedCatalogId" filterable remote clearable :remote-method="searchCatalog" :loading="catalogLoading" placeholder="搜索名称、规格或编码" aria-label="选择物资档案" @change="catalogSelected"><ElOption v-for="item in catalogs" :key="item.id" :value="Number(item.id)" :label="`${item.name} · ${item.spec} · ${item.unit} · ${item.code}`" /></ElSelect></ElFormItem>
        <p v-if="selectedCatalog">当前：{{ selectedCatalog.name }} · {{ selectedCatalog.spec }} · {{ selectedCatalog.unit }}；所属品种：{{ selectedCatalog.familyName || '未关联' }}</p>
        <ElFormItem label="归入品种（清空即解除关联）"><ElSelect v-model="selectedFamilyId" filterable remote clearable :remote-method="searchFamilies" :loading="familyLoading" placeholder="搜索品种" aria-label="归入品种"><ElOption v-for="item in families" :key="item.id" :value="item.id" :label="item.name" /><ElOption v-if="selectedCatalog?.familyId && !families.some(item=>item.id===Number(selectedCatalog?.familyId))" :value="Number(selectedCatalog?.familyId)" :label="selectedCatalog?.familyName || ''" /></ElSelect></ElFormItem>
        <ElButton type="primary" :disabled="busy || uncertain || !selectedCatalog || sameFamily" @click="saveMembership">确认调整关联</ElButton>
      </ElForm>
    </ElDialog>
  </section>
</template>
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef } from 'vue'
import { useRouter } from 'vue-router'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { request, formatScaled } from '@/api/labos-client'
import { allRows, getMeta, listInventory, queryString, type CatalogRow, type DictionaryRow, type Meta, type Page, type StockRow } from '@/api/materials'
import { sendWorkOperation, workOperation, type WorkOperation } from '@/api/material-workbench'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
type Family={id:number;name:string;version:number;memberCount:number}
type Group={id:number;familyId:number|null;catalogId:number|null;name:string;variantCount:number;batchCount:number;quantities:{unit:string;qtyM:number}[]}
type Detail={items:StockRow[];total:number;page:number;loading:boolean;error:string}
const router=useRouter(),meta=ref<Meta|null>(null),regions=ref<DictionaryRow[]>([]),groups=shallowRef<Group[]>([]),total=ref(0),page=ref(1),loading=ref(false),busy=ref(false),error=ref(''),notice=ref('')
const q=ref(''),region=ref(''),warehouse=ref(''),expanded=ref<number[]>([]),details=reactive<Record<number,Detail>>({})
const manageVisible=ref(false),newName=ref(''),catalogs=shallowRef<CatalogRow[]>([]),families=shallowRef<Family[]>([]),selectedCatalogId=ref<number|undefined>(),selectedFamilyId=ref<number|undefined>(),catalogLoading=ref(false),familyLoading=ref(false)
const selectedCatalog=computed(()=>catalogs.value.find(row=>Number(row.id)===selectedCatalogId.value)),sameFamily=computed(()=>Number(selectedCatalog.value?.familyId || 0)===Number(selectedFamilyId.value || 0))
const pending=ref<WorkOperation|null>(null),uncertain=computed(()=>Boolean(pending.value?.uncertain));let ticket=0,catalogTicket=0,familyTicket=0,catalogTimer:ReturnType<typeof setTimeout>|undefined,familyTimer:ReturnType<typeof setTimeout>|undefined,catalogCtrl:AbortController|undefined,familyCtrl:AbortController|undefined
useUnsavedChanges({dirty:()=>false,busy,uncertain,onBlocked:value=>{error.value=value}})
async function load(){const n=++ticket;loading.value=true;error.value='';expanded.value=[];Object.keys(details).forEach(k=>delete details[Number(k)]);try{const data=await request<Page<Group>>('/api/lab/materials/inventory/families?'+queryString({q:q.value.trim(),regionId:region.value || undefined,warehouse:warehouse.value || undefined,page:page.value,pageSize:20}));if(n!==ticket)return;groups.value=data.items;total.value=data.total}catch(e){if(n===ticket)error.value=e instanceof Error?e.message:'读取库存汇总失败。'}finally{if(n===ticket)loading.value=false}}
function search(){page.value=1;void load()}function reset(){q.value='';region.value='';warehouse.value='';search()}function changePage(n:number){page.value=n;void load()}
async function toggle(group:Group){if(expanded.value.includes(group.id)){expanded.value=expanded.value.filter(x=>x!==group.id);return}expanded.value.push(group.id);await loadDetails(group,1)}
async function loadDetails(group:Group,n:number){const generation=ticket;details[group.id]={items:[],total:0,page:n,loading:true,error:''};try{const result=await listInventory({...(group.familyId?{familyId:group.familyId}:{catalogId:group.catalogId!}),regionId:region.value || undefined,warehouse:warehouse.value || undefined,page:n,pageSize:20});if(generation===ticket && details[group.id])Object.assign(details[group.id],{items:result.items,total:result.total,loading:false})}catch(e){if(generation===ticket && details[group.id])Object.assign(details[group.id],{error:e instanceof Error?e.message:'读取批次失败。',loading:false})}}
function warehouseName(code:string){return meta.value?.warehouses.find(x=>x.code===code)?.name || code}
const batchColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 116, useSlot: true, disabled: true, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 90, showOverflowTooltip: true },
  { prop: 'qtyM', label: '在库', width: 60, align: 'right', useSlot: true },
  { prop: 'unit', label: '单位', width: 44 },
  { prop: 'batch', label: '批次', minWidth: 94, formatter: row => row.batch || '—' },
  { prop: 'expiryDate', label: '有效期', width: 94, formatter: row => row.expiryDate || '—' },
  { prop: 'manufacturer', label: '厂家', minWidth: 72, formatter: row => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', minWidth: 62 },
  { prop: 'location', label: '位置', minWidth: 85, showOverflowTooltip: true, formatter: row => row.location || '—' },
  { prop: 'actions', label: '操作', width: 100, useSlot: true, className: 'labos-action-cell' }
]
function stockQuery(row:StockRow){return {catalogId:String(row.catalogId),regionId:String(row.regionId),warehouse:row.warehouse,batch:row.batch,expiryDate:row.expiryDate,stockId:String(row.id)}}
function openIssue(row:StockRow){router.push({path:'/materials/issues/new/workbench',query:stockQuery(row)})}
function openStock(row:StockRow){router.push({name:'StockDetail',query:{stockCatalogId:String(row.catalogId),stockRegionId:String(row.regionId),stockWarehouse:row.warehouse,stockBatch:row.batch,stockExpiryDate:row.expiryDate,stockManufacturer:row.manufacturer || ''}})}
function searchCatalog(value:string){const n=++catalogTicket;if(catalogTimer)clearTimeout(catalogTimer);if(catalogCtrl){catalogCtrl.abort();catalogCtrl=undefined}catalogLoading.value=true;catalogTimer=setTimeout(async()=>{const ctrl=new AbortController();catalogCtrl=ctrl;try{const data=await request<Page<CatalogRow>>('/api/lab/materials/catalog?'+queryString({q:value,page:1,pageSize:50,active:'all'}),{signal:ctrl.signal});if(n===catalogTicket)catalogs.value=data.items}catch(e){if(n===catalogTicket&&!ctrl.signal.aborted)error.value=e instanceof Error?e.message:'读取物资失败。'}finally{if(catalogCtrl===ctrl)catalogCtrl=undefined;if(n===catalogTicket)catalogLoading.value=false}},value?250:0)}
function searchFamilies(value:string){const n=++familyTicket;if(familyTimer)clearTimeout(familyTimer);if(familyCtrl){familyCtrl.abort();familyCtrl=undefined}familyLoading.value=true;familyTimer=setTimeout(async()=>{const ctrl=new AbortController();familyCtrl=ctrl;try{const data=await request<Page<Family>>('/api/lab/materials/families?'+queryString({q:value,page:1,pageSize:50}),{signal:ctrl.signal});if(n===familyTicket)families.value=data.items}catch(e){if(n===familyTicket&&!ctrl.signal.aborted)error.value=e instanceof Error?e.message:'读取品种失败。'}finally{if(familyCtrl===ctrl)familyCtrl=undefined;if(n===familyTicket)familyLoading.value=false}},value?250:0)}
function openManager(){manageVisible.value=true;selectedCatalogId.value=undefined;selectedFamilyId.value=undefined;void searchCatalog('');void searchFamilies('')}
function closeManager(done:()=>void){if(!busy.value&&!uncertain.value)done()}
function catalogSelected(){selectedFamilyId.value=selectedCatalog.value?.familyId ? Number(selectedCatalog.value.familyId) : undefined}
async function runPending(){const op=pending.value;if(!op||busy.value)return;busy.value=true;error.value='';try{const result=await sendWorkOperation<Record<string,any>>(op);pending.value=null;notice.value='品种关联已保存，库存和历史流水未改变。';if(op.path.endsWith('/families')){newName.value='';selectedFamilyId.value=Number(result.id)}busy.value=false;await Promise.all([searchCatalog(''),searchFamilies(''),load()])}catch(e){error.value=e instanceof Error?e.message:'保存失败。';if(!op.uncertain)pending.value=null}finally{busy.value=false}}
async function createFamily(){if(busy.value||pending.value)return;try{pending.value=workOperation('/api/lab/materials/families',{name:newName.value.trim()},true);await runPending()}catch(e){error.value=e instanceof Error?e.message:'操作失败。'}}
async function saveMembership(){const catalog=selectedCatalog.value;if(!catalog||busy.value||pending.value)return;const target=selectedFamilyId.value || null;if(!window.confirm(`确认调整“${catalog.name} · ${catalog.spec}”的品种关联？请先核对规格、CAS、纯度及用途。`))return;try{pending.value=workOperation('/api/lab/materials/families/membership',{catalogId:Number(catalog.id),expectedFamilyId:catalog.familyId || null,familyId:target,reason:'人工核对品种归属'},true);await runPending();if(!pending.value)selectedCatalogId.value=undefined}catch(e){error.value=e instanceof Error?e.message:'操作失败。'}}
onMounted(async()=>{try{const [m,r]=await Promise.all([getMeta(),allRows<DictionaryRow>('/api/materials/regions'),load()]);meta.value=m;regions.value=r}catch(e){error.value=e instanceof Error?e.message:'读取失败。'}})
onBeforeUnmount(()=>{ticket++;catalogTicket++;familyTicket++;if(catalogTimer)clearTimeout(catalogTimer);if(familyTimer)clearTimeout(familyTimer);catalogCtrl?.abort();familyCtrl?.abort()})
</script>
<style scoped>
.family-head,.family-actions,.family-filter,.family-card-head,.family-manage-row{display:flex;gap:10px;align-items:center}.family-head,.family-card-head{justify-content:space-between}.family-head h1{font-size:18px;font-weight:600;margin:0}.family-head p,.family-hint,.family-summary{color:var(--labos-muted);font-size:12.5px;margin:4px 0 0}.family-filter{margin:10px 0 6px;flex-wrap:wrap}.family-filter :deep(.el-input){width:280px}.family-filter :deep(.el-input__wrapper){border-radius:9999px;background:var(--labos-surface-subtle);box-shadow:0 0 0 1px transparent inset;padding-inline:14px}.family-filter :deep(.el-select){width:156px}.family-filter :deep(.el-select__wrapper){border-radius:9999px;background:var(--labos-surface-soft)}.family-list{display:grid;gap:10px;margin-top:8px}.family-card{border:1px solid var(--labos-border);border-radius:14px;padding:12px 16px;background:var(--labos-surface-soft)}.family-card-head strong{font-size:15px;margin-right:8px}.family-summary{margin-left:8px}.family-quantities{display:flex;gap:14px;flex-wrap:wrap;margin-top:6px;color:var(--labos-primary);font-weight:600;font-variant-numeric:tabular-nums}.family-details{margin-top:10px}.family-manage-row{margin:12px 0}.family-manage-row :deep(.el-input){flex:1}.family-page :deep(.el-alert){margin:8px 0}.family-page :deep(.el-form .el-select){width:100%}.family-empty{color:var(--labos-muted)}@media(max-width:767px){.family-head,.family-card-head{align-items:flex-start;flex-wrap:wrap}.family-filter :deep(.el-input),.family-filter :deep(.el-select){width:100%}.family-card{padding:12px}.family-actions{flex-wrap:wrap}}
</style>
