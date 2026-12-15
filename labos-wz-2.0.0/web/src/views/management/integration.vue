<template>
  <section class="native-section integration-panel" aria-labelledby="integration-title" :aria-busy="busy">
    <div class="native-toolbar">
      <h2 id="integration-title">API 接入记录</h2>
      <div class="native-actions" v-if="canManage">
        <ElButton type="primary" :disabled="busy || !loaded" @click="openEditor()">新增接入</ElButton>
        <ElButton :loading="busy" @click="reload">刷新</ElButton>
      </div>
    </div>
    <p v-if="!canManage">只有系统管理员可以管理 API 接入。</p>
    <template v-else>
      <p v-if="error && !editing" class="labos-error" role="alert">{{ error }}</p>
      <p v-if="notice && !issuedToken" class="native-status" role="status">{{ notice }}</p>
      <div class="labos-table">
        <ArtTable :data="connections" :columns="columns" row-key="id" border :show-table-header="false"
          column-settings-key="material-api-connections" empty-height="auto" empty-text="暂无接入，可点击新增接入生成密钥。">
          <template #enabled="{ row }"><ElTag :type="row.enabled ? 'success' : 'info'">{{ row.enabled ? '已启用' : '已停用' }}</ElTag></template>
          <template #actions="{ row }">
            <div class="labos-row-actions integration-actions">
              <ElButton link type="primary" :disabled="busy || !loaded" @click="openEditor(row)">配置</ElButton>
              <ElButton link :disabled="busy || !loaded" @click="toggle(row)">{{ row.enabled ? '停用' : '启用' }}</ElButton>
              <ElButton link :disabled="busy || !loaded" @click="rotate(row)">轮换密钥</ElButton>
              <ElButton link type="danger" :disabled="busy || !loaded" @click="remove(row)">删除</ElButton>
            </div>
          </template>
        </ArtTable>
      </div>
      <details class="integration-help">
        <summary>衡析接入说明</summary>
        <p>在衡析「数据接入」填入接入地址与对应密钥。开通业务数据读取后，也可通过接口读取库存、申报、验收、领用、盘点及设备履历等明细。跨机器接入使用衡析可以访问的 HTTPS 地址。</p>
        <div v-if="manifestUrl" class="integration-fields">
          <label>接入地址<ElInput :model-value="manifestUrl" readonly /></label>
          <ElButton @click="copy(manifestUrl, '地址')">复制地址</ElButton>
        </div>
      </details>
    </template>
    <ElDialog v-model="editing" :title="selected ? '接入配置' : '新增 API 接入'" class="labos-fit-dialog"
      width="min(500px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false"
      :close-on-press-escape="!busy" :show-close="!busy">
      <ElForm id="integration-form" label-position="top" :disabled="busy" @submit.prevent="save">
        <ElFormItem label="接入名称" required><ElInput v-model="name" maxlength="80" aria-label="接入名称" placeholder="例如：衡析 · 公司运营" /></ElFormItem>
        <ElFormItem label="启用接入"><ElSwitch v-model="enabled" aria-label="启用接入" /></ElFormItem>
        <ElFormItem label="全部业务数据（只读）"><ElSwitch v-model="businessData" aria-label="全部业务数据（只读）" /><span class="business-scope-hint">衡析接入请开启，可读取库存、单据、设备等业务明细</span></ElFormItem>
      </ElForm>
      <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
      <template #footer>
        <ElButton :disabled="busy" @click="editing = false">取消</ElButton>
        <ElButton form="integration-form" native-type="submit" type="primary" :loading="busy" :disabled="!loaded || !name.trim()">{{ selected ? '保存' : '生成接入密钥' }}</ElButton>
      </template>
    </ElDialog>
    <ElDialog :model-value="Boolean(issuedToken)" title="复制接入信息" class="labos-fit-dialog"
      width="min(560px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false"
      @update:model-value="visible => { if (!visible) issuedToken = '' }">
      <p>此密钥只显示一次，请保存到接入系统的密钥字段。</p>
      <div class="integration-fields"><label>接入地址<ElInput :model-value="manifestUrl" readonly /></label><ElButton @click="copy(manifestUrl, '地址')">复制地址</ElButton></div>
      <div class="integration-fields"><label>接入密钥<ElInput :model-value="issuedToken" readonly /></label><ElButton type="primary" @click="copy(issuedToken, '密钥')">复制密钥</ElButton></div>
      <p v-if="notice" role="status">{{ notice }}</p>
      <template #footer><ElButton @click="issuedToken = ''">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import { adminError } from '@/api/native-admin'
import { LabosError, request } from '@/api/labos-client'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import type { ColumnOption } from '@/types/component'

