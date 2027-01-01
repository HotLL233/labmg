<template>
  <section class="labos-workspace quick-opening" :aria-busy="loading || busy">
    <header class="quick-head"><div><h1>{{ meta?.openingClosed ? "快速存量补录" : "期初快速建库" }}</h1><p>录入一条、入库一条。保存后可立即打印标签。</p></div><div><ElButton :disabled="locked" @click="router.push({path:'/materials/tools',query:{mode:'openings'}})">{{ meta?.openingClosed ? '存量补录导入' : '期初盘库导入' }}</ElButton><ElButton v-if="meta?.capabilities.priceReceipt" :disabled="locked" @click="router.push('/materials/prices')">待补金额</ElButton><ElButton :disabled="busy || uncertain" @click="router.push('/materials/inventory')">返回库存</ElButton></div></header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
    <ElAlert v-if="notice" type="success" :closable="false" :title="notice" />
    <ElAlert v-if="uncertain" type="warning" :closable="false" title="保存结果待确认，请按原内容重试，不要重新录入。"><ElButton :loading="busy" @click="retry">按原内容重试</ElButton></ElAlert>
    <ElAlert v-if="meta?.openingClosed" type="info" :closable="false" title="期初已关闭，本次将作为存量补录入库，不会重新开启期初。" />
    <template v-if="meta && (meta.openingClosed ? meta.capabilities.adjustStock : meta.capabilities.initialize) && meta.capabilities.advancedRead">
      <ElForm label-position="top" class="quick-form" @submit.prevent @input="changed" @change="changed">
        <ElFormItem label="物资资料" class="wide"><ElRadioGroup v-model="mode" :disabled="locked" @change="changed"><ElRadioButton value="new" :disabled="!meta.capabilities.manageCatalog">填写新物资</ElRadioButton><ElRadioButton value="existing">选择已有物资</ElRadioButton></ElRadioGroup></ElFormItem>
        <template v-if="mode === 'new'">
          <ElFormItem label="物资名称" required class="span-2"><ElInput v-model="form.name" maxlength="200" aria-label="物资名称" :disabled="locked" /></ElFormItem>
          <ElFormItem label="规格"><ElInput v-model="form.spec" maxlength="200" aria-label="规格" :disabled="locked" placeholder="例如 500 mL/瓶" /></ElFormItem>
          <ElFormItem label="单位" required><ElInput v-model="form.unit" maxlength="20" aria-label="单位" :disabled="locked" placeholder="例如 瓶、盒、件" /></ElFormItem>
        </template>
        <ElFormItem v-else label="已有物资" required class="wide"><ElSelect v-model="form.catalogId" aria-label="已有物资" filterable remote reserve-keyword :remote-method="searchCatalog" :loading="catalogLoading" :disabled="locked" placeholder="输入名称或规格搜索"><ElOption v-for="c in catalogs" :key="c.id" :value="Number(c.id)" :label="`${c.name} · ${c.spec} · ${c.unit}`" /></ElSelect></ElFormItem>
        <ElFormItem label="数量" required><ElInput v-model="form.quantity" inputmode="decimal" aria-label="数量" :disabled="locked" /></ElFormItem>
        <ElFormItem label="厂家"><ElInput v-model="form.manufacturer" maxlength="300" aria-label="厂家" :disabled="locked" /></ElFormItem>
        <ElFormItem label="区域"><ElInput v-model="form.regionName" aria-label="区域" maxlength="80" :disabled="locked" placeholder="留空使用默认区域" /></ElFormItem>
        <ElFormItem v-if="meta.capabilities.manageLocation" label="存放位置"><ElInput v-model="form.location" aria-label="存放位置" maxlength="200" :disabled="locked" placeholder="例如 试剂柜 A / 第二层" /></ElFormItem>
        <div class="wide"><ElButton link type="primary" :aria-expanded="showDetails" @click="showDetails = !showDetails">{{ showDetails ? '收起补充资料' : '填写金额、批号等补充资料' }}</ElButton></div>
        <template v-if="showDetails">
        <template v-if="mode === 'new'">
          <ElFormItem label="分类"><ElSelect v-model="form.categoryId" aria-label="分类" filterable clearable :allow-create="meta.capabilities.manageCategories" default-first-option :disabled="locked" placeholder="选择或输入新分类并按回车"><ElOption v-for="c in meta.categories" :key="c.id" :label="c.name" :value="c.id" /></ElSelect></ElFormItem>
          <ElFormItem label="管理方式"><ElSelect v-model="form.trackingMode" aria-label="管理方式" :disabled="locked" clearable placeholder="按数量或沿用已有档案"><ElOption label="按数量管理" value="quantity" /><ElOption label="逐件管理（工具）" value="unit" /></ElSelect></ElFormItem>
          <ElFormItem label="CAS 号"><ElInput v-model="form.casNumber" maxlength="12" aria-label="CAS号" :disabled="locked" /></ElFormItem>
        </template>
        <ElFormItem label="含税总金额（元）" :required="!form.amountPending"><ElInput v-if="!form.amountPending" v-model="form.amount" inputmode="decimal" aria-label="含税总金额" :disabled="locked" placeholder="填写本次数量的总金额" /><ElCheckbox v-model="form.amountPending" :disabled="locked" @change="changed">{{ meta?.openingClosed ? '金额待补（先入库）' : '金额待补（未估价，先入库）' }}</ElCheckbox></ElFormItem>
        <ElFormItem v-if="!form.amountPending && form.amount.trim() && /^0+(?:\.0+)?$/.test(form.amount.trim())" label="零金额原因" required class="wide"><ElInput v-model="form.zeroAmountReason" aria-label="零金额原因" :disabled="locked" /></ElFormItem>
        <ElFormItem label="批号（可选）"><ElInput v-model="form.batch" maxlength="60" aria-label="批号" :disabled="locked" /></ElFormItem>
        <ElFormItem label="有效期（可选）"><ElDatePicker v-model="form.expiryDate" type="date" value-format="YYYY-MM-DD" aria-label="有效期" :disabled="locked" /></ElFormItem>
        <ElFormItem label="备注（可选）" class="wide"><ElInput v-model="form.note" maxlength="2000" aria-label="备注" :disabled="locked" /></ElFormItem>
        </template>
        <ElFormItem v-if="meta.openingClosed" label="补录原因" required class="wide"><ElInput v-model="form.reason" maxlength="1000" aria-label="补录原因" :disabled="locked" placeholder="例如 补录盘点发现的现有物资" /></ElFormItem>
        <div class="wide quick-mobile"><ElCheckbox v-model="wantMobile" :disabled="locked || !meta.mobileBaseUrl || !meta.capabilities.issueStock">生成手机扫码标签</ElCheckbox><ElCheckbox v-if="wantMobile" v-model="allowGuest" :disabled="locked">允许无账号领用申请（仅可归还工具启用）</ElCheckbox><p v-if="wantMobile" class="quick-hint">取消勾选不会关闭已有批次的无账号申请。</p><p v-if="!meta.mobileBaseUrl" class="quick-hint">当前打印系统内扫码标签；如需手机相机直接打开，请让管理员配置手机可访问的可信 HTTPS 地址。</p></div>
        <p class="quick-hint wide">金额缺省为待补。保存即入库，已入库物资可重印标签。</p>
        <div class="quick-actions wide"><ElButton type="primary" :loading="busy" :disabled="locked" @click="submit(true)">保存并打印标签</ElButton><ElButton :disabled="locked" @click="submit(false)">保存并继续录入</ElButton><ElButton v-if="last" :disabled="locked" @click="openLabels">重新打开上次标签</ElButton></div>
      </ElForm>
    </template>
    <section v-if="recent.length" class="recent-list">
      <h2>本次录入</h2><p class="quick-hint">本次最近 20 条；历史记录可在期初／补录或批次维护中查看。</p>
      <div class="labos-table labos-record-table">
        <ArtTable :data="recent" :columns="recentColumns" row-key="openingId" border :show-table-header="false" empty-height="auto" column-settings-key="material-recent-openings">
          <template #actions="{ row }"><div class="labos-row-actions"><ElButton link type="primary" :disabled="locked" @click="printRecent(row)">打印标签</ElButton><ElButton v-if="row.amountPending && meta?.capabilities.priceReceipt" link :disabled="locked" @click="router.push({ path: '/materials/prices', query: { openingItemId: row.itemId } })">补填金额</ElButton></div></template>
        </ArtTable>
      </div>
    </section>
    <ElDialog v-model="labelVisible" title="标签与打印" width="min(900px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeLabels" destroy-on-close><MaterialLabels ref="labelEditor" :rows="labelRows" compact /></ElDialog>
  </section>
