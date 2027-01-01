<template>
  <section class="labos-workspace" :aria-busy="busy">
    <ElAlert v-if="error" type="error" :title="error" :closable="true" @close="error = ''" />
    <ElAlert v-if="success" type="success" :title="success" :closable="true" @close="success = ''" />

    <!-- Personal Inbox Mode (Top-right Bell) -->
    <template v-if="!configMode">
      <div class="labos-list-toolbar">
        <div class="labos-list-actions">
          <strong>站内收件箱</strong>
          <ElCheckbox v-model="inboxUnreadOnly" @change="loadInbox(1)">只看未读</ElCheckbox>
          <ElInput v-model="inboxQuery" class="ntf-search-pill" placeholder="搜索标题或内容" clearable style="width: 240px" @keyup.enter="loadInbox(1)" @clear="loadInbox(1)" />
          <ElButton @click="loadInbox(1)">查询</ElButton>
        </div>
        <div class="labos-list-actions">
          <ElButton :disabled="busy || !inboxItems.some(i => !i.isRead)" @click="markAllInboxRead">全部标为已读</ElButton>
          <ElButton @click="loadInbox(inboxPage)">刷新</ElButton>
        </div>
      </div>
      <ElEmpty v-if="!inboxItems.length && !busy" description="暂无站内通知" :image-size="64" />
      <div v-else class="ntf-inbox-list">
        <div v-for="item in inboxItems" :key="item.id" class="ntf-inbox-item" :class="{ unread: !item.isRead }" @click="openInboxItem(item)">
          <div class="ntf-inbox-head">
            <span class="ntf-inbox-title">{{ item.title }}</span>
            <span class="ntf-inbox-meta">
              <ElTag v-if="!item.isRead" size="small" type="danger">未读</ElTag>
              <span>{{ item.createdAt?.slice(0, 19).replace('T', ' ') }}</span>
            </span>
          </div>
          <pre v-if="item.body" class="ntf-inbox-body">{{ item.body }}</pre>
        </div>
      </div>
      <ElPagination v-if="inboxTotal > 20" layout="total, prev, pager, next" :page-size="20" :current-page="inboxPage" :total="inboxTotal" @current-change="loadInbox" />
    </template>

    <!-- Admin Management Console Mode (管理 -> 通知中心: 5 Tabs) -->
    <template v-else>
      <div class="ntf-summary-strip" v-if="summary">
        <span>待发送: <strong>{{ summary.counts?.pending ?? 0 }}</strong></span>
        <span>重试中: <strong>{{ summary.counts?.retry ?? 0 }}</strong></span>
        <span>已送达: <strong>{{ summary.counts?.sent ?? 0 }}</strong></span>
        <span>部分送达: <strong>{{ summary.counts?.partial ?? 0 }}</strong></span>
        <span>失败: <strong class="ntf-err">{{ summary.counts?.failed ?? 0 }}</strong></span>
        <span>已跳过: <strong>{{ summary.counts?.skipped ?? 0 }}</strong></span>
        <div class="labos-list-actions" style="margin-left: auto">
          <ElButton size="small" @click="openWatchSettings">预警推送规则</ElButton>
          <ElButton size="small" type="primary" plain @click="pushWatchNow">立即推送本月预警</ElButton>
          <ElButton size="small" type="primary" @click="processOutbox">处理待发送</ElButton>
        </div>
      </div>

      <ElTabs v-model="activeTab" class="ntf-subtabs" @tab-change="onTabChange">
        <!-- Tab 1: 通知事件 -->
        <ElTabPane label="通知事件" name="events">
          <div class="labos-list-toolbar">
            <ElSelect v-model="eventStatus" class="ntf-status-select" placeholder="全部状态" clearable style="width: 156px" @change="loadEvents(1)">
              <ElOption label="待发送" value="pending" />
              <ElOption label="重试中" value="retry" />
              <ElOption label="已送达" value="sent" />
              <ElOption label="部分送达" value="partial" />
              <ElOption label="失败" value="failed" />
              <ElOption label="已跳过" value="skipped" />
            </ElSelect>
            <ElButton @click="loadEvents(eventPage)">刷新</ElButton>
          </div>
          <ElTable :data="events" size="small" border>
            <ElTableColumn prop="id" label="ID" width="68" />
            <ElTableColumn label="事件类型" min-width="140">
              <template #default="{ row }">{{ eventTypeLabel(row.eventType) }}</template>
            </ElTableColumn>
            <ElTableColumn prop="dedupeKey" label="幂等键" min-width="180" show-overflow-tooltip />
            <ElTableColumn prop="status" label="状态" width="94">
              <template #default="{ row }">
                <ElTag size="small" :type="statusTagType(row.status)">{{ statusLabel(row.status) }}</ElTag>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="failures" label="失败次数" width="84" align="right" />
            <ElTableColumn label="说明" min-width="160" show-overflow-tooltip>
              <template #default="{ row }">{{ row.statusReason || '—' }}</template>
            </ElTableColumn>
            <ElTableColumn label="更新时间" width="156">
              <template #default="{ row }">{{ row.updatedAt?.slice(0, 19).replace('T', ' ') }}</template>
            </ElTableColumn>
            <ElTableColumn label="操作" width="84">
              <template #default="{ row }">
                <ElButton v-if="['failed', 'partial', 'skipped'].includes(row.status)" link type="primary" @click="openRetry(row)">补发</ElButton>
                <span v-else class="labos-count">—</span>
              </template>
            </ElTableColumn>
          </ElTable>
          <ElPagination v-if="eventTotal > 20" layout="total, prev, pager, next" :page-size="20" :current-page="eventPage" :total="eventTotal" @current-change="loadEvents" />
        </ElTabPane>

        <!-- Tab 2: 发送记录 -->
        <ElTabPane label="发送记录" name="deliveries">
          <div class="labos-list-toolbar">
            <span>外部渠道（钉钉群）投递明细</span>
            <ElButton @click="loadDeliveries(deliveryPage)">刷新</ElButton>
          </div>
          <ElTable :data="deliveries" size="small" border>
            <ElTableColumn prop="eventId" label="事件ID" width="76" />
            <ElTableColumn label="事件类型" min-width="130">
              <template #default="{ row }">{{ eventTypeLabel(row.eventType) }}</template>
            </ElTableColumn>
            <ElTableColumn prop="channelName" label="渠道" min-width="130" />
            <ElTableColumn prop="status" label="状态" width="88">
              <template #default="{ row }">
                <ElTag size="small" :type="statusTagType(row.status)">{{ statusLabel(row.status) }}</ElTag>
              </template>
            </ElTableColumn>
            <ElTableColumn prop="attempts" label="尝试" width="64" align="right" />
            <ElTableColumn prop="lastError" label="错误信息" min-width="180" show-overflow-tooltip />
            <ElTableColumn label="发送时间" width="156">
              <template #default="{ row }">{{ (row.sentAt || row.updatedAt)?.slice(0, 19).replace('T', ' ') }}</template>
            </ElTableColumn>
          </ElTable>
          <ElPagination v-if="deliveryTotal > 20" layout="total, prev, pager, next" :page-size="20" :current-page="deliveryPage" :total="deliveryTotal" @current-change="loadDeliveries" />
        </ElTabPane>

        <!-- Tab 3: 规则与渠道 -->
        <ElTabPane label="规则与渠道" name="rules">
          <div class="ntf-link-row">
            <span>公网跳转基址：</span>
            <ElInput v-model="publicBaseUrl" placeholder="例如 https://lab.example.com/wz" style="max-width: 340px" />
            <ElButton @click="savePublicUrl">保存地址</ElButton>
          </div>

          <div class="labos-list-toolbar">
            <strong>外部推送渠道（钉钉群机器人）</strong>
            <ElButton type="primary" size="small" @click="openChannelDialog()">新建渠道</ElButton>
          </div>
          <ElTable :data="channels" size="small" border>
            <ElTableColumn prop="name" label="渠道名称" min-width="150" />
            <ElTableColumn prop="channelType" label="类型" width="130" />
            <ElTableColumn label="配置状态" width="110">
              <template #default="{ row }">{{ row.configured ? (row.hasSecret ? '已配置+加签' : '已配置') : '未配置' }}</template>
            </ElTableColumn>
            <ElTableColumn label="启用" width="74">
              <template #default="{ row }"><ElTag size="small" :type="row.isActive ? 'success' : 'info'">{{ row.isActive ? '启用' : '停用' }}</ElTag></template>
            </ElTableColumn>
            <ElTableColumn label="操作" width="190">
              <template #default="{ row }">
                <ElButton link type="primary" @click="openChannelDialog(row)">编辑</ElButton>
                <ElButton link @click="testChannel(row.id)">测试</ElButton>
                <ElButton link type="danger" @click="deleteChannel(row.id)">删除</ElButton>
              </template>
            </ElTableColumn>
          </ElTable>

          <div class="labos-list-toolbar" style="margin-top: 14px">
            <strong>路由与接收规则（优先级：台账+区域 &gt; 台账 &gt; 区域 &gt; 普通 &gt; 默认兜底）</strong>
            <ElButton type="primary" size="small" @click="openRuleDialog()">新建规则</ElButton>
          </div>
          <ElTable :data="rules" size="small" border>
            <ElTableColumn prop="name" label="规则名称" min-width="150" />
            <ElTableColumn label="事件类型" min-width="120">
              <template #default="{ row }">{{ eventTypeLabel(row.eventType) }}</template>
            </ElTableColumn>
            <ElTableColumn label="所属台账" width="120">
              <template #default="{ row }">{{ ledgerScopeLabel(row.ledgerScope || row.warehouseScope) }}</template>
            </ElTableColumn>
            <ElTableColumn label="钉钉渠道" min-width="110">
              <template #default="{ row }">{{ row.channelName || '仅站内信' }}</template>
            </ElTableColumn>
            <ElTableColumn label="@策略" width="108">
              <template #default="{ row }">{{ row.dingtalkFollowRecipients ? '@站内接收人' : (row.dingtalkMentionUserIds?.length ? `@指定${row.dingtalkMentionUserIds.length}人` : '不 @') }}</template>
            </ElTableColumn>
            <ElTableColumn label="类型/状态" width="105">
              <template #default="{ row }">
                <ElTag size="small" :type="row.isActive ? 'success' : 'info'">{{ row.isDefault ? '默认' : '自定义' }}·{{ row.isActive ? '启' : '停' }}</ElTag>
              </template>
            </ElTableColumn>
            <ElTableColumn label="操作" width="110">
              <template #default="{ row }">
                <ElButton link type="primary" @click="openRuleDialog(row)">编辑</ElButton>
                <ElButton link type="danger" @click="deleteRule(row.id)">删除</ElButton>
              </template>
            </ElTableColumn>
          </ElTable>
        </ElTabPane>

        <!-- Tab 4: 内容模板 -->
        <ElTabPane label="内容模板" name="templates">
          <ElTable :data="templates" size="small" border>
            <ElTableColumn prop="name" label="业务事件" width="130" />
            <ElTableColumn prop="eventKey" label="模板Key" width="140" />
            <ElTableColumn prop="title" label="标题模板" min-width="220" show-overflow-tooltip />
            <ElTableColumn prop="footer" label="页脚提示" min-width="180" show-overflow-tooltip />
            <ElTableColumn label="操作" width="84">
              <template #default="{ row }">
                <ElButton link type="primary" @click="openTemplateDialog(row)">编辑</ElButton>
              </template>
            </ElTableColumn>
          </ElTable>
        </ElTabPane>

        <!-- Tab 5: 身份绑定 -->
        <ElTabPane label="身份绑定" name="contacts">
          <div class="labos-list-toolbar">
            <span>绑定系统账号对应的钉钉手机号，用于群消息自动 @ 提醒</span>
            <ElButton type="primary" size="small" @click="saveContacts">保存绑定</ElButton>
          </div>
          <ElTable :data="contacts" size="small" border>
            <ElTableColumn prop="userName" label="登录账号" width="130" />
            <ElTableColumn prop="nickName" label="姓名" width="130" />
            <ElTableColumn label="钉钉手机号" min-width="180">
              <template #default="{ row }"><ElInput v-model="row.mobile" size="small" placeholder="11位手机号" maxlength="20" /></template>
            </ElTableColumn>
            <ElTableColumn label="钉钉 UserId（可选）" min-width="180">
              <template #default="{ row }"><ElInput v-model="row.dingtalkUserId" size="small" placeholder="可选" maxlength="64" /></template>
            </ElTableColumn>
          </ElTable>
        </ElTabPane>
      </ElTabs>
    </template>

    <!-- Dialogs -->
    <ElDialog v-model="channelDialog" :title="channelForm.id ? '编辑钉钉渠道' : '新建钉钉渠道'" width="min(520px, calc(100% - 24px))" append-to-body>
      <ElForm label-position="top">
        <ElFormItem label="渠道名称"><ElInput v-model="channelForm.name" placeholder="例如：实验室物资预警群" /></ElFormItem>
        <ElFormItem label="Webhook 地址"><ElInput v-model="channelForm.webhookUrl" type="password" autocomplete="new-password" :placeholder="channelForm.id ? '已保存，留空保留' : 'https://oapi.dingtalk.com/robot/send?access_token=...'" /></ElFormItem>
        <ElFormItem label="加签密钥 (Secret)"><ElInput v-model="channelForm.secret" type="password" autocomplete="new-password" :placeholder="channelForm.id ? '已保存，留空保留' : 'SEC...'" /></ElFormItem>
        <ElFormItem label="启用状态"><ElSwitch v-model="channelForm.isActive" /></ElFormItem>
      </ElForm>
      <template #footer><ElButton @click="channelDialog = false">取消</ElButton><ElButton type="primary" @click="saveChannel">保存</ElButton></template>
    </ElDialog>

    <ElDialog v-model="ruleDialog" :title="ruleForm.id ? '编辑通知规则' : '新建通知规则'" width="min(620px, calc(100% - 24px))" append-to-body>
      <ElForm label-position="top">
        <ElFormItem label="规则名称"><ElInput v-model="ruleForm.name" /></ElFormItem>
        <ElFormItem label="触发事件">
          <ElSelect v-model="ruleForm.eventType" style="width: 100%">
            <ElOption v-for="(lbl, key) in eventLabels" :key="key" :label="lbl" :value="key" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="所属台账（留空不限）">
          <ElSelect v-model="ruleForm.warehouseScope" clearable style="width: 100%">
            <ElOption label="试剂耗材台账" value="REAGENT_CONSUMABLE" />
            <ElOption label="办公劳保台账" value="OFFICE" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="钉钉渠道（留空仅发站内信）">
          <ElSelect v-model="ruleForm.channelId" clearable style="width: 100%">
            <ElOption v-for="c in channels" :key="c.id" :label="c.name" :value="c.id" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="站内接收人（留空按事件默认角色）">
          <ElSelect v-model="ruleForm.recipientUserIds" multiple filterable style="width: 100%">
            <ElOption v-for="u in contacts" :key="u.userId" :label="`${u.nickName} (${u.userName})`" :value="u.userId" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="钉钉 @ 指定人员">
          <ElSelect v-model="ruleForm.dingtalkMentionUserIds" multiple filterable style="width: 100%">
            <ElOption v-for="u in contacts" :key="u.userId" :label="`${u.nickName} (${u.mobile || '未绑手机'})`" :value="u.userId" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="钉钉同步 @ 本规则站内接收人"><ElSwitch v-model="ruleForm.dingtalkFollowRecipients" /></ElFormItem>
        <ElFormItem label="设为默认兜底规则"><ElSwitch v-model="ruleForm.isDefault" /></ElFormItem>
        <ElFormItem label="启用"><ElSwitch v-model="ruleForm.isActive" /></ElFormItem>
      </ElForm>
      <template #footer><ElButton @click="ruleDialog = false">取消</ElButton><ElButton type="primary" @click="saveRule">保存</ElButton></template>
    </ElDialog>

    <ElDialog v-model="templateDialog" :title="`编辑模板：${templateForm.name}`" width="min(620px, calc(100% - 24px))" append-to-body>
      <ElForm label-position="top">
        <ElFormItem label="标题模板（支持 {{单号}} / {{申报人}} / {{物资名称}} / {{月份}} 等）"><ElInput v-model="templateForm.title" /></ElFormItem>
        <ElFormItem label="页脚提示"><ElInput v-model="templateForm.footer" /></ElFormItem>
        <ElFormItem label="字段显示配置">
          <ElTable :data="templateForm.fieldConfig" size="small" border>
            <ElTableColumn prop="key" label="字段" width="110" />
            <ElTableColumn label="显示标签"><template #default="{ row }"><ElInput v-model="row.label" size="small" /></template></ElTableColumn>
            <ElTableColumn label="显示" width="64"><template #default="{ row }"><ElCheckbox v-model="row.visible" /></template></ElTableColumn>
            <ElTableColumn label="加粗" width="64"><template #default="{ row }"><ElCheckbox v-model="row.bold" /></template></ElTableColumn>
            <ElTableColumn label="排序" width="84"><template #default="{ row }"><ElInputNumber v-model="row.sortOrder" size="small" :min="1" :max="99" controls-position="right" style="width: 68px" /></template></ElTableColumn>
          </ElTable>
        </ElFormItem>
      </ElForm>
      <template #footer><ElButton @click="templateDialog = false">取消</ElButton><ElButton type="primary" @click="saveTemplate">保存</ElButton></template>
    </ElDialog>

    <ElDialog v-model="retryDialog" title="人工补发通知事件" width="min(480px, calc(100% - 24px))" append-to-body>
      <ElForm label-position="top">
        <ElFormItem label="补发原因（必填，将记入审计日志）"><ElInput v-model="retryReason" type="textarea" :rows="3" maxlength="500" /></ElFormItem>
      </ElForm>
      <template #footer><ElButton @click="retryDialog = false">取消</ElButton><ElButton type="primary" @click="confirmRetry">确认补发</ElButton></template>
    </ElDialog>

    <ElDialog v-model="watchOpen" title="预警推送规则配置" width="min(520px, calc(100% - 24px))" append-to-body>
      <ElForm label-position="top">
        <ElFormItem label="全局长期未使用提醒天数"><ElInputNumber v-model="watchCfg.idleDays" :min="1" :max="3650" controls-position="right" /></ElFormItem>
        <ElFormItem label="临近预警提前天数（0-90 天）"><ElInputNumber v-model="watchCfg.nearDays" :min="0" :max="90" controls-position="right" /></ElFormItem>
        <ElFormItem label="开启每月定时自动推送"><ElSwitch v-model="watchCfg.pushEnabled" /></ElFormItem>
        <ElFormItem label="每月推送日（1-31 号）"><ElInputNumber v-model="watchCfg.pushDay" :min="1" :max="31" controls-position="right" /></ElFormItem>
        <ElFormItem label="推送时间（HH:MM）"><ElInput v-model="watchCfg.pushTime" placeholder="09:00" maxlength="5" /></ElFormItem>
      </ElForm>
      <template #footer><ElButton @click="watchOpen = false">取消</ElButton><ElButton type="primary" @click="saveWatchSettings">保存推送规则</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { request } from '@/api/labos-client'

