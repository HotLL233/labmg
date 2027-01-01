<template>
  <section class="native-section sso-panel" aria-labelledby="sso-title" :aria-busy="busy">
    <div class="native-toolbar">
      <div class="sso-header-copy">
        <h2 id="sso-title">LabFlow SSO 与共用登录接入</h2>
        <p class="labos-count">支持管理员直接配置共享密钥与 LabFlow 内网地址，保存后立即生效，无需重启服务。</p>
      </div>
      <div v-if="canManage" class="native-actions">
        <ElButton :loading="busy" @click="reload">刷新</ElButton>
      </div>
    </div>

    <p v-if="!canManage">只有系统管理员可以配置 LabFlow SSO 接入。</p>
    <template v-else>
      <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
      <p v-if="notice" class="native-status" role="status">{{ notice }}</p>

      <div class="sso-status-bar">
        <ElTag :type="view.enabled && view.secretConfigured ? 'success' : 'info'">
          {{ view.enabled && view.secretConfigured ? 'SSO 已启用' : 'SSO 未启用' }}
        </ElTag>
        <ElTag :type="view.secretConfigured ? 'success' : 'warning'">
          {{ view.secretConfigured ? `密钥已配置（${view.secretMasked}）` : '密钥未配置' }}
        </ElTag>
        <span class="labos-count">配置来源：{{ sourceLabel }}</span>
        <span v-if="formattedUpdatedAt" class="labos-count">最近更新：{{ view.updatedBy || 'admin' }} · {{ formattedUpdatedAt }}</span>
      </div>

      <ElForm id="sso-config-form" label-position="top" :disabled="busy || !loaded" @submit.prevent="save">
        <ElFormItem label="启用 LabFlow SSO 与共用账号密码登录">
          <div class="sso-switch-row">
            <ElSwitch v-model="form.enabled" aria-label="启用 LabFlow SSO 与共用账号密码登录" />
            <span class="sso-switch-state">{{ form.enabled ? '已开启' : '未开启' }}</span>
          </div>
          <span class="sso-hint">开启后支持从 LabFlow 跳转 /wz/sso 免密进入，也支持在登录页直接使用 LabFlow 账号密码登录。</span>
        </ElFormItem>

        <ElFormItem label="LabFlow 内网地址（LABFLOW_INTERNAL_URL）" required>
          <div class="sso-inline-row">
            <ElInput
              v-model="form.labflowBaseUrl"
              class="sso-grow-input"
              aria-label="LabFlow 内网地址"
              placeholder="例如：http://127.0.0.1:8000"
              maxlength="256"
            />
            <div class="sso-btn-group">
              <ElButton :loading="testing" :disabled="busy || !loaded || !form.labflowBaseUrl.trim()" @click="testConnect">
                测试连通性
              </ElButton>
            </div>
          </div>
          <span class="sso-hint">同机部署通常为 http://127.0.0.1:8000；跨机请填本机可访问的 LabFlow 后端地址。</span>
        </ElFormItem>

        <ElFormItem label="共享密钥（LABFLOW_MATERIALS_SSO_SECRET）">
          <div class="sso-inline-row">
            <ElInput
              v-model="form.ssoSecret"
              class="sso-grow-input"
              :type="showSecret ? 'text' : 'password'"
              autocomplete="new-password"
              aria-label="共享密钥"
              :placeholder="view.secretConfigured ? '留空则保持当前密钥不变；输入至少 16 位可更换' : '请输入至少 16 位的共享密钥，或点击随机生成'"
              maxlength="256"
            />
            <div class="sso-btn-group">
              <ElButton :disabled="!form.ssoSecret" @click="showSecret = !showSecret">
                {{ showSecret ? '隐藏' : '显示' }}
              </ElButton>
              <ElButton @click="generateSecret">随机生成</ElButton>
              <ElButton v-if="form.ssoSecret" @click="copy(form.ssoSecret, '新共享密钥')">复制密钥</ElButton>
            </div>
          </div>
          <div class="sso-secret-options">
            <ElCheckbox v-if="view.secretConfigured && !form.ssoSecret" v-model="form.clearSecret">
              清空当前已保存密钥
            </ElCheckbox>
            <span class="sso-hint">需与 LabFlow 侧环境变量 LABFLOW_MATERIALS_SSO_SECRET 完全一致（不少于 16 个字符）。</span>
          </div>
        </ElFormItem>

        <div class="native-actions sso-submit-bar">
          <ElButton
            type="primary"
            :loading="busy"
            :disabled="!loaded || !dirty"
            @click="save"
          >
            保存配置
          </ElButton>
          <ElButton :disabled="busy || !dirty" @click="resetForm">重置修改</ElButton>
        </div>
      </ElForm>

      <details class="sso-help" open>
        <summary>同域接入参考信息（需同步配置到 LabFlow）</summary>
        <div class="sso-ref-grid">
          <div class="sso-ref-item">
            <span class="sso-ref-label">SSO 登录入口地址</span>
            <div class="sso-inline-row">
              <ElInput class="sso-grow-input" :model-value="ssoEntryFullUrl" readonly />
              <div class="sso-btn-group">
                <ElButton @click="copy(ssoEntryFullUrl, 'SSO 入口地址')">复制</ElButton>
              </div>
            </div>
          </div>
          <div class="sso-ref-item">
            <span class="sso-ref-label">内部账号校验接口</span>
            <div class="sso-inline-row">
              <ElInput class="sso-grow-input" :model-value="verifyFullUrl" readonly />
              <div class="sso-btn-group">
                <ElButton @click="copy(verifyFullUrl, '校验接口地址')">复制</ElButton>
              </div>
            </div>
          </div>
        </div>
        <p class="labos-count sso-footnote">
          首次通过 SSO 或 LabFlow 账号密码登录时将自动创建本地账号并默认分配只读角色（库存只读查看），后续可在「人员账号」中调整角色。
        </p>
      </details>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { adminError } from '@/api/native-admin'
