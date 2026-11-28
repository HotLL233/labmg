<template>
  <ElDialog
    :model-value="modelValue"
    title="扫描条码 / 二维码"
    width="min(600px, calc(100% - 24px))"
    class="labos-scan-dialog"
    :transition="{ css: false }"
    :close-on-click-modal="false"
    @update:model-value="$emit('update:modelValue', $event)"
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
      <p v-if="starting" role="status">正在打开相机…</p>
      <p v-if="batchScan" role="status">已扫 {{ batchCount }} / {{ batchTotal }} 件。扫码只登记，不会出库。</p>
      <p v-if="error || batchError" role="alert" class="labos-session-error">{{ error || batchError }}</p>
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
          v-if="!stream && !starting"
          :icon="Camera"
          :loading="starting"
          :disabled="!!stream"
          @click="start"
          >重试摄像头</ElButton
        >
        <ElButton v-if="batchScan" type="primary" @click="$emit('update:modelValue', false)">结束扫码</ElButton>
        <LabosFilePicker label="拍照识别" icon="ri:camera-line" accept="image/*" capture="environment" hide-file-name @change="image" />
        <LabosFilePicker label="选择图片" icon="ri:image-line" accept="image/*" hide-file-name @change="image" />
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
import { Camera, Check } from "@element-plus/icons-vue";
import LabosFilePicker from "@/components/labos/LabosFilePicker.vue";
import { decodeCanvasCodes, scannerEngine } from "@/utils/material-scanner";
const props = defineProps<{ modelValue: boolean; batchScan?: (value: string) => Promise<void>; batchCount?: number; batchTotal?: number; batchError?: string }>();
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
  timer: ReturnType<typeof setTimeout> | undefined,
  stopWaitingForFrame: (() => void) | undefined;
function stop() {
  job++;
  clearTimeout(timer);
  stopWaitingForFrame?.();
  stopWaitingForFrame = undefined;
  stream.value?.getTracks().forEach((track) => track.stop());
  stream.value = null;
  if (video.value) {
    video.value.pause();
    video.value.srcObject = null;
  }
  starting.value = false;
}
async function accept(value: string) {
  if (!props.modelValue || !value.trim()) return;
  if (props.batchScan) {
    await props.batchScan(value.trim());
    code.value = "";
    choices.value = [];
    return;
  }
  stop();
  emit("scanned", value.trim());
  emit("update:modelValue", false);
}
async function results(values: string[]) {
  if (!values.length) return false;
  if (values.length === 1) await accept(values[0]);
  else {
    if (!props.batchScan) stop();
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
  const active = () => current === job && props.modelValue;
  starting.value = true;
  try {
    const cameraRequest = navigator.mediaDevices.getUserMedia({
      video: { facingMode: { ideal: "environment" }, width: { ideal: 960 }, height: { ideal: 720 } },
      audio: false,
    });
    // Camera warm-up and the offline decoder download need not wait for each other.
    const decoderReady = scannerEngine().then(() => null, (caught: Error) => caught);
    const camera = await cameraRequest;
    if (!active()) {
      camera.getTracks().forEach((track) => track.stop());
      return;
    }
    stream.value = camera;
    await nextTick();
    if (!active()) return;
    const preview = video.value;
    if (!preview) {
      stop();
      return;
    }
    preview.srcObject = camera;
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) throw Error("无法读取相机画面。");
    let lastFrame = "";
    const tick = async () => {
      if (!active()) return;
      try {
        if (preview.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA && preview.videoWidth) {
          starting.value = false;
          const decoderError = await decoderReady;
          if (!active()) return;
          if (decoderError) throw decoderError;
          const scale = Math.min(1, 1280 / Math.max(preview.videoWidth, preview.videoHeight));
          const width = Math.round(preview.videoWidth * scale), height = Math.round(preview.videoHeight * scale);
          if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
          context.drawImage(preview, 0, 0, width, height);
          const values = await decodeCanvasCodes(canvas);
          if (!active()) return;
          const frame = values.join("\n");
          if (!props.batchScan || (frame !== lastFrame && !choices.value.length && (props.batchCount || 0) < (props.batchTotal || 0))) {
            lastFrame = frame;
            if (await results(values) && !props.batchScan) return;
          }
        }
        if (active()) timer = setTimeout(tick, starting.value ? 40 : 170);
      } catch (caught) {
        if (active()) {
          error.value = (caught as Error).message;
          stop();
        }
      }
    };
    let decoding = false;
    const begin = () => {
      if (!active() || decoding) return;
      decoding = true;
      stopWaitingForFrame?.();
      stopWaitingForFrame = undefined;
      void tick();
    };
    if (preview.requestVideoFrameCallback) {
      const id = preview.requestVideoFrameCallback(begin);
      stopWaitingForFrame = () => preview.cancelVideoFrameCallback(id);
    }
    await preview.play();
    begin(); // Older browsers can still decode after playback starts.
  } catch (caught) {
    if (active()) {
      error.value = "无法开启相机：" + (caught as Error).message;
      stop();
    }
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
    if (!(await results(values))) throw Error("未识别到条码，请重新拍照或手动输入。");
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
      void start();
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
  gap: 8px;
}
.native-scanner p { margin: 0; }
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
.native-scan-actions .el-button { margin-left: 0; }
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