const props = withDefaults(defineProps<{ configMode?: boolean }>(), { configMode: false })
const router = useRouter()
const base = '/api/lab/notifications'
const busy = ref(false), error = ref(''), success = ref('')

const eventLabels: Record<string, string> = {
  request_submitted: '物资申报提交',
  request_approved: '物资申报通过',
  request_rejected: '物资申报退回',
  arrival_received: '到货验收入库',
  issue_submitted: '物资领用申请',
  issue_processed: '物资领用办理结果',
  watch_warning: '库存预警推送'
}
const eventTypeLabel = (k: string) => eventLabels[k] || k
const ledgerScopeLabel = (scope?: string) => {
  if (!scope) return '全部'
  if (scope === 'REAGENT_CONSUMABLE') return '试剂耗材台账'
  if (scope === 'OFFICE') return '办公劳保台账'
  return scope
}
const statusLabels: Record<string, string> = {
  pending: '待发送',
  retry: '重试中',
  sent: '已送达',
  partial: '部分送达',
  failed: '失败',
  skipped: '已跳过'
}
const statusLabel = (s: string) => statusLabels[s] || s || '—'
const statusTagType = (s: string) => (s === 'sent' ? 'success' : s === 'failed' ? 'danger' : s === 'partial' || s === 'retry' ? 'warning' : 'info')

