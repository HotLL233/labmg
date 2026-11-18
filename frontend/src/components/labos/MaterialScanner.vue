<template>
  <ElDialog
    :model-value="modelValue"
    title="扫描条码 / 二维码"
    width="min(600px, calc(100% - 24px))"
    :close-on-click-modal="false"
    @update:model-value="$emit('update:modelValue', $event)"
    @closed="stop"
  >
    <div class="native-scanner">
      <video
        v-show="stream"
        ref="video"
        autoplay
        playsinline
        muted
        aria-label="摄像头预览"
      />
      <p v-if="error" role="alert" class="labos-session-error">{{ error }}</p>
      <div v-if="choices.length" class="native-scan-choices">
        <ElButton
          v-for="value in choices"
          :key="value"
          @click="accept(value)"
          >{{ value }}</ElButton
        >
      </div>
      <div class="native-scan-actions">
        <ElButton
          :icon="Camera"
          :loading="starting"
          :disabled="!!stream"
          @click="start"
          >开启摄像头</ElButton
        >
        <ElButton v-if="stream" :icon="VideoPause" @click="stop">停止</ElButton>
        <label class="native-file"
          >拍照识别<input
            type="file"
            accept="image/*"
            capture="environment"
            @change="image"
        /></label>
        <label class="native-file"
          >选择图片<input type="file" accept="image/*" @change="image"
        /></label>
      </div>
      <ElForm label-position="top" @submit.prevent="accept(code)">
        <ElFormItem label="条码内容"
          ><ElInput v-model="code" maxlength="4096" autocomplete="off"
        /></ElFormItem>
        <ElButton
          :icon="Check"
          type="primary"
          native-type="submit"
          :disabled="!code.trim()"
          >使用此条码</ElButton
        >
      </ElForm>
    </div>
  </ElDialog>
</template>

<script setup lang="ts">
import { ref, watch, nextTick, onBeforeUnmount, onMounted } from "vue";
import { Camera, Check, VideoPause } from "@element-plus/icons-vue";
import { decodeCanvasCodes } from "@/utils/material-scanner";
const props = defineProps<{ modelValue: boolean }>();
const emit = defineEmits<{
  "update:modelValue": [boolean];
  scanned: [string];
}>();
const video = ref<HTMLVideoElement>(),
  code = ref(""),
  error = ref(""),
  starting = ref(false);
const choices = ref<string[]>([]);
const stream = ref<MediaStream | null>(null);
let job = 0,
  timer: ReturnType<typeof setTimeout> | undefined;
function stop() {
  job++;
  clearTimeout(timer);
  stream.value?.getTracks().forEach((track) => track.stop());
  stream.value = null;
  if (video.value) {
    video.value.pause();
    video.value.srcObject = null;
  }
  starting.value = false;
}
function accept(value: string) {
  if (!props.modelValue || !value.trim()) return;
  stop();
  emit("scanned", value.trim());
  emit("update:modelValue", false);
}
function results(values: string[]) {
  if (!values.length) return false;
  if (values.length === 1) accept(values[0]);
  else {
    stop();
    choices.value = values;
  }
  return true;
}
async function start() {
  stop();
  error.value = "";
  choices.value = [];
  if (!window.isSecureContext || !navigator.mediaDevices?.getUserMedia) {
    error.value =
      "实时相机需要浏览器信任的HTTPS或本机回环地址，仍可拍照、选图或手动输入。";
    return;
  }
  const current = job;
  starting.value = true;
  try {
    const camera = await navigator.mediaDevices.getUserMedia({
      video: { facingMode: { ideal: "environment" } },
      audio: false,
    });
    if (current !== job || !props.modelValue) {
      camera.getTracks().forEach((track) => track.stop());
      return;
    }
    stream.value = camera;
    await nextTick();
    if (!video.value) {
      stop();
      return;
    }
    video.value.srcObject = camera;
    await video.value.play();
    const canvas = document.createElement("canvas");
    const tick = async () => {
      if (current !== job || !video.value || !props.modelValue) return;
      try {
        if (video.value.videoWidth) {
          const scale = Math.min(1, 1280 / video.value.videoWidth);
          canvas.width = Math.round(video.value.videoWidth * scale);
          canvas.height = Math.round(video.value.videoHeight * scale);
          canvas
            .getContext("2d")
            ?.drawImage(video.value, 0, 0, canvas.width, canvas.height);
          const values = await decodeCanvasCodes(canvas);
          if (current !== job) return;
          if (results(values)) return;
        }
        timer = setTimeout(tick, 300);
      } catch (caught) {
        error.value = (caught as Error).message;
        stop();
      }
    };
    tick();
  } catch (caught) {
    if (current === job) {
      error.value = "无法开启相机：" + (caught as Error).message;
      stop();
    }
  } finally {
    if (current === job) starting.value = false;
  }
}
async function image(event: Event) {
  stop();
  const input = event.target as HTMLInputElement,
    file = input.files?.[0],
    current = job;
  error.value = "";
  choices.value = [];
  if (!file) return;
  let bitmap: ImageBitmap | undefined;
  try {
    if (!file.type.startsWith("image/") || file.size > 20 * 1024 * 1024)
      throw Error("请选择不超过20 MiB的图片。");
    bitmap = await createImageBitmap(file);
    const scale = Math.min(1, 2000 / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(bitmap.width * scale);
    canvas.height = Math.round(bitmap.height * scale);
    canvas
      .getContext("2d")
      ?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const values = await decodeCanvasCodes(canvas);
    if (current !== job || !props.modelValue) return;
    if (!results(values)) throw Error("未识别到条码，请重新拍照或手动输入。");
  } catch (caught) {
    if (current === job) error.value = (caught as Error).message;
  } finally {
    bitmap?.close();
    input.value = "";
  }
}
const visibility = () => {
  if (document.hidden) stop();
};
watch(
  () => props.modelValue,
  (open) => {
    if (!open) stop();
    else {
      code.value = "";
      error.value = "";
      choices.value = [];
    }
  },
);
onMounted(() => document.addEventListener("visibilitychange", visibility));
onBeforeUnmount(() => {
  stop();
  document.removeEventListener("visibilitychange", visibility);
});
</script>

<style scoped>
.native-scanner {
  display: grid;
  gap: 16px;
}
.native-scanner video {
  width: 100%;
  max-height: 300px;
  background: #111;
  object-fit: contain;
}
.native-scan-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
.native-file {
  display: grid;
  gap: 4px;
  font-size: 13px;
  max-width: 100%;
}
.native-file input {
  width: 190px;
  max-width: 100%;
}
.native-scan-choices {
  display: grid;
  gap: 8px;
}
.native-scan-choices .el-button {
  white-space: normal;
  overflow-wrap: anywhere;
  height: auto;
  margin: 0;
}
</style>
