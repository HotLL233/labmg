<template>
  <main class="public-borrow">
    <section class="public-borrow-card" aria-label="物资扫码">
      <header><h1>物资扫码</h1><p>请按物资状态选择领用或归还。扫码不会改变库存。</p></header>
      <ElAlert v-if="insecure" type="warning" :closable="false" show-icon title="当前连接未加密，仅限可信内网使用，请勿填写身份证等敏感信息。" />
      <ElAlert v-if="error" type="error" :closable="false" show-icon :title="error" />
      <ElAlert v-if="message" type="success" :closable="false" show-icon :title="message" />
      <p v-if="loading" role="status">正在读取物资…</p>
      <template v-else-if="item">
        <div class="public-item"><h2>{{ item.name }}</h2><p>{{ item.spec }} · {{ item.unit }}<template v-if="item.manufacturer"> · {{ item.manufacturer }}</template></p><p>批次 {{ item.batch || '未填' }} · 有效期 {{ item.expiryDate || '未填' }}</p><strong>{{ available ? `当前在库 ${formatScaled(availableQty)} ${item.unit}` : unavailableText }}</strong></div>
        <template v-if="account">
          <ElAlert type="info" :closable="false" :title="`已登录：${account.display_name}。使用账号借用将自动关联到您的记录。`" />
          <div v-if="available || returnAvailable" class="public-actions">
            <template v-if="available && canApply">
              <ElButton type="primary" @click="openAccountAction('issue')">领用</ElButton>
              <ElButton @click="openAccountAction('borrow')">借用</ElButton>
            </template>
            <ElButton v-if="returnAvailable" :type="available ? 'default' : 'primary'" @click="openAccountReturn">归还</ElButton>
          </div>
          <p v-if="available && !canApply">当前账号没有领用权限，请联系物资负责人。</p>
          <p v-if="!available && !returnAvailable && unavailableText !== '异常物资，不可直接归还'">如需归还，请将实物交给物资负责人扫码核对。</p>
          <p v-if="claim">本设备曾提交无账号申请。该记录不会自动绑定到当前账号；如需归还，请联系物资负责人。</p>
        </template>
        <template v-else>
          <section v-if="claimStatus" class="public-section"><h3>本设备保存的借用申请</h3>
            <p>状态：<strong>{{ claimStatus.status === 'issued' && claimStatus.borrowedQtyM === 0 ? '异常已登记，负责人处理中' : statusLabel(claimStatus.status) }}</strong></p>
            <p v-if="claimStatus.status === 'issued' && claimStatus.borrowedQtyM > 0">尚未归还 {{ formatScaled(claimStatus.borrowedQtyM) }} {{ claimStatus.unit }}；预计归还 {{ claimStatus.expectedReturnDate }}。</p>
            <p v-if="claimStatus.returnRequestedM">已提交归还申请 {{ formatScaled(claimStatus.returnRequestedM) }} {{ claimStatus.unit }}，请交还给负责人确认。</p>
            <p v-if="claimStatus.reason">处理说明：{{ claimStatus.reason }}</p>
            <ElButton :disabled="busy" @click="refreshClaim">刷新状态</ElButton>
            <template v-if="claimStatus.status === 'issued' && claimStatus.borrowedQtyM > 0"><ElForm label-position="top" @submit.prevent="requestReturn"><ElFormItem label="本次申请归还数量"><ElInput v-model="returnQuantity" inputmode="decimal" aria-label="本次申请归还数量" /></ElFormItem><ElButton native-type="submit" type="primary" :loading="busy">提交归还申请</ElButton></ElForm><p>提交不代表库存已恢复，需由负责人确认收到实物。</p></template>
            <ElButton v-if="['returned','rejected'].includes(claimStatus.status) || (claimStatus.status === 'issued' && claimStatus.borrowedQtyM === 0)" :disabled="busy" @click="startAnother">新建借用申请</ElButton>
          </section>
          <section v-else-if="item.guestBorrowEnabled && (available || claim)" class="public-section"><h3>无账号申请借用</h3>
            <p v-if="claim">本设备保存了申请凭证。可先查询结果；若之前未成功提交，可使用原凭证重试。</p>
            <ElButton v-if="claim" :disabled="busy" @click="refreshClaim">查询申请状态</ElButton>
            <ElForm label-position="top" @submit.prevent="apply">
              <ElFormItem label="姓名" required><ElInput v-model="form.borrowerName" aria-label="借用人姓名" maxlength="30" :disabled="busy || uncertain" /></ElFormItem>
              <ElFormItem label="部门或联系方式" required><ElInput v-model="form.contact" aria-label="部门或联系方式" maxlength="100" :disabled="busy || uncertain" /></ElFormItem>
              <ElFormItem label="借用用途" required><ElInput v-model="form.purpose" aria-label="借用用途" maxlength="300" :disabled="busy || uncertain" /></ElFormItem>
              <ElFormItem label="借用数量" required><ElInput v-model="form.quantity" aria-label="借用数量" inputmode="decimal" :disabled="busy || uncertain || kind === 'unit'" /></ElFormItem>
              <ElFormItem label="预计归还日期" required><ElInput v-model="form.expectedReturnDate" type="date" aria-label="预计归还日期" :disabled="busy || uncertain" /></ElFormItem>
              <ElButton native-type="submit" type="primary" :loading="busy" :disabled="!available || uncertain">提交借用申请</ElButton>
              <ElButton v-if="uncertain && pendingBody" :disabled="busy" @click="retryApply">按原内容重试</ElButton>
            </ElForm>
            <p>姓名和联系方式供物资负责人核对；二维码本身不能直接发放物资。借用凭证仅保存在本设备，请勿清除浏览器数据；更换设备请联系负责人处理。</p>
          </section>
          <section v-else class="public-section"><p>请登录后按物资状态办理领用或归还。</p><ElButton type="primary" @click="router.push({ path: '/auth/login', query: { redirect: route.fullPath } })">登录后办理</ElButton></section>
        </template>
      </template>
    </section>
  </main>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { fetchSession, userInfo } from '@/api/auth'