async function run(work: () => Promise<void>) {
  if (busy.value) return
  busy.value = true; error.value = ''; success.value = ''
  try { await work() } catch (e) { error.value = e instanceof Error ? e.message : '操作失败。' } finally { busy.value = false }
}

// Personal Inbox
const inboxItems = ref<any[]>([]), inboxTotal = ref(0), inboxPage = ref(1), inboxUnreadOnly = ref(false), inboxQuery = ref('')
const loadInbox = (page = 1) => run(async () => {
  inboxPage.value = page
  const q = new URLSearchParams({ page: String(page), pageSize: '20', unreadOnly: String(inboxUnreadOnly.value), q: inboxQuery.value.trim() })
  const res = await request<{ items: any[]; total: number }>(`${base}/inbox/page?${q}`)
  inboxItems.value = res.items || []; inboxTotal.value = res.total || 0
})
const openInboxItem = (item: any) => run(async () => {
  if (!item.isRead) {
    await request(`${base}/inbox/${item.id}/read`, { method: 'PUT' })
    item.isRead = true
    window.dispatchEvent(new Event('labos-inbox-changed'))
  }
  if (item.targetUrl) router.push(item.targetUrl)
})
const markAllInboxRead = () => run(async () => {
  await request(`${base}/inbox/read-all`, { method: 'PUT' })
  inboxItems.value.forEach(i => { i.isRead = true })
  window.dispatchEvent(new Event('labos-inbox-changed'))
  success.value = '已全部标为已读。'
})

