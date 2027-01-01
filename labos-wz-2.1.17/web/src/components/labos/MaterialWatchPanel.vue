<template>
  <div class="watch-panel" :aria-busy="busy">
    <ElAlert v-if="error" type="error" :closable="false" :title="error" show-icon />
    <div class="watch-bar">
      <span>库存预警 {{ total }} 项</span>
      <ElButton size="small" @click="load(1)">刷新</ElButton>
      <ElButton v-if="manage" size="small" @click="openSettings">预警规则与推送</ElButton>
      <ElButton v-if="manage" size="small" @click="openDeferred">手动延期清单</ElButton>
    </div>
    <ElTable v-loading="busy" :data="rows" row-key="id" size="small" max-height="480" empty-text="当前没有库存预警">
      <ElTableColumn label="物资 / 规格" min-width="150"><template #default="{ row }">{{ row.name }} · {{ row.spec || '—' }}<br />{{ row.batch || '无批号' }} · {{ formatScaled(row.qtyM) }} {{ row.unit }}</template></ElTableColumn>
      <ElTableColumn label="预警 / 状态" min-width="140"><template #default="{ row }"><ElTag size="small" :type="row.expired ? 'danger' : 'warning'">{{ row.expired ? '已到期' : labels[row.kind] }}</ElTag><br />{{ row.reminderOn || row.dueOn || '待核对' }}<span v-if="row.action && actionLabels[row.action]"> · {{ actionLabels[row.action] }}</span></template></ElTableColumn>
      <ElTableColumn label="位置 / 有效期" min-width="118"><template #default="{ row }">{{ row.location || row.warehouse || '—' }}<br />{{ row.expiryDate || '—' }}</template></ElTableColumn>
      <ElTableColumn label="入库日" min-width="96" prop="inboundOn" />
      <ElTableColumn label="操作" min-width="134"><template #default="{ row }">
        <ElButton v-if="manage" link @click="selected = row; action = row.expired ? 'review' : 'usable'; note = ''; reminder = ''">处理</ElButton>
        <ElButton v-if="!row.requested" link type="primary" @click="$emit('apply',row)">用于申报</ElButton>
        <ElButton v-else-if="row.requestId" link @click="router.push(`/materials/requests/${row.requestId}/workbench`)">查看申报</ElButton><span v-else>已关联申报</span>
      </template></ElTableColumn>
    </ElTable>
    <ElPagination small layout="prev, pager, next" :total="total" :page-size="20" :current-page="page" @current-change="load" />

    <ElDialog :model-value="Boolean(selected)" title="处理库存预警" width="min(450px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body @close="selected = null">
      <ElForm v-if="selected" label-position="top" @submit.prevent="saveAction">
        <p>{{ selected.name }} · {{ selected.batch || '无批号' }}</p>
        <ElAlert v-if="error" type="error" :title="error" :closable="false" />
        <ElFormItem label="处理结果"><ElSelect v-model="action"><ElOption value="usable" label="确认可用" :disabled="selected.expired" /><ElOption value="review" label="需复核" /><ElOption v-if="selected.kind !== 'low'" value="hold" label="待处置（暂停发放）" /><ElOption value="defer" label="延期提醒" /></ElSelect></ElFormItem>
        <ElFormItem v-if="action === 'defer'" label="新提醒日"><ElInput v-model="reminder" type="date" /></ElFormItem>
        <ElFormItem label="处理说明" required><ElInput v-model="note" type="textarea" maxlength="500" /></ElFormItem>
        <ElButton type="primary" native-type="submit" :disabled="busy || !note.trim() || (action === 'defer' && !reminder)">保存处理记录</ElButton>
      </ElForm>
    </ElDialog>

    <ElDialog v-model="settingsOpen" title="预警规则与推送" width="min(620px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body>
      <ElAlert v-if="error" type="error" :title="error" :closable="false" />
      <ElForm v-if="settings" label-position="top" @submit.prevent="saveSettings">
        <div class="watch-bar">
          <ElFormItem label="默认未使用天数（可留空）"><ElInputNumber v-model="settings.idleDays" :min="1" :max="3650" /></ElFormItem>
          <ElFormItem label="提前关注天数"><ElInputNumber v-model="settings.nearDays" :min="0" :max="90" /></ElFormItem>
          <ElFormItem label="每月自动推送"><ElSwitch v-model="settings.pushEnabled" /></ElFormItem>
        </div>
        <div v-if="settings.pushEnabled" class="watch-bar">
          <ElFormItem label="每月几日"><ElInputNumber v-model="settings.pushDay" :min="1" :max="31" /></ElFormItem>
          <ElFormItem label="推送时间（北京时间）"><ElInput v-model="settings.pushTime" type="time" /></ElFormItem>
        </div>
        <ElButton type="primary" native-type="submit" :disabled="busy">保存全局设置</ElButton>
      </ElForm>
      <h3>分类或物资专用规则</h3>
      <div class="watch-bar">
        <ElSelect v-model="ruleKind" aria-label="规则类型" @change="ruleTarget = undefined; choices = []; searchTargets('')"><ElOption value="category" label="按分类"/><ElOption value="catalog" label="按物资"/></ElSelect>
        <ElSelect v-model="ruleTarget" filterable remote :remote-method="searchTargets" aria-label="规则目标" placeholder="选择分类或搜索物资"><ElOption v-for="item in choices" :key="item.id" :value="item.id" :label="item.name + (item.spec ? ` · ${item.spec}` : '')" /></ElSelect>
        <ElInputNumber v-model="ruleDays" :min="1" :max="3650" aria-label="未使用天数" />
        <ElButton size="small" :disabled="busy || !ruleTarget || !ruleDays" @click="saveRule(ruleKind,ruleTarget!,ruleDays)">保存专用规则</ElButton>
      </div>
      <ElTable size="small" :data="settings?.rules || []" max-height="220"><ElTableColumn prop="name" label="范围" /><ElTableColumn prop="idleDays" label="未使用天数" /><ElTableColumn width="72"><template #default="{ row }"><ElButton link :disabled="busy" @click="saveRule(row.kind,row.targetId,null)">移除</ElButton></template></ElTableColumn></ElTable>
    </ElDialog>
    <ElDialog v-model="deferredOpen" title="手动延期清单（最近 200 项）" width="min(820px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body>
      <ElTable :data="deferred" size="small" max-height="480"><ElTableColumn prop="name" label="物资"/><ElTableColumn prop="batch" label="批号"/><ElTableColumn prop="dueOn" label="原预警日"/><ElTableColumn prop="reminderOn" label="新提醒日"/><ElTableColumn prop="note" label="原因"/><ElTableColumn prop="actor" label="操作人"/><ElTableColumn prop="createdAt" label="登记时间" min-width="145" /></ElTable>
    </ElDialog>
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { useRouter } from 'vue-router'
import { request, formatScaled } from '@/api/labos-client'
import { listCatalog } from '@/api/materials'
import type { MaterialRecord } from '@/api/material-workbench'