import { request, token, formatScaled, secureId, LabosError, type LabosUser } from '@/api/labos-client'
import { resolveMaterialLabel } from '@/api/material-tools'
import { useUserStore } from '@/store/modules/user'

const route=useRoute(),router=useRouter(),store=useUserStore()
const kind=String(route.params.kind || ''),code=String(route.params.code || ''),insecure=location.protocol !== 'https:' 
const item=ref<Record<string,any>|null>(null),account=ref<LabosUser|null>(null),claimStatus=ref<Record<string,any>|null>(null)
const loading=ref(true),busy=ref(false),uncertain=ref(false),error=ref(''),message=ref(''),claim=ref(''),returnQuantity=ref('')
const form=reactive({borrowerName:'',contact:'',purpose:'',quantity:kind==='unit'?'1':'',expectedReturnDate:''})
const pendingBody=ref<Record<string,string>|null>(null)
const storageKey=`labos.guestBorrow.${kind}.${code}`
const scan=ref<Record<string,any>|null>(null)
const available=computed(()=>scan.value
  ? (scan.value.kind==='unit' ? scan.value.unit.status==='in_stock' : scan.value.batch.qtyM>0)
  : Boolean(item.value?.available))
const availableQty=computed(()=>scan.value?.kind==='stock' ? scan.value.batch.qtyM : item.value?.qtyM)
const returnAvailable=computed(()=>Boolean(scan.value?.returnOptions?.length))
const unavailableText=computed(()=>{
  const status=scan.value?.unit?.status
  if (status==='damaged' || status==='lost' || status==='void') return '异常物资，不可直接归还'
  return status==='issued' || returnAvailable.value ? '已出库' : '当前无可领库存'
})
const canApply=computed(()=>Boolean(account.value && (account.value.permissions.includes('*:*:*') || account.value.permissions.includes('materials:basic'))))
const statusLabel=(s:string)=>({pending:'待负责人处理',issued:'借用中',returned:'已归还',rejected:'已驳回'} as Record<string,string>)[s] || '状态未知'
function saveClaim(value:string){try{localStorage.setItem(storageKey,value)}catch{throw new Error('浏览器无法保存借用凭证，请开启本地存储后重试。')}claim.value=value}
function statusError(caught:unknown){error.value=caught instanceof Error?caught.message:'操作失败，请稍后重试。'}
async function refreshClaim(){
  if(!claim.value || busy.value)return
  busy.value=true;error.value=''
  try{claimStatus.value=await request('/api/lab/public-borrow/claim',{method:'POST',body:JSON.stringify({claim:claim.value})});returnQuantity.value=claimStatus.value?.borrowedQtyM ? formatScaled(claimStatus.value.borrowedQtyM) : '';uncertain.value=false}
  catch(caught){statusError(caught)}finally{busy.value=false}
}
async function sendApply(body:Record<string,string>){
  busy.value=true;error.value='';message.value=''
  try{await request(`/api/lab/public-borrow/items/${kind}/${code}/requests`,{method:'POST',body:JSON.stringify(body)});uncertain.value=false;pendingBody.value=null;message.value='申请已提交，等待物资负责人确认发放。'}
  catch(caught){uncertain.value=caught instanceof LabosError && caught.uncertain;if(!uncertain.value)pendingBody.value=null;statusError(caught);if(uncertain.value)error.value+=' 请查询状态或按原内容重试，避免重复申请。'}
  finally{busy.value=false}
  if(message.value)await refreshClaim()
}
async function apply(){
  if(busy.value || uncertain.value)return
  try{
    if(!form.borrowerName.trim()||!form.contact.trim()||!form.purpose.trim()||!form.quantity.trim()||!form.expectedReturnDate)throw new Error('请填写姓名、联系方式、用途、数量和预计归还日期。')
    if(!claim.value)saveClaim(secureId())
    pendingBody.value={claim:claim.value,borrowerName:form.borrowerName.trim(),contact:form.contact.trim(),purpose:form.purpose.trim(),quantity:form.quantity.trim(),expectedReturnDate:form.expectedReturnDate}
    await sendApply(pendingBody.value)
  }catch(caught){statusError(caught)}
}
async function retryApply(){if(pendingBody.value&&!busy.value)await sendApply(pendingBody.value)}
async function requestReturn(){
  if(busy.value || !claim.value)return
  if(!window.confirm('确认申请归还？负责人核对实物后才会恢复库存。'))return
  busy.value=true;error.value='';message.value=''
  try{await request('/api/lab/public-borrow/return',{method:'POST',body:JSON.stringify({claim:claim.value,quantity:returnQuantity.value})});message.value='已提交归还申请，请将实物交给负责人确认。'}catch(caught){statusError(caught)}finally{busy.value=false}
  if(message.value)await refreshClaim()
}
function startAnother(){const abnormal=claimStatus.value?.status==='issued'&&claimStatus.value?.borrowedQtyM===0;const prompt=abnormal?'本次借用已无待归还物品，异常仍由负责人处理。清除本机旧凭证后将无法再查询此单，确认继续？':'确认本次借用已结束，并清除本设备保存的旧申请凭证？';if(!window.confirm(prompt))return;localStorage.removeItem(storageKey);claim.value='';claimStatus.value=null;pendingBody.value=null;message.value=''}
function openAccountReturn(){
  if (returnAvailable.value) void router.push({path:'/materials/tools',query:{mode:'scan',action:'return',labelKind:kind,labelCode:code}})
}
function openAccountAction(usage:'issue'|'borrow'){if(!item.value||!available.value||!canApply.value)return;router.push({path:'/materials/issues/new/workbench',query:{catalogId:String(item.value.catalogId),regionId:String(item.value.regionId),warehouse:String(item.value.warehouse),batch:String(item.value.batch||''),expiryDate:String(item.value.expiryDate||''),stockId:String(item.value.stockId),usage,...(item.value.unitCode?{unitCode:String(item.value.unitCode)}:{})}})}
onMounted(async()=>{
  try{
    if(!['stock','unit'].includes(kind)||!/^[0-9a-f-]{36}$/i.test(code))throw new Error('标签格式无效，请联系物资负责人。')
    try{claim.value=localStorage.getItem(storageKey)||''}catch{}
    try{item.value=await request(`/api/lab/public-borrow/items/${kind}/${code}`)}
    catch(caught){if(!claim.value)throw caught;await refreshClaim();if(!claimStatus.value)throw caught;item.value={name:claimStatus.value.name,spec:claimStatus.value.spec,unit:claimStatus.value.unit,batch:'',expiryDate:'',qtyM:0,available:false};error.value='该标签已停用，不能新建申请；本设备原申请仍可查询和申请归还。'}
    if(token()){const session=await fetchSession();if(session.user){account.value=session.user;store.setUserInfo(userInfo(session.user));store.setLoginStatus(true)}}
    if (canApply.value && item.value?.stockId) {
      try { scan.value=await resolveMaterialLabel(kind,code) }
      catch (caught) { statusError(caught) }
    }
    if(!account.value && claim.value && !claimStatus.value)await refreshClaim()
  }catch(caught){statusError(caught)}finally{loading.value=false}
})
</script>
<style scoped>
.public-borrow{min-height:100vh;padding:20px;background:#f4f6fa;color:#253047}.public-borrow-card{max-width:620px;margin:0 auto;padding:24px;background:white;border:1px solid #e6eaf0;border-radius:8px}.public-borrow h1{font-size:22px;margin:0 0 8px}.public-borrow h2{font-size:19px;margin:0 0 8px}.public-borrow h3{font-size:16px}.public-borrow p{line-height:1.55;color:#596579}.public-item,.public-section{margin:18px 0;padding:16px;border:1px solid #e6eaf0;border-radius:6px}.public-actions{display:flex;flex-wrap:wrap;gap:8px}.public-actions :deep(.el-button+.el-button){margin-left:0}.public-section :deep(.el-form-item){margin-bottom:14px}.public-borrow :deep(.el-alert){margin:12px 0}@media(max-width:600px){.public-borrow{padding:0}.public-borrow-card{min-height:100vh;padding:18px;border:0;border-radius:0}.public-borrow :deep(.el-input__inner){font-size:16px}}
</style>
