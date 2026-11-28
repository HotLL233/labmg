<template>
  <main class="labos-login">
    <LoginLeftView />
    <div class="labos-login-panel">
    <form class="labos-login-form" @submit.prevent="submit">
      <div class="labos-login-brand"><ArtLogo /><strong>LabOS 物资管理</strong></div>
      <h1>{{ setupRequired ? '设置管理员账号' : '登录' }}</h1>
      <div class="labos-login-fields">
        <label for="labos-username">账号</label>
        <ElInput id="labos-username" name="username" v-model="form.username" autocomplete="username" :readonly="setupRequired" :disabled="busy || uncertain" required maxlength="100" />
        <label for="labos-password">密码</label>
        <ElInput id="labos-password" name="password" v-model="form.password" type="password" :autocomplete="setupRequired ? 'new-password' : 'current-password'" show-password :disabled="busy || uncertain" required maxlength="1024" />
        <template v-if="!setupRequired && captchaEnabled">
          <label for="labos-captcha">验证码</label>
          <div class="labos-captcha"><ElInput id="labos-captcha" v-model="captchaCode" autocomplete="off" inputmode="numeric" :disabled="busy || uncertain || captchaLoading" maxlength="4" required />
            <button type="button" class="labos-captcha-image" :disabled="busy || uncertain || captchaLoading" aria-label="刷新验证码" @click="refreshCaptcha"><img :src="`data:image/jpeg;base64,${captchaImage}`" alt="图形验证码" /></button></div>
        </template>
        <template v-if="setupRequired">
          <label for="labos-confirm">确认密码</label>
          <ElInput id="labos-confirm" v-model="form.confirm" type="password" autocomplete="new-password" show-password :disabled="busy || uncertain" required maxlength="1024" />
        </template>
      </div>
      <ElCheckbox v-if="!setupRequired" v-model="rememberSession" :disabled="busy" class="labos-remember">保持登录 7 天（仅限个人设备）</ElCheckbox>
      <p v-if="captchaFailure && !setupRequired" role="alert" class="labos-error">验证码加载失败：{{ captchaFailure }} <ElButton link :disabled="busy || uncertain || captchaLoading" @click="refreshCaptcha">重新加载</ElButton></p>
      <p v-if="error" role="alert" class="labos-error">{{ error }}</p>
      <ElButton v-if="uncertain" :loading="busy" @click="checkSession" class="labos-login-submit">检查登录状态</ElButton>
      <ElButton v-else type="primary" native-type="submit" :loading="busy" :disabled="!setupRequired && challenge && (!captchaReady || captchaLoading)" class="labos-login-submit">{{ setupRequired ? '创建管理员并登录' : '登录' }}</ElButton>
    </form>
    </div>
  </main>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUserStore } from '@/store/modules/user'
import { fetchLogin, fetchSession, userInfo } from '@/api/auth'
import { request, checkedUser, LabosError, type LabosUser } from '@/api/labos-client'
import ArtLogo from '@/components/core/base/art-logo/index.vue'
import LoginLeftView from '@/components/core/views/login/LoginLeftView.vue'
import { safeNativeRedirect } from '@/api/native-navigation'
import { useCaptcha } from '@/composables/useCaptcha'

const router = useRouter()
const route = useRoute()
const user = useUserStore()
const form = reactive({ username: '', password: '', confirm: '' })
const challenge = ref(false)
const rememberSession = ref(false)
const busy = ref(false)
const uncertain = ref(false)
const error = ref(user.sessionError)
const setupRequired = ref(false)
const { enabled: captchaEnabled, image: captchaImage, code: captchaCode, loading: captchaLoading, failure: captchaFailure, ready: captchaReady, refresh: refreshCaptcha, payload: captchaPayload } = useCaptcha()

async function enter(info: Api.Auth.UserInfo) {
  user.setUserInfo(info)
  user.setLoginStatus(true)
  user.sessionError = ''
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
    if (!session.setupRequired && challenge.value) await refreshCaptcha()
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : '无法检查登录状态。'
  } finally {
    busy.value = false
  }
}

async function submit() {
  if (busy.value || uncertain.value) return
  if (!form.username.trim() || !form.password) return
  if (!setupRequired.value && challenge.value && (!captchaReady.value || captchaLoading.value || (captchaEnabled.value && !captchaCode.value.trim()))) { error.value = '请填写验证码，或重新加载验证码。'; return }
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
      info = await fetchLogin({ ...payload, ...captchaPayload(), rememberSession: rememberSession.value })
    }
    await enter(info)
  } catch (caught) {
    uncertain.value = caught instanceof LabosError && caught.uncertain
    error.value = uncertain.value ? '登录结果暂时无法确认，请先检查登录状态；若未登录，请核对账号、密码和验证码后重试。' : caught instanceof Error ? caught.message : '登录失败。'
    if (!uncertain.value && !setupRequired.value && (challenge.value || (caught instanceof LabosError && caught.captchaRequired))) {
      challenge.value = true
      await refreshCaptcha()
    }
  } finally {
    busy.value = false
  }
}

onMounted(checkSession)
</script>
