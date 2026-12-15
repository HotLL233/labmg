<template>
  <ElDialog
    :model-value="user.isLogin && !!user.sessionError"
    title="重新验证账号"
    width="min(440px, calc(100% - 24px))"
    :close-on-click-modal="false"
    :close-on-press-escape="false"
    :show-close="false"
  >
    <p role="alert">{{ user.sessionError }}</p>
    <ElForm label-position="top" @submit.prevent="login">
      <ElFormItem label="账号"
        ><ElInput
          v-model="username"
          autocomplete="username"
          :disabled="busy || uncertain"
          maxlength="100"
      /></ElFormItem>
      <ElFormItem label="密码"
        ><ElInput
          v-model="password"
          type="password"
          autocomplete="current-password"
          show-password
          :disabled="busy || uncertain"
          maxlength="1024"
      /></ElFormItem>
      <ElFormItem v-if="captchaEnabled" label="验证码"><div class="labos-captcha"><ElInput v-model="captchaCode" aria-label="验证码" autocomplete="off" inputmode="numeric" maxlength="4" :disabled="busy || uncertain || captchaLoading" /><button type="button" class="labos-captcha-image" aria-label="刷新验证码" :disabled="busy || uncertain || captchaLoading" @click="refreshCaptcha"><img :src="`data:image/jpeg;base64,${captchaImage}`" alt="图形验证码" /></button></div></ElFormItem>
      <p v-if="captchaFailure" role="alert">验证码加载失败：{{ captchaFailure }} <ElButton link :disabled="busy || uncertain || captchaLoading" @click="refreshCaptcha">重新加载</ElButton></p>
      <p v-if="error" role="alert" class="labos-session-error">{{ error }}</p>
      <ElButton v-if="uncertain" :icon="Refresh" :loading="busy" @click="check"
        >检查登录状态</ElButton
      >
      <ElButton
        v-else
        :icon="Key"
        type="primary"
        native-type="submit"
        :loading="busy"
        :disabled="challenge && (!captchaReady || captchaLoading)"
        >验证当前账号</ElButton
      >
    </ElForm>
  </ElDialog>
</template>
<script setup lang="ts">
import { ref, watch } from "vue";
import { useCaptcha } from "@/composables/useCaptcha";
import { Key, Refresh } from "@element-plus/icons-vue";
import { useUserStore } from "@/store/modules/user";
import { fetchLogin, fetchSession, userInfo } from "@/api/auth";
import { LabosError, request } from "@/api/labos-client";
const user = useUserStore(),
  username = ref(""),
  password = ref(""),
  error = ref(""),
  busy = ref(false),
  uncertain = ref(false);
const challenge = ref(false);
const { enabled: captchaEnabled, image: captchaImage, code: captchaCode, loading: captchaLoading, failure: captchaFailure, ready: captchaReady, refresh: refreshCaptcha, payload: captchaPayload, reset: resetCaptcha } = useCaptcha();
watch(() => user.isLogin && !!user.sessionError, value => { if (!value) { challenge.value = false; resetCaptcha(); } }, { immediate: true });
async function accept(info: Api.Auth.UserInfo) {
  if (info.userId !== user.info.userId) {
    await request("/api/auth/logout", { method: "POST" });
    throw Error(
      "必须使用当前页面所属账号重新登录。已退出其他账号，当前输入未清除。",
    );
  }
  user.setUserInfo(info);
  user.sessionError = "";
  password.value = "";
  uncertain.value = false;
  error.value = "";
}
async function login() {
  if (
    busy.value ||
    uncertain.value ||
    !username.value.trim() ||
    !password.value || (challenge.value && (!captchaReady.value || captchaLoading.value || (captchaEnabled.value && !captchaCode.value.trim())))
  )
    return;
  busy.value = true;
  error.value = "";
  try {
    await accept(
      await fetchLogin({
        username: username.value.trim(),
        password: password.value,
        ...captchaPayload(),
      }),
    );
  } catch (caught) {
    uncertain.value = caught instanceof LabosError && caught.uncertain;
    error.value = uncertain.value ? "登录结果暂时无法确认，请先检查登录状态，再核对验证码。" : (caught as Error).message;
    if (!uncertain.value && (challenge.value || (caught instanceof LabosError && caught.captchaRequired))) {
      challenge.value = true; await refreshCaptcha();
    }
  } finally {
    busy.value = false;
  }
}
async function check() {
  if (busy.value) return;
  busy.value = true;
  try {
    const session = await fetchSession();
    if (session.user) await accept(userInfo(session.user));
    else {
      uncertain.value = false;
      error.value = "尚未恢复登录，可重新验证。";
      if (challenge.value) await refreshCaptcha();
    }
  } catch (caught) {
    error.value = (caught as Error).message;
  } finally {
    busy.value = false;
  }
}
</script>