// Admin Console (5 Tabs)
const activeTab = ref('events')
const summary = ref<any>(null), publicBaseUrl = ref('')
const events = ref<any[]>([]), eventTotal = ref(0), eventPage = ref(1), eventStatus = ref('')
const deliveries = ref<any[]>([]), deliveryTotal = ref(0), deliveryPage = ref(1)
const channels = ref<any[]>([]), rules = ref<any[]>([]), templates = ref<any[]>([]), contacts = ref<any[]>([])

const loadSummary = async () => {
  summary.value = await request(`${base}/summary`)
  publicBaseUrl.value = summary.value?.publicBaseUrl || ''
}
const loadEvents = (page = 1) => run(async () => {
  eventPage.value = page
  const q = new URLSearchParams({ page: String(page), pageSize: '20', status: eventStatus.value || '' })
  const [res] = await Promise.all([
    request<{ items: any[]; total: number }>(`${base}/events?${q}`),
    loadSummary()
  ])
  events.value = res.items || []; eventTotal.value = res.total || 0
})
const loadDeliveries = (page = 1) => run(async () => {
  deliveryPage.value = page
  const res = await request<{ items: any[]; total: number }>(`${base}/deliveries/page?page=${page}&pageSize=20`)
  deliveries.value = res.items || []; deliveryTotal.value = res.total || 0
})
const loadRulesAndChannels = () => run(async () => {
  const [ch, rl, ct] = await Promise.all([
    request<any[]>(`${base}/channels`),
    request<any[]>(`${base}/rules`),
    request<any[]>(`${base}/dingtalk-contacts`),
    loadSummary()
  ])
  channels.value = ch || []; rules.value = rl || []; contacts.value = ct || []
})
const loadTemplates = () => run(async () => { templates.value = await request<any[]>(`${base}/business-templates`) || [] })
const loadContacts = () => run(async () => { contacts.value = await request<any[]>(`${base}/dingtalk-contacts`) || [] })