import { request } from '@/api/labos-client'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'

type SsoConfigView = {
  enabled: boolean
  labflowBaseUrl: string
  secretConfigured: boolean
  secretMasked: string
  source: 'database' | 'environment' | 'unconfigured'
  ssoEntryPath: string
  verifyPath: string
  updatedBy: string
  updatedAt: string
}

type TestResult = {
  baseUrl: string
  reachable: boolean
  secretAccepted: boolean
  httpStatus?: number
  message: string
}

const props = defineProps<{ canManage: boolean }>()
const endpoint = '/api/lab/sso/config'

const loaded = ref(false)
const busy = ref(false)
const testing = ref(false)
const showSecret = ref(false)
const error = ref('')
const notice = ref('')

const view = reactive<SsoConfigView>({
  enabled: false,
  labflowBaseUrl: 'http://127.0.0.1:8000',
  secretConfigured: false,
  secretMasked: '',
  source: 'unconfigured',
  ssoEntryPath: '/wz/sso',
  verifyPath: '/api/internal/auth/verify',
  updatedBy: '',
  updatedAt: ''
})

const form = reactive({
  enabled: false,
  labflowBaseUrl: 'http://127.0.0.1:8000',
  ssoSecret: '',
  clearSecret: false
})

const sourceLabel = computed(() => {
  if (view.source === 'database') return '系统管理自定义配置'
  if (view.source === 'environment') return '环境变量继承'
  return '尚未配置'
})

const formattedUpdatedAt = computed(() => {
  if (!view.updatedAt) return ''
  const parsed = new Date(view.updatedAt)
  if (Number.isNaN(parsed.getTime())) return view.updatedAt
  return parsed.toLocaleString('zh-CN', { hour12: false })
})

const ssoEntryFullUrl = computed(() => `${location.origin}${view.ssoEntryPath || '/wz/sso'}`)
const verifyFullUrl = computed(() => `${(form.labflowBaseUrl || view.labflowBaseUrl || '').replace(/\/+$/, '')}${view.verifyPath || '/api/internal/auth/verify'}`)

const dirty = computed(() =>
  loaded.value && (
    form.enabled !== view.enabled
    || form.labflowBaseUrl.trim() !== view.labflowBaseUrl
    || Boolean(form.ssoSecret)
    || form.clearSecret
  )
)

useUnsavedChanges({ busy, dirty, uncertain: false, onBlocked: message => { error.value = message } })

function applyView(data: SsoConfigView) {
  Object.assign(view, data)
  form.enabled = data.enabled
  form.labflowBaseUrl = data.labflowBaseUrl || 'http://127.0.0.1:8000'
  form.ssoSecret = ''
  form.clearSecret = false
  showSecret.value = false
}

function resetForm() {
  applyView({ ...view })
  error.value = ''
  notice.value = ''
}

function validateBeforeSave(): string {
  const url = form.labflowBaseUrl.trim()
  if (!/^https?:\/\/[^/\s]+/i.test(url)) {
    return 'LabFlow 内网地址须以 http:// 或 https:// 开头并包含有效主机名。'
  }
  const secret = form.ssoSecret.trim()
  if (secret && secret.length < 16) {
    return '共享密钥长度至少需要 16 个字符。'
  }
  const hasEffectiveSecret = Boolean(secret) || (!form.clearSecret && view.secretConfigured)
  if (form.enabled && !hasEffectiveSecret) {
    return '启用 LabFlow SSO 接入前，请先配置至少 16 位的共享密钥。'
  }
  return ''
}

