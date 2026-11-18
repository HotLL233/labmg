<template>
  <main class="labos-login">
    <form class="labos-login-form" @submit.prevent="submit">
      <div class="labos-login-brand"><ArtLogo /><strong>LabOS</strong></div>
      <h1>{{ setupRequired ? '初始化管理员' : '登录' }}</h1>
      <div class="labos-login-fields">
        <label for="labos-username">账号</label>
        <ElInput id="labos-username" v-model="form.username" autocomplete="username" :readonly="setupRequired" :disabled="busy || uncertain" required maxlength="100" />
        <label for="labos-password">密码</label>
        <ElInput id="labos-password" v-model="form.password" type="password" :autocomplete="setupRequired ? 'new-password' : 'current-password'" show-password :disabled="busy || uncertain" required maxlength="1024" />
        <template v-if="setupRequired">
          <label for="labos-confirm">确认密码</label>
          <ElInput id="labos-confirm" v-model="form.confirm" type="password" autocomplete="new-password" show-password :disabled="busy || uncertain" required maxlength="1024" />
        </template>
      </div>
      <p v-if="error" role="alert" class="labos-error">{{ error }}</p>
      <ElButton v-if="uncertain" :loading="busy" @click="checkSession" class="labos-login-submit">检查登录状态</ElButton>
      <ElButton v-else type="primary" native-type="submit" :loading="busy" class="labos-login-submit">{{ setupRequired ? '创建管理员并登录' : '登录' }}</ElButton>
    </form>
  </main>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUserStore } from '@/store/modules/user'
import { fetchLogin, fetchSession, userInfo } from '@/api/auth'
import { request, checkedUser, LabosError, type LabosUser } from '@/api/labos-client'
import ArtLogo from '@/components/core/base/art-logo/index.vue'
import { safeNativeRedirect } from '@/api/native-navigation'

const router = useRouter()
const route = useRoute()
const user = useUserStore()
const form = reactive({ username: '', password: '', confirm: '' })
const busy = ref(false)
const uncertain = ref(false)
const error = ref(user.sessionError)
const setupRequired = ref(false)

async function enter(info: Api.Auth.UserInfo) {
  user.setUserInfo(info)
  user.setLoginStatus(true)
  user.sessionError = ''
  form.password = ''
  form.confirm = ''
  await router.replace(safeNativeRedirect(route.query.redirect, info.buttons || []))
}

async function checkSession() {
  if (busy.value) return
  busy.value = true
  try {
    const session = await fetchSession()
    user.appVersion = session.appVersion
    setupRequired.value = session.setupRequired
    if (session.user) return await enter(userInfo(session.user))
    if (session.setupRequired) form.username = session.setupUsername || 'admin'
    uncertain.value = false
    error.value = ''
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : '无法检查登录状态。'
  } finally {
    busy.value = false
  }
}

async function submit() {
  if (busy.value || uncertain.value) return
  if (!form.username.trim() || !form.password) return
  if (setupRequired.value && form.password !== form.confirm) {
    error.value = '两次输入的密码不一致。'
    return
  }
  busy.value = true
  error.value = ''
  try {
    const payload = { username: form.username.trim(), password: form.password }
    let info: Api.Auth.UserInfo
    if (setupRequired.value) {
      const result = await request<{ user: LabosUser }>('/api/auth/setup', {
            method: 'POST', body: JSON.stringify({ ...payload, passwordConfirm: form.confirm })
      })
      if (!checkedUser(result.user)) throw new Error('初始化未返回有效账号。')
      info = userInfo(result.user)
    } else {
      info = await fetchLogin(payload)
    }
    await enter(info)
  } catch (caught) {
    uncertain.value = caught instanceof LabosError && caught.uncertain
    error.value = caught instanceof Error ? caught.message : '登录失败。'
  } finally {
    busy.value = false
  }
}

onMounted(checkSession)
</script>