function onTabChange(tab: string | number) {
  if (tab === 'events') void loadEvents(1)
  else if (tab === 'deliveries') void loadDeliveries(1)
  else if (tab === 'rules') void loadRulesAndChannels()
  else if (tab === 'templates') void loadTemplates()
  else if (tab === 'contacts') void loadContacts()
}

const processOutbox = () => run(async () => {
  const res = await request<{ processed: number }>(`${base}/process`, { method: 'POST' })
  success.value = `已处理 ${res.processed} 条待发送事件。`
  await loadEvents(eventPage.value)
})

const retryDialog = ref(false), retryEventId = ref(0), retryReason = ref('')
function openRetry(row: any) { retryEventId.value = row.id; retryReason.value = ''; retryDialog.value = true }
const confirmRetry = () => run(async () => {
  await request(`${base}/events/${retryEventId.value}/retry`, { method: 'POST', body: JSON.stringify({ reason: retryReason.value }) })
  retryDialog.value = false; success.value = '已提交补发。'; await loadEvents(eventPage.value)
})

const savePublicUrl = () => run(async () => {
  await request(`${base}/link-settings`, { method: 'PUT', body: JSON.stringify({ publicBaseUrl: publicBaseUrl.value }) })
  success.value = '公网跳转基址已保存。'
})