async function reload() {
  if (!props.canManage || busy.value) return
  busy.value = true
  loaded.value = false
  error.value = ''
  try {
    const data = await request<SsoConfigView>(endpoint)
    applyView(data)
    loaded.value = true
  } catch (caught) {
    error.value = adminError(caught)
  } finally {
    busy.value = false
  }
}

async function save() {
  if (!props.canManage || busy.value || !loaded.value) return
  error.value = ''
  notice.value = ''
  const problem = validateBeforeSave()
  if (problem) {
    error.value = problem
    return
  }
  busy.value = true
  try {
    const data = await request<SsoConfigView>(endpoint, {
      method: 'PUT',
      body: JSON.stringify({
        enabled: form.enabled,
        labflowBaseUrl: form.labflowBaseUrl.trim(),
        ssoSecret: form.ssoSecret.trim(),
        clearSecret: form.clearSecret
      })
    })
    applyView(data)
    notice.value = 'LabFlow SSO 接入配置已保存并立即生效。'
  } catch (caught) {
    error.value = adminError(caught)
  } finally {
    busy.value = false
  }
}

async function testConnect() {
  if (!props.canManage || busy.value || testing.value) return
  error.value = ''
  notice.value = ''
  if (form.clearSecret && !form.ssoSecret.trim()) {
    error.value = '您已勾选清空当前密钥，请取消勾选或填写新密钥后再测试连通性。'
    return
  }
  testing.value = true
  try {
    const res = await request<TestResult>(`${endpoint}/test`, {
      method: 'POST',
      body: JSON.stringify({
        labflowBaseUrl: form.labflowBaseUrl.trim(),
        ssoSecret: form.ssoSecret.trim()
      })
    })
    if (res.reachable && res.secretAccepted) {
      notice.value = res.message
    } else {
      error.value = res.message
    }
  } catch (caught) {
    error.value = adminError(caught)
  } finally {
    testing.value = false
  }
}

function generateSecret() {
  const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_'
  const bytes = new Uint8Array(32)
  crypto.getRandomValues(bytes)
  let out = ''
  for (const b of bytes) {
    out += alphabet[b % alphabet.length]
  }
  form.ssoSecret = out
  form.clearSecret = false
  showSecret.value = true
  error.value = ''
  notice.value = '已生成 32 位随机共享密钥，请复制后同步配置到 LabFlow 并点击「保存配置」。'
}

async function copy(value: string, label: string) {
  try {
    await navigator.clipboard.writeText(value)
    notice.value = `已复制${label}。`
  } catch {
    notice.value = `无法访问剪贴板，请手动选中复制${label}。`
  }
}

onMounted(reload)
</script>

<style scoped>
.sso-panel {
  width: 100%;
  max-width: 860px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.sso-header-copy {
  min-width: 0;
  flex: 1 1 280px;
}
.sso-panel h2 {
  margin: 0 0 4px;
}
.sso-panel :deep(.el-form-item__content) {
  min-width: 0;
  max-width: 100%;
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 6px;
}
.sso-status-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
}
.sso-switch-row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.sso-switch-state {
  color: var(--el-text-color-regular);
  font-size: 13px;
}
.sso-inline-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-width: 0;
}
.sso-grow-input {
  flex: 1 1 240px;
  min-width: 0;
}
.sso-btn-group {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.sso-btn-group :deep(.el-button),
.sso-submit-bar :deep(.el-button) {
  margin-left: 0;
}
.sso-secret-options {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
}
.sso-hint {
  display: block;
  max-width: 100%;
  color: var(--el-text-color-secondary);
  font-size: 12px;
  line-height: 1.5;
  overflow-wrap: anywhere;
  white-space: normal;
}
.sso-submit-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.sso-help {
  margin-top: 4px;
  padding-top: 12px;
  border-top: 1px solid var(--el-border-color-lighter);
  min-width: 0;
}
.sso-help > summary {
  cursor: pointer;
  font-weight: 600;
  margin-bottom: 10px;
}
.sso-ref-grid {
  display: flex;
  flex-direction: column;
  gap: 12px;
  margin-bottom: 10px;
}
.sso-ref-item {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
.sso-ref-label {
  font-size: 13px;
  color: var(--el-text-color-regular);
}
.sso-footnote {
  margin: 0;
  line-height: 1.6;
}
</style>