</template>
<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, reactive, ref, shallowRef } from 'vue'
import { useRouter } from 'vue-router'
import ArtTable from '@/components/core/tables/art-table/index.vue'
const MaterialLabels = defineAsyncComponent(() => import('@/components/labos/MaterialLabels.vue'))
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { request, LabosError } from '@/api/labos-client'
import { getMeta, listCatalog, listInventory, type CatalogRow, type Meta } from '@/api/materials'
import { materialId, requiredText, scaledDecimal, sendWorkOperation, workOperation, type WorkOperation } from '@/api/material-workbench'
type MetaData=Meta & {categories:{id:number;name:string}[];regions:{id:number;name:string}[]}
type Saved={itemId:number;amountPending:boolean;kind?:string;openingId:number;stockId:number;catalogId:number;regionId:number;categoryId:number|null;movementId:number;units:{id:number;code:string}[];mobileBase:string;allowGuest:boolean;mobileCodes:Record<string,string>;mobileUnknown:boolean;displayName:string;displaySpec:string;displayQuantity:string;displayUnit:string;identity:{regionId:number;warehouse:string;batch:string;expiryDate:string;manufacturer:string}}
type QuickResult=Pick<Saved,'itemId'|'amountPending'|'kind'|'openingId'|'stockId'|'catalogId'|'regionId'|'categoryId'|'movementId'|'units'>
const recentColumns = [
  { prop: 'displayName', label: '物资名称', minWidth: 130, className: 'labos-name-cell' },
  { prop: 'displaySpec', label: '规格', minWidth: 108, showOverflowTooltip: true },
  { prop: 'openingId', label: '记录号', width: 95 },
  { prop: 'displayQuantity', label: '数量', width: 100 },
  { prop: 'displayUnit', label: '单位', width: 48 },
  { prop: 'actions', label: '操作', width: 156, useSlot: true, className: 'labos-action-cell' }
]
const router=useRouter(),meta=ref<MetaData|null>(null),loading=ref(false),busy=ref(false),error=ref(''),notice=ref(''),dirty=ref(false),mode=ref<'new'|'existing'>('new'),catalogLoading=ref(false),catalogs=shallowRef<CatalogRow[]>([]),pending=ref<WorkOperation|null>(null),last=ref<Saved|null>(null),recent=ref<Saved[]>([]),labelVisible=ref(false),labelRows=ref<Record<string,any>[]>([]),labelEditor=ref<InstanceType<typeof MaterialLabels>>()
const showDetails=ref(false)
const form=reactive({name:'',spec:'',unit:'',categoryId:undefined as number|string|undefined,trackingMode:'',casNumber:'',catalogId:undefined as number|undefined,quantity:'1',amount:'',amountPending:true,zeroAmountReason:'',regionName:'',location:'',warehouse:'MAIN',manufacturer:'',batch:'',expiryDate:'',note:'',reason:''})
const wantMobile=ref(false),allowGuest=ref(false),labelIntent=ref({mobileBase:'',allowGuest:false})
const uncertain=computed(()=>Boolean(pending.value?.uncertain)),locked=computed(()=>loading.value||busy.value||uncertain.value)
useUnsavedChanges({dirty:()=>dirty.value,busy,uncertain,onBlocked:message=>{error.value=message}})
function changed(){dirty.value=true;error.value=''}
let catalogTicket=0,catalogTimer:ReturnType<typeof setTimeout>|undefined,catalogCtrl:AbortController|undefined
function searchCatalog(q=''){const t=++catalogTicket;if(catalogTimer)clearTimeout(catalogTimer);if(catalogCtrl){catalogCtrl.abort();catalogCtrl=undefined}catalogLoading.value=true;const run=async()=>{const ctrl=new AbortController();catalogCtrl=ctrl;try{const data=await listCatalog({q,page:1,pageSize:50,active:'true'},ctrl.signal);if(t===catalogTicket)catalogs.value=data.items}catch(e){if(t===catalogTicket&&!ctrl.signal.aborted)error.value=e instanceof Error?e.message:'读取物资失败。'}finally{if(catalogCtrl===ctrl)catalogCtrl=undefined;if(t===catalogTicket)catalogLoading.value=false}};if(q){catalogTimer=setTimeout(()=>void run(),250)}else{return run()}}
function closeLabels(done:()=>void){if(!labelEditor.value||labelEditor.value.confirmClose())done()}
async function openLabels(){if(!last.value||busy.value)return;busy.value=true;error.value='';try{const r=last.value;const data=await listInventory({catalogId:r.catalogId,regionId:r.identity.regionId,warehouse:r.identity.warehouse,batch:r.identity.batch,expiryDate:r.identity.expiryDate,manufacturer:r.identity.manufacturer,page:1,pageSize:200});const stock=data.items.find(x=>Number(x.id)===r.stockId);if(!stock)throw Error('入库已完成，但未找到对应批次；请到批次维护中打印。');const rows=r.units.length?r.units.map(u=>({...stock,id:u.id,code:u.code,catalogCode:stock.code,qrPayload:u.code})): [{...stock,catalogCode:stock.code,qrPayload:'LABOS-STOCK:2:'+JSON.stringify({stockId:r.stockId,catalogId:r.catalogId,catalogCode:stock.code}),suggestedCopies:1}];if(r.mobileBase){if(r.mobileUnknown)throw Error('手机标签启用结果待确认，请先到批次或单件维护中核对');for(const row of rows){const kind=r.units.length?'unit':'stock',key=kind+':'+row.id;let code=r.mobileCodes[key];if(code){try{const current=await request<{stockId:number;unitCode?:string}>(`/api/lab/public-borrow/items/${kind}/${code}`);if(Number(current.stockId)!==r.stockId||(kind==='unit'&&current.unitCode!==row.code))throw Error('标签身份不一致')}catch{throw Error('手机标签已停用或不可用，请到批次或单件维护核对；不会自动重新启用')}}else{try{const prepared=await request<{kind:string;code:string}>('/api/lab/materials/guest-borrows/labels/prepare',{method:'POST',body:JSON.stringify({kind,id:Number(row.id),allowGuest:r.allowGuest})});if(prepared.kind!==kind||!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(prepared.code)){r.mobileUnknown=true;throw Error('手机标签返回无效，请先核对启用状态')}code=prepared.code;r.mobileCodes[key]=code}catch(e){if(e instanceof LabosError&&e.uncertain)r.mobileUnknown=true;throw e}}row.qrPayload=r.mobileBase+'/#/borrow/'+kind+'/'+code}}labelRows.value=rows;labelVisible.value=true}catch(e){error.value='入库已完成，标签未打开：'+(e instanceof Error?e.message:'读取失败')+'。请核对后处理，不要重复入库。'}finally{busy.value=false}}
function resetAfterSave(){form.name='';form.spec='';form.unit='';form.casNumber='';form.catalogId=undefined;form.quantity='1';form.amount='';form.amountPending=true;form.zeroAmountReason='';form.manufacturer='';form.batch='';form.expiryDate='';form.note='';allowGuest.value=false;dirty.value=false}
async function run(op:WorkOperation,print:boolean){
  busy.value=true;error.value='';pending.value=op;
  try{
    const result=await sendWorkOperation<QuickResult>(op);
    if(!result||!Number.isSafeInteger(result.openingId)||!Number.isSafeInteger(result.stockId)||!Number.isSafeInteger(result.catalogId)||!Number.isSafeInteger(result.regionId)||!Array.isArray(result.units)){
      op.uncertain=true;throw Error('返回结果异常，请按原请求重试并核对库存。');
    }
    const body=JSON.parse(op.body);
    if(meta.value && body.newRegionName && !meta.value.regions.some(r=>r.id===result.regionId))
      meta.value.regions.push({id:result.regionId,name:body.newRegionName});
    if(meta.value && body.newCategoryName && Number.isSafeInteger(result.categoryId)){
      const id=result.categoryId as number;
      if(!meta.value.categories.some(c=>c.id===id))meta.value.categories.push({id,name:body.newCategoryName});
      form.categoryId=id;
    }
    const selected=catalogs.value.find(c=>Number(c.id)===result.catalogId);
    const mobileBase=result.units.length>20?'':labelIntent.value.mobileBase;
    const saved={...result,...labelIntent.value,mobileBase,mobileCodes:{},mobileUnknown:false,
      displayName:body.newCatalog?.name||selected?.name||`物资 #${result.catalogId}`,
      displaySpec:body.newCatalog?.spec||selected?.spec||'—',
      displayQuantity:body.quantity, displayUnit:body.newCatalog?.unit||selected?.unit||'—',
      identity:{regionId:result.regionId,warehouse:body.warehouse,batch:body.batch,expiryDate:body.expiryDate,manufacturer:body.manufacturer}};
    last.value=saved;recent.value=[saved,...recent.value.filter(row=>row.openingId!==saved.openingId)].slice(0,20);
    pending.value=null;resetAfterSave();
    notice.value=`${result.kind === 'supplement' ? '存量补录' : '期初入库'}成功，记录 #${result.openingId}。${result.amountPending?' 金额待补。':''}`;
    if(labelIntent.value.mobileBase&&!mobileBase)notice.value+=' 单件超过20件，本次生成系统内扫码标签。';
    busy.value=false;if(print)await openLabels();
  }catch(e){
    error.value=e instanceof Error?e.message:'保存失败。';
    if(!(e instanceof LabosError && e.uncertain)&&!op.uncertain)pending.value=null;
  }finally{busy.value=false;}
}
function printRecent(row:Saved){if(locked.value)return;last.value=row;void openLabels()}
const retryPrint=ref(true)
function retry(){if(pending.value?.uncertain)void run(pending.value,retryPrint.value)}
function submit(print:boolean){
  if(locked.value||!meta.value)return;
  try{
    const quantity=String(form.quantity).trim(),amount=String(form.amount).trim();
    const q=scaledDecimal(quantity,3,'数量');
    if(!form.amountPending)scaledDecimal(amount,2,'含税总金额',true);
    const newMaterial=mode.value==='new';
    const tracking=newMaterial?form.trackingMode:catalogs.value.find(c=>Number(c.id)===form.catalogId)?.trackingMode;
    if(!newMaterial&&!tracking)throw Error('请重新选择已有物资。');
    if(tracking==='unit'&&(q%1000!==0||q>1000000))throw Error('逐件管理数量须为整数，每次最多1000件。');
    if(wantMobile.value&&tracking==='unit'&&q>20000)throw Error('一次最多为20件生成手机标签，请分次录入或使用系统内扫码标签。');
    labelIntent.value={mobileBase:wantMobile.value?String(meta.value.mobileBaseUrl||'').replace(/\/+$/,''):'',allowGuest:wantMobile.value&&allowGuest.value};
    if(wantMobile.value&&!labelIntent.value.mobileBase)throw Error('请先配置手机 HTTPS 地址。');
    const newCategoryName=newMaterial&&typeof form.categoryId==='string'?requiredText(form.categoryId,'分类',80):undefined;
    const regionName=form.regionName.trim();
    const region=meta.value.regions.find(r=>r.name.toLowerCase()===regionName.toLowerCase());
    const newCatalog=newMaterial?{
      name:requiredText(form.name,'物资名称',200),spec:form.spec.trim(),unit:requiredText(form.unit,'单位',20),
      ...(typeof form.categoryId==='number'?{categoryId:form.categoryId}:{}),
      ...(tracking?{trackingMode:tracking}:{}),
      ...(form.casNumber.trim()?{casNumber:form.casNumber.trim()}:{})
    }:undefined;
    const body={
      ...(newCatalog?{newCatalog,newCategoryName}:{catalogId:Number(materialId(form.catalogId))}),
      ...(region?{regionId:region.id}:regionName?{newRegionName:regionName}:{}),
      warehouse:form.warehouse||'MAIN',quantity,
      ...(form.amountPending?{amountPending:true}:{amount,zeroAmountReason:form.zeroAmountReason.trim()}),
      manufacturer:form.manufacturer.trim(),batch:form.batch.trim(),expiryDate:form.expiryDate||'',note:form.note.trim(),
      ...(form.location.trim()?{location:form.location.trim()}:{}),
      ...(meta.value.openingClosed?{reason:requiredText(form.reason,'补录原因',1000)}:{})
    };
    retryPrint.value=print;void run(workOperation('/api/lab/materials/openings/quick',body,true),print);
  }catch(e){error.value=e instanceof Error?e.message:'输入无效。';}
}
onMounted(async()=>{loading.value=true;try{const [m]=await Promise.all([getMeta(),searchCatalog()]);meta.value=m as MetaData;if(!(meta.value.openingClosed?meta.value.capabilities.adjustStock:meta.value.capabilities.initialize)||!meta.value.capabilities.advancedRead)throw Error('当前账号没有快速建库或存量补录权限。');mode.value=meta.value.capabilities.manageCatalog?'new':'existing'}catch(e){error.value=e instanceof Error?e.message:'读取基础信息失败。'}finally{loading.value=false}})
onBeforeUnmount(()=>{catalogTicket++;if(catalogTimer)clearTimeout(catalogTimer);catalogCtrl?.abort()})
</script>
<style scoped>.quick-head{display:flex;justify-content:space-between;align-items:flex-start;gap:16px}.quick-head h1{margin:0;font-size:21px}.quick-head p,.quick-hint{color:var(--el-text-color-secondary)}.quick-form{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:0 14px;margin-top:14px;max-width:1200px}.quick-form :deep(.el-form-item){margin-bottom:10px}.quick-form :deep(.el-form-item__label){margin-bottom:2px;line-height:18px;font-size:12px}.span-2{grid-column:span 2}.recent-list{margin-top:24px}.recent-list h2{font-size:17px;margin:0}.quick-mobile .el-checkbox{margin-right:24px}.quick-form :deep(.el-select),.quick-form :deep(.el-date-editor){width:100%}.wide{grid-column:1/-1}.quick-actions{display:flex;gap:10px;flex-wrap:wrap;margin:8px 0}.quick-opening :deep(.el-alert){margin:10px 0}@media(max-width:900px){.quick-form{grid-template-columns:repeat(2,minmax(0,1fr))}}@media(max-width:600px){.quick-form{grid-template-columns:1fr}.span-2{grid-column:1/-1}.quick-head{flex-wrap:wrap}}
</style>