const channelDialog = ref(false)
const channelForm = reactive<Record<string, any>>({ id: 0, name: '', webhookUrl: '', secret: '', isActive: true })
function openChannelDialog(row?: any) {
  Object.assign(channelForm, row ? { id: row.id, name: row.name, webhookUrl: '', secret: '', isActive: row.isActive } : { id: 0, name: '', webhookUrl: '', secret: '', isActive: true })
  channelDialog.value = true
}
const saveChannel = () => run(async () => {
  const url = channelForm.id ? `${base}/channels/${channelForm.id}` : `${base}/channels`
  await request(url, { method: channelForm.id ? 'PUT' : 'POST', body: JSON.stringify(channelForm) })
  channelDialog.value = false; success.value = '渠道已保存。'; await loadRulesAndChannels()
})
const testChannel = (id: number) => run(async () => { await request(`${base}/channels/${id}/test`, { method: 'POST' }); success.value = '测试消息发送成功。' })
async function deleteChannel(id: number) {
  try { await ElMessageBox.confirm('确认删除该通知渠道？', '删除渠道'); await run(async () => { await request(`${base}/channels/${id}`, { method: 'DELETE' }); await loadRulesAndChannels() }) } catch { /* cancelled */ }
}

const ruleDialog = ref(false)
const ruleForm = reactive<any>({ id: 0, name: '', eventType: 'request_submitted', warehouseScope: '', regionId: 0, channelId: null, recipientUserIds: [], dingtalkMentionUserIds: [], dingtalkFollowRecipients: false, isDefault: false, isActive: true })
function openRuleDialog(row?: any) {
  Object.assign(ruleForm, row ? { ...row, warehouseScope: row.ledgerScope ?? row.warehouseScope ?? '' } : { id: 0, name: '', eventType: 'request_submitted', warehouseScope: '', regionId: 0, channelId: null, recipientUserIds: [], dingtalkMentionUserIds: [], dingtalkFollowRecipients: false, isDefault: false, isActive: true })
  ruleDialog.value = true
}
const saveRule = () => run(async () => {
  const url = ruleForm.id ? `${base}/rules/${ruleForm.id}` : `${base}/rules`
  const payload = { ...ruleForm, ledgerScope: ruleForm.warehouseScope || '', warehouseScope: ruleForm.warehouseScope || '' }
  await request(url, { method: ruleForm.id ? 'PUT' : 'POST', body: JSON.stringify(payload) })
  ruleDialog.value = false; success.value = '规则已保存。'; await loadRulesAndChannels()
})
async function deleteRule(id: number) {
  try { await ElMessageBox.confirm('确认删除该规则？', '删除规则'); await run(async () => { await request(`${base}/rules/${id}`, { method: 'DELETE' }); await loadRulesAndChannels() }) } catch { /* cancelled */ }
}

