<template>
  <section class="labos-workspace" :aria-busy="busy">
    <div class="labos-list-toolbar"><strong>{{ inbox.filter(row => !row.read).length }} 条未读</strong><div class="labos-list-actions">
      <ElButton @click="load">刷新</ElButton><template v-if="configMode"><ElButton v-if="admin" @click="openChannel">钉钉机器人设置</ElButton>
      <ElButton v-if="admin" @click="openWatchSettings">预警推送规则</ElButton>
      <ElButton v-if="admin" type="primary" plain @click="pushNow">立即推送本月预警</ElButton>
      <ElButton @click="router.push('/materials/tools?watch=1')">处理库存预警</ElButton></template>
    </div></div>
    <ElAlert v-if="error && !channelOpen" type="error" :title="error" :closable="false" />
    <ElAlert v-if="success && !channelOpen" type="success" :title="success" :closable="false" />
    <ElEmpty v-if="!inbox.length && !busy" description="尚无库存预警通知" :image-size="64" />
    <ElCollapse v-else>
      <ElCollapseItem v-for="entry in inbox" :key="entry.month" :name="entry.month">
        <template #title><strong>{{ entry.month }} 库存预警（{{ entry.total }} 项）</strong><ElTag v-if="!entry.read" size="small" class="notice-tag">未读</ElTag></template>
        <p>{{ entry.createdAt }} · 钉钉：{{ robotLabels[entry.robotState] || '未发送' }} <ElButton v-if="!entry.read" link type="primary" :disabled="busy" @click="markRead(entry)">标为已读</ElButton></p>
        <ElTable v-if="entry.items.length" :data="entry.items" size="small" max-height="400">
          <ElTableColumn prop="name" label="物资" min-width="120"/><ElTableColumn prop="spec" label="规格"/><ElTableColumn prop="location" label="存放位置"/>
          <ElTableColumn label="预警日" min-width="96"><template #default="{ row }">{{ row.reminderOn || row.dueOn || '待核对' }}</template></ElTableColumn>
          <ElTableColumn label="有效期" min-width="102"><template #default="{ row }">{{ row.expiryDate || '—' }} <ElTag v-if="row.expired" size="small" type="danger">已到期</ElTag></template></ElTableColumn>
        </ElTable>
        <p v-else>本月未发现待处理库存预警。</p>
        <p v-if="entry.total > entry.items.length">此处保留前 {{ entry.items.length }} 项，完整清单在物资维护中查看。</p>
      </ElCollapseItem>
    </ElCollapse>
    <ElDialog v-model="channelOpen" title="钉钉机器人通知" width="min(540px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body @closed="clearInputs">
      <ElAlert v-if="error" type="error" :title="error" :closable="false" />
      <ElAlert v-if="success" type="success" :title="success" :closable="false" />
      <p>在钉钉群添加自定义机器人，安全设置选择「加签」。机器人消息对该钉钉群成员可见。</p>
      <ElForm label-position="top" :disabled="busy" @submit.prevent="saveChannel(false)">
        <ElFormItem label="渠道启用"><ElSwitch v-model="robot.enabled" /></ElFormItem>
        <ElFormItem label="机器人 Webhook"><ElInput v-model="robot.webhook" type="password" autocomplete="new-password" :placeholder="robot.configured ? '已保存，留空保留' : '粘贴钉钉官方 HTTPS 地址'" /></ElFormItem>
        <ElFormItem label="加签密钥"><ElInput v-model="robot.secret" type="password" autocomplete="new-password" :placeholder="robot.configured ? '已保存，留空保留' : '粘贴 SEC 开头的加签密钥'" /></ElFormItem>
        <ElButton type="primary" native-type="submit">保存渠道</ElButton>
        <ElButton :disabled="!robot.configured || !!(robot.webhook || robot.secret)" @click="test">发送测试</ElButton>
        <ElButton v-if="robot.configured" type="danger" plain @click="removeChannel">清除凭证</ElButton>
      </ElForm>
    </ElDialog>
    <ElDialog v-model="watchOpen" title="预警推送规则配置" width="min(560px, calc(100% - 24px))" class="labos-fit-dialog" append-to-body>
      <ElAlert v-if="error" type="error" :title="error" :closable="false" />
      <ElAlert v-if="success" type="success" :title="success" :closable="false" />
      <ElForm label-position="top" :disabled="busy" @submit.prevent="saveWatchSettings">
        <ElFormItem label="全局长期未使用提醒天数（留空则不按全局天数限制）">
          <ElInputNumber v-model="watchCfg.idleDays" :min="1" :max="3650" controls-position="right" />
        </ElFormItem>
        <ElFormItem label="临近预警提前天数（0-90 天）">
          <ElInputNumber v-model="watchCfg.nearDays" :min="0" :max="90" controls-position="right" />
        </ElFormItem>
        <ElFormItem label="开启每月定时自动推送">
          <ElSwitch v-model="watchCfg.pushEnabled" />
        </ElFormItem>
        <ElFormItem label="每月推送日（1-31 号）">
          <ElInputNumber v-model="watchCfg.pushDay" :min="1" :max="31" controls-position="right" />
        </ElFormItem>
        <ElFormItem label="推送时间（HH:MM）">
          <ElInput v-model="watchCfg.pushTime" placeholder="09:00" maxlength="5" />
        </ElFormItem>
        <ElButton type="primary" native-type="submit">保存推送规则</ElButton>
      </ElForm>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { useUserStore } from '@/store/modules/user'