defineProps<{ manage?: boolean }>()
defineEmits<{ apply: [row: MaterialRecord] }>()
const router = useRouter(), base = '/api/lab/materials/watch'
const labels: Record<string, string> = { low: '库存不足', idle: '长期未使用', expiry: '临期', unknown: '入库日期待核对' }
const actionLabels: Record<string, string> = { review: '需复核', hold: '待处置', defer: '已延期' }
const page = ref(1), total = ref(0), rows = shallowRef<MaterialRecord[]>([]), deferred = shallowRef<MaterialRecord[]>([])
const settings = ref<MaterialRecord>(), settingsOpen = ref(false), deferredOpen = ref(false), selected = ref<MaterialRecord | null>(null)
const choices = ref<MaterialRecord[]>([]), ruleKind = ref('category'), ruleTarget = ref<number>(), ruleDays = ref<number>(90)
const action = ref('usable'), note = ref(''), reminder = ref(''), busy = ref(false), error = ref('')
const report = (caught: unknown) => { error.value = caught instanceof Error ? caught.message : '操作失败，请重试。' }
async function run(work: () => Promise<void>) { if (busy.value) return; busy.value = true; error.value = ''; try { await work() } catch (caught) { report(caught) } finally { busy.value = false } }
async function readRows(next: number) { const data = await request<{ items: MaterialRecord[]; total: number }>(`${base}?page=${next}`); rows.value = data.items; total.value = data.total; page.value = next }
const load = (next = 1) => run(() => readRows(next))
const saveAction = () => run(async () => { await request(`${base}/${selected.value!.id}/actions`, { method: 'POST', body: JSON.stringify({ action: action.value, note: note.value, reminderOn: reminder.value || null }) }); selected.value = null; await readRows(1) })
const openSettings = () => run(async () => { settings.value = await request(base + '/settings'); settingsOpen.value = true; await searchTargets('') })
const openDeferred = () => run(async () => { deferred.value = await request(base + '/deferred'); deferredOpen.value = true })
const saveSettings = () => run(async () => { const { idleDays, nearDays, pushEnabled, pushDay, pushTime, version } = settings.value!; settings.value = await request(base + '/settings', { method: 'PUT', body: JSON.stringify({ idleDays: idleDays ?? null, nearDays, pushEnabled, pushDay, pushTime, version }) }); await readRows(1) })
const saveRule = (kind: string, target: number, days: number | null) => run(async () => { settings.value = await request(`${base}/rules/${kind}/${target}`, { method:'PUT', body: JSON.stringify({ idleDays: days }) }); await readRows(1) })
let searchTicket = 0
let searchTimer: ReturnType<typeof setTimeout> | undefined
let searchCtrl: AbortController | undefined
function searchTargets(query: string) {
  const ticket = ++searchTicket
  if (searchTimer) clearTimeout(searchTimer)
  if (searchCtrl) { searchCtrl.abort(); searchCtrl = undefined }
  searchTimer = setTimeout(async () => {
    const ctrl = new AbortController()
    searchCtrl = ctrl
    try {
      const found = ruleKind.value === 'category'
        ? (await request<{ items: MaterialRecord[] }>('/api/lab/materials/categories?' + new URLSearchParams({ q: query, pageSize: '50' }), { signal: ctrl.signal })).items
        : (await listCatalog({ q: query, pageSize: 20 }, ctrl.signal)).items
      if (ticket === searchTicket) choices.value = found
    } catch (caught) {
      if (ticket === searchTicket && !ctrl.signal.aborted) report(caught)
    } finally {
      if (searchCtrl === ctrl) searchCtrl = undefined
    }
  }, query ? 250 : 0)
}
onMounted(() => load())
onBeforeUnmount(() => { searchTicket++; if (searchTimer) clearTimeout(searchTimer); searchCtrl?.abort() })
</script>

<style scoped>
.watch-bar { display:flex; flex-wrap:wrap; align-items:center; gap:8px; margin:8px 0; }
.watch-bar :deep(.el-select) { width:160px; }
.watch-bar :deep(.el-button + .el-button) { margin-left:0; }
</style>