const templateDialog = ref(false)
const templateForm = reactive<any>({ eventKey: '', name: '', title: '', footer: '', fieldConfig: [] })
function openTemplateDialog(row: any) {
  Object.assign(templateForm, { eventKey: row.eventKey, name: row.name, title: row.title, footer: row.footer, fieldConfig: JSON.parse(JSON.stringify(row.fieldConfig || [])) })
  templateDialog.value = true
}
const saveTemplate = () => run(async () => {
  await request(`${base}/business-templates/${templateForm.eventKey}`, { method: 'PUT', body: JSON.stringify(templateForm) })
  templateDialog.value = false; success.value = '模板已保存。'; await loadTemplates()
})

const saveContacts = () => run(async () => {
  await request(`${base}/dingtalk-contacts`, { method: 'PUT', body: JSON.stringify({ items: contacts.value }) })
  success.value = '钉钉手机号绑定已保存。'
})

// Watch settings & push now
const watchOpen = ref(false)
const watchCfg = reactive<Record<string, any>>({
  idleDays: undefined, nearDays: 7, pushEnabled: false, pushDay: 1, pushTime: '09:00', version: 1
})
const openWatchSettings = () => run(async () => {
  const data = await request<any>('/api/lab/materials/watch/settings')
  Object.assign(watchCfg, { idleDays: data.idleDays ?? undefined, nearDays: data.nearDays ?? 7, pushEnabled: Boolean(data.pushEnabled), pushDay: data.pushDay ?? 1, pushTime: data.pushTime || '09:00', version: data.version ?? 1 })
  watchOpen.value = true
})
const saveWatchSettings = () => run(async () => {
  await request('/api/lab/materials/watch/settings', { method: 'PUT', body: JSON.stringify(watchCfg) })
  watchOpen.value = false; success.value = '预警推送规则已保存。'
})
const pushWatchNow = () => run(async () => {
  const res = await request<any>(`${base}/push-now`, { method: 'POST' })
  success.value = `已生成本月预警 ${res.itemCount ?? 0} 项并进入通知队列。`
  await loadEvents(1)
})