import { request } from '@/api/labos-client'
import type { MaterialRecord } from '@/api/material-workbench'

const props = withDefaults(defineProps<{ configMode?: boolean }>(), { configMode: false })
const admin = computed(() => (useUserStore().info.roles || []).includes('admin'))
const router = useRouter(), base = '/api/lab/notifications'
const inbox = ref<MaterialRecord[]>([]), busy = ref(false), error = ref(''), success = ref(''), channelOpen = ref(false), watchOpen = ref(false)
const robot = reactive({ enabled: false, configured: false, version: 0, webhook: '', secret: '' })
const watchCfg = reactive<{ idleDays: number | undefined; nearDays: number; pushEnabled: boolean; pushDay: number; pushTime: string; version: number }>({
  idleDays: undefined, nearDays: 7, pushEnabled: false, pushDay: 1, pushTime: '09:00', version: 1
})
const robotLabels: Record<string,string> = { off: '未启用或无预警', sending: '等待确认', sent: '已发送', failed: '发送失败（站内通知已保留）' }
async function run(work: () => Promise<void>) { if (busy.value) return; busy.value = true; error.value = ''; success.value = ''; try { await work() } catch (caught) { error.value = caught instanceof Error ? caught.message : '操作失败。' } finally { busy.value = false } }
const load = () => run(async () => { inbox.value = await request(base) })
const markRead = (entry: MaterialRecord) => run(async () => { await request(`${base}/${entry.month}/read`, { method: 'POST' }); entry.read = true })
function clearInputs() { robot.webhook = ''; robot.secret = ''; error.value = ''; success.value = '' }
function populate(data: MaterialRecord) { Object.assign(robot, { enabled: data.robotEnabled, configured: data.robotConfigured, version: data.version, webhook: '', secret: '' }) }
const openChannel = () => run(async () => { populate(await request(base + '/channel')); channelOpen.value = true })
const saveChannel = (clear: boolean) => run(async () => { const { enabled, version, webhook, secret } = robot; populate(await request(base + '/channel', { method: 'PUT', body: JSON.stringify({ enabled: !clear && enabled, version, webhook: clear ? '' : webhook, secret: clear ? '' : secret, clear }) })); success.value = clear ? '钉钉凭证已清除。' : '钉钉渠道已保存。' })
async function removeChannel() { try { await ElMessageBox.confirm('停用钉钉渠道并清除机器人凭证？', '清除凭证'); await saveChannel(true) } catch { /* cancelled */ } }
const test = () => run(async () => { await request(base + '/channel/test', { method: 'POST' }); success.value = '钉钉已确认接收测试消息。' })
const pushNow = () => run(async () => { const res = await request<MaterialRecord>(base + '/push-now', { method: 'POST' }); inbox.value = await request(base); success.value = `已生成本月预警 ${res.itemCount ?? 0} 项（钉钉状态：${robotLabels[res.robotState] || res.robotState || '未启用'}）。` })
const openWatchSettings = () => run(async () => {
  const data = await request<MaterialRecord>('/api/lab/materials/watch/settings')
  Object.assign(watchCfg, {
    idleDays: data.idleDays ?? undefined,
    nearDays: data.nearDays ?? 7,
    pushEnabled: Boolean(data.pushEnabled),
    pushDay: data.pushDay ?? 1,
    pushTime: data.pushTime || '09:00',
    version: data.version ?? 1
  })
  watchOpen.value = true
})
const saveWatchSettings = () => run(async () => {
  const data = await request<MaterialRecord>('/api/lab/materials/watch/settings', {
    method: 'PUT',
    body: JSON.stringify({
      idleDays: watchCfg.idleDays ?? null,
      nearDays: watchCfg.nearDays,
      pushEnabled: watchCfg.pushEnabled,
      pushDay: watchCfg.pushDay,
      pushTime: watchCfg.pushTime,
      version: watchCfg.version
    })
  })
  watchCfg.version = data.version ?? watchCfg.version
  success.value = '预警推送规则已保存。'
})
onMounted(load)
</script>

<style scoped>
.notice-tag { margin-inline-start:8px; }
</style>
