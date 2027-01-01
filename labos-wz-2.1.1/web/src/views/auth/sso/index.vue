<template>
  <main class="labos-sso">
    <div class="labos-sso-card">
      <div class="labos-sso-brand"><strong>LabOS 物资管理</strong></div>
      <h1 v-if="busy">正在通过 LabFlow 单点登录…</h1>
      <h1 v-else-if="error">单点登录未完成</h1>
      <p v-if="error" role="alert" class="labos-sso-error">{{ error }}</p>
      <div v-if="error" class="labos-sso-actions">
        <ElButton type="primary" @click="goLogin">前往密码登录</ElButton>
      </div>
    </div>
  </main>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUserStore } from '@/store/modules/user'
import { fetchSsoLogin } from '@/api/auth'
import { safeNativeRedirect } from '@/api/native-navigation'

const route = useRoute()
const router = useRouter()
const user = useUserStore()
const busy = ref(true)
const error = ref('')

function readTicket(): string {
  const q = route.query.ticket
  if (typeof q === 'string' && q.trim()) return q.trim()
  if (typeof window !== 'undefined') {
    const fromSearch = new URLSearchParams(window.location.search).get('ticket')
    if (fromSearch && fromSearch.trim()) return fromSearch.trim()
  }
  return ''
}

function goLogin() {
  router.replace({ path: '/auth/login' })
}

onMounted(async () => {
  const ticket = readTicket()
  if (!ticket) {
    busy.value = false
    error.value = '缺少单点登录票据，请从 LabFlow 重新进入。'
    return
  }
  try {
    const info = await fetchSsoLogin(ticket)
    user.setUserInfo(info)
    user.setLoginStatus(true)
    user.sessionError = ''
    await router.replace(safeNativeRedirect(route.query.redirect, info.buttons || []))
  } catch (caught) {
    busy.value = false
    error.value = caught instanceof Error ? caught.message : '单点登录失败，请从 LabFlow 重新进入。'
  }
})
</script>

<style scoped>
.labos-sso {
  min-height: 100vh;
  display: grid;
  place-items: center;
  padding: 24px;
  background: var(--el-bg-color-page, #f5f7fa);
}
.labos-sso-card {
  width: min(420px, 100%);
  padding: 32px 28px;
  border-radius: 12px;
  background: #fff;
  box-shadow: 0 8px 28px rgba(0, 0, 0, 0.06);
}
.labos-sso-brand {
  font-size: 16px;
  color: var(--el-color-primary);
  margin-bottom: 12px;
}
.labos-sso-card h1 {
  font-size: 20px;
  margin: 0 0 12px;
}
.labos-sso-error {
  color: var(--el-color-danger);
  margin: 0 0 20px;
  line-height: 1.6;
}
.labos-sso-actions {
  display: flex;
  gap: 12px;
}
</style>
