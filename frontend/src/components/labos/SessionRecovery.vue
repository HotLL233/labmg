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
        >验证当前账号</ElButton
      >
    </ElForm>
  </ElDialog>
</template>
<script setup lang="ts">
import { ref } from "vue";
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
    !password.value
  )
    return;
  busy.value = true;
  error.value = "";
  try {
    await accept(
      await fetchLogin({
        username: username.value.trim(),
        password: password.value,
      }),
    );
  } catch (caught) {
    error.value = (caught as Error).message;
    uncertain.value = caught instanceof LabosError && caught.uncertain;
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
    }
  } catch (caught) {
    error.value = (caught as Error).message;
  } finally {
    busy.value = false;
  }
}
</script>
