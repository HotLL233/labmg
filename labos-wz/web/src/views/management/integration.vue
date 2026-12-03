<template>
  <section class="native-section integration-panel" aria-labelledby="integration-title" :aria-busy="busy">
    <div class="native-toolbar">
      <h2 id="integration-title">衡析 · 公司运营接入</h2>
      <ElTag :type="status === 'managed' || status === 'deployment' ? 'success' : 'info'">{{ statusLabel }}</ElTag>
    </div>
    <p>只读发布已确认的物资验收费用和已实际发放的领用／借用出库明细。衡析验证连接后自动同步完整快照，不用选择月份或配置字段映射。</p>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
    <p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <p v-if="!canManage">只有系统管理员可以查看接入状态和管理令牌。</p>
    <template v-else>
      <div v-if="manifestUrl" class="integration-fields">
        <label>接入地址（填入衡析）<ElInput :model-value="manifestUrl" readonly /></label>
        <ElButton @click="copy(manifestUrl, '接入地址')">复制地址</ElButton>
      </div>
      <div class="native-actions">
        <ElButton type="primary" :loading="busy" :disabled="!status" @click="changeCredential('POST')">{{ active ? '轮换令牌' : '生成接入令牌' }}</ElButton>
        <ElButton v-if="active" type="danger" plain :disabled="busy" @click="changeCredential('DELETE')">撤销令牌</ElButton>
        <ElButton :disabled="busy" @click="load">刷新状态</ElButton>
      </div>
      <details class="integration-help">
        <summary>接入步骤与费用接口</summary>
        <ol class="integration-steps">
          <li>在衡析「数据接入」填入接入地址、来源名称和专用令牌，测试连接并选择「物资费用」。</li>
          <li>同一批公司物资沿用原业务范围。跨机器时请用衡析可访问的 HTTPS 地址，并将其加入衡析允许列表。</li>
        </ol>
        <div v-if="datasetUrl" class="integration-fields">
          <label>物资费用接口（material-expenses）<ElInput :model-value="datasetUrl" readonly /></label>
          <ElButton @click="copy(datasetUrl, '费用接口')">复制接口</ElButton>
        </div>
      </details>
    </template>
    <ElDialog v-model="showToken" title="复制新接入令牌" width="min(560px, calc(100% - 24px))" :close-on-click-modal="false" @close="issuedToken = ''">
      <p>令牌仅展示这一次。请复制到衡析的专用令牌字段，不要放在 URL、聊天记录或日志里。</p>
      <ElInput :model-value="issuedToken" aria-label="新接入令牌" readonly />
      <template #footer><ElButton type="primary" @click="copy(issuedToken, '令牌')">复制令牌</ElButton><ElButton @click="showToken = false">关闭</ElButton></template>
      <p v-if="showToken && notice" class="native-status" role="status">{{ notice }}</p>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { adminError } from '@/api/native-admin'
import { LabosError, request } from '@/api/labos-client'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'

type Status = 'disabled' | 'managed' | 'deployment'
const props = defineProps<{ canManage: boolean }>()
const endpoint = '/api/lab/integration/v1/material-expenses/credential'
const status = ref<Status>(), busy = ref(false), error = ref(''), notice = ref('')
const manifestUrl = ref(''), datasetUrl = ref(''), issuedToken = ref(''), showToken = ref(false)
const active = computed(() => status.value === 'managed' || status.value === 'deployment')
const statusLabel = computed(() => status.value ? { disabled: '未启用', managed: '已启用', deployment: '已启用 · 部署配置' }[status.value] : '状态待查询')
useUnsavedChanges({ busy, dirty: showToken, uncertain: false, onBlocked: message => { error.value = message } })

async function load() {
  if (!props.canManage || busy.value) return
  busy.value = true; error.value = ''; notice.value = ''; status.value = undefined
  try {
    const data = await request<{ status: Status; manifestPath: string; datasetPath: string }>(endpoint)
    status.value = data.status
    manifestUrl.value = location.origin + data.manifestPath
    datasetUrl.value = location.origin + data.datasetPath
  } catch (caught) { error.value = adminError(caught) }
  finally { busy.value = false }
}

async function changeCredential(method: 'POST' | 'DELETE') {
  if (!props.canManage || busy.value || !status.value) return
  if (active.value && !window.confirm(method === 'POST'
    ? '生成新令牌会立即停用旧令牌。请随后在衡析已有连接中更新令牌，继续吗？'
    : '撤销令牌后，衡析无法继续同步物资费用。确定撤销？')) return
  busy.value = true; error.value = ''; notice.value = ''
  try {
    const data = await request<{ status: Status; token?: string }>(endpoint, { method })
    status.value = data.status
    if (data.token) { issuedToken.value = data.token; showToken.value = true }
    else notice.value = '接入令牌已撤销。'
  } catch (caught) {
    if (caught instanceof LabosError && caught.uncertain) {
      status.value = undefined
      error.value = '操作结果未确认。请先刷新状态；若令牌已被更换但未收到新令牌，可轮换后更新衡析连接。'
    } else error.value = adminError(caught)
  } finally { busy.value = false }
}

async function copy(value: string, label: string) {
  try { await navigator.clipboard.writeText(value); notice.value = `已复制${label}。` }
  catch { notice.value = `无法访问剪贴板，请手动选中${label}复制。` }
}

onMounted(load)
</script>

<style scoped>
.integration-panel { max-width: 900px; }
.integration-panel h2 { margin: 0; }
.integration-fields { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 10px 12px; align-items: end; margin: 16px 0; }
.integration-fields label { display: grid; gap: 4px; }
.integration-steps { list-style: decimal; padding-inline-start: 24px; margin: 16px 0; }
.integration-steps li + li { margin-top: 6px; }
.integration-help { margin-top: 16px; padding-top: 12px; border-top: 1px solid var(--labos-border); }
.integration-help > summary { cursor: pointer; }
@media (max-width: 520px) { .integration-fields { grid-template-columns: minmax(0, 1fr); } .integration-fields .el-button { justify-self: start; } }
</style>