type Connection = { id: string; name: string; enabled: boolean; version: number; businessData: boolean }
type Result = { connection: Connection; token: string }
const props = defineProps<{ canManage: boolean }>()
const endpoint = '/api/lab/integration/v1/connections'
const columns: ColumnOption[] = [
  { prop: 'name', label: '接入名称', minWidth: 180, disabled: true },
  { prop: 'enabled', label: '状态', width: 98, useSlot: true },
  { prop: 'businessData', label: '数据范围', minWidth: 122, formatter: row => row.businessData ? '全部业务数据' : '费用及出库' },
  { prop: 'actions', label: '操作', minWidth: 254, useSlot: true, disabled: true, className: 'labos-action-cell' }
]
const connections = ref<Connection[]>([]), loaded = ref(false), busy = ref(false)
const error = ref(''), notice = ref(''), manifestUrl = ref(''), issuedToken = ref('')
const editing = ref(false), selected = ref<Connection>(), name = ref(''), enabled = ref(true), businessData = ref(false)
const dirty = computed(() => Boolean(issuedToken.value) || (editing.value && (name.value !== (selected.value?.name ?? '') || enabled.value !== (selected.value?.enabled ?? true) || businessData.value !== (selected.value?.businessData ?? false))))
useUnsavedChanges({ busy, dirty, uncertain: false, onBlocked: message => { error.value = message } })

async function load() {
  const data = await request<{ items: Connection[]; manifestPath: string }>(endpoint)
  connections.value = data.items
  manifestUrl.value = location.origin + data.manifestPath
  loaded.value = true
}

async function reload() {
  if (!props.canManage || busy.value) return
  busy.value = true
  loaded.value = false
  error.value = ''
  try { await load() }
  catch (caught) { error.value = adminError(caught) }
  finally { busy.value = false }
}

function openEditor(row?: Connection) {
  selected.value = row
  name.value = row?.name ?? ''
  enabled.value = row?.enabled ?? true
  businessData.value = row?.businessData ?? false
  error.value = ''
  editing.value = true
}

function path(row: Connection, action = '') {
  return `${endpoint}/${row.id}${action}?version=${row.version}`
}

function remember(row: Connection) {
  if (connections.value.some(connection => connection.id === row.id)) {
    connections.value = connections.value.map(connection => connection.id === row.id ? row : connection)
  } else connections.value = [...connections.value, row]
}

async function mutate(operation: () => Promise<void>) {
  if (!props.canManage || busy.value || !loaded.value) return
  busy.value = true
  error.value = ''
  notice.value = ''
  try { await operation() }
  catch (caught) {
    if (caught instanceof LabosError && (caught.uncertain || caught.status === 409)) {
      try { await load() } catch { loaded.value = false }
      if (caught.uncertain) editing.value = false
      else if (selected.value) selected.value = connections.value.find(row => row.id === selected.value?.id) ?? selected.value
    }
    error.value = caught instanceof LabosError && caught.uncertain
      ? '操作结果未确认，请核对接入列表。若已生成记录但未收到密钥，可对该记录轮换密钥。'
      : adminError(caught)
  } finally { busy.value = false }
}

function save() {
  if (!name.value.trim()) return
  return mutate(async () => {
    const row = selected.value
    const body = JSON.stringify({ name: name.value.trim(), enabled: enabled.value, businessData: businessData.value })
    if (row) remember(await request<Connection>(path(row), { method: 'PATCH', body }))
    else {
      const result = await request<Result>(endpoint, { method: 'POST', body })
      remember(result.connection)
      issuedToken.value = result.token
    }
    editing.value = false
  })
}

function toggle(row: Connection) {
  if (row.enabled && !window.confirm(`停用「${row.name}」后，此密钥将暂停访问。确定停用？`)) return
  return mutate(async () => {
    remember(await request<Connection>(path(row), { method: 'PATCH', body: JSON.stringify({ enabled: !row.enabled }) }))
  })
}

function rotate(row: Connection) {
  if (!window.confirm(`轮换「${row.name}」的密钥后，旧密钥立即失效。确定轮换？`)) return
  return mutate(async () => {
    const result = await request<Result>(path(row, '/rotate'), { method: 'POST' })
    remember(result.connection)
    issuedToken.value = result.token
  })
}

function remove(row: Connection) {
  if (!window.confirm(`删除「${row.name}」并使其密钥失效？`)) return
  return mutate(async () => {
    await request(path(row), { method: 'DELETE' })
    connections.value = connections.value.filter(connection => connection.id !== row.id)
  })
}

async function copy(value: string, label: string) {
  try { await navigator.clipboard.writeText(value); notice.value = `已复制${label}。` }
  catch { notice.value = `无法访问剪贴板，请选中文本手动复制${label}。` }
}

onMounted(reload)
</script>

<style scoped>
.business-scope-hint { margin-inline-start: 10px; color: var(--el-text-color-secondary); }
.integration-panel { max-width: 980px; }
.integration-panel h2 { margin: 0; }
.integration-actions { flex-wrap: wrap; }
.integration-fields { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 8px 12px; align-items: end; margin: 12px 0; }
.integration-fields label { display: grid; gap: 4px; }
.integration-help { margin-top: 16px; }
.integration-help > summary { cursor: pointer; }
@media (max-width: 520px) { .integration-fields { grid-template-columns: minmax(0, 1fr); } .integration-fields .el-button { justify-self: start; } }
</style>