onMounted(() => {
  if (props.configMode) void loadEvents(1)
  else void loadInbox(1)
})
</script>

<style scoped>
.ntf-summary-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 16px;
  padding: 9px 14px;
  margin-bottom: 10px;
  border: 1px solid var(--labos-border-subtle);
  border-radius: 12px;
  background: var(--labos-surface-soft);
  font-size: 13px;
  color: var(--labos-text-regular);
}
.ntf-summary-strip strong { font-variant-numeric: tabular-nums; color: var(--labos-text); }
.ntf-err { color: #c5221f !important; }
.ntf-link-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 10px; font-size: 13px; }
.ntf-search-pill :deep(.el-input__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  box-shadow: 0 0 0 1px transparent inset;
  padding-inline: 14px;
}
.ntf-search-pill :deep(.el-input__wrapper.is-focus) {
  background: #fff;
  box-shadow: 0 0 0 1.5px var(--labos-primary) inset;
}
.ntf-status-select :deep(.el-select__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-soft);
}
.ntf-subtabs :deep(.el-tabs__nav-wrap::after),
.ntf-subtabs :deep(.el-tabs__active-bar) { display: none; }
.ntf-subtabs :deep(.el-tabs__nav) { display: flex; gap: 6px; padding: 2px 0; }
.ntf-subtabs :deep(.el-tabs__item) {
  height: 30px;
  line-height: 30px;
  padding: 0 13px !important;
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  color: var(--labos-text-regular);
  font-size: 13px;
}
.ntf-subtabs :deep(.el-tabs__item.is-active) {
  background: var(--labos-primary-tonal);
  color: var(--labos-primary-ink);
  font-weight: 600;
}
.ntf-inbox-list { display: grid; gap: 8px; }
.ntf-inbox-item {
  padding: 11px 15px;
  border: 1px solid var(--labos-border-subtle);
  border-radius: 12px;
  background: var(--labos-surface);
  cursor: pointer;
  transition: background-color 0.15s ease, border-color 0.15s ease;
}
.ntf-inbox-item:hover { background: var(--labos-surface-soft); border-color: #c6dafc; }
.ntf-inbox-item.unread { border-left: 3px solid var(--labos-primary); background: #f3f7fe; }
.ntf-inbox-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
.ntf-inbox-title { font-weight: 600; font-size: 14px; color: var(--labos-text); }
.ntf-inbox-meta { display: flex; align-items: center; gap: 8px; color: var(--labos-muted); font-size: 12px; font-variant-numeric: tabular-nums; }
.ntf-inbox-body { margin: 5px 0 0; font-family: inherit; font-size: 13px; line-height: 1.55; color: var(--labos-muted); white-space: pre-wrap; }
</style>
