<template>
  <Teleport to="body">
    <Transition name="ms-sheet-fade">
      <div
        v-if="modelValue"
        class="ms-backdrop"
        :class="{ 'is-expanded': expanded }"
        role="presentation"
        @click.self="onBackdropClick"
      >
        <section
          class="ms-sheet"
          :class="{ 'is-expanded': expanded, 'is-dragging': dragging }"
          :style="sheetDragStyle"
          role="dialog"
          aria-modal="true"
          aria-labelledby="ms-scanner-title"
        >
          <!-- Mobile Material 3 drag handle (supports swipe down to close / swipe up to expand) -->
          <div
            class="ms-handle-zone"
            @touchstart.passive="onTouchStart"
            @touchmove="onTouchMove"
            @touchend="onTouchEnd"
            @touchcancel="onTouchEnd"
          >
            <span class="ms-handle-pill" aria-hidden="true" />
          </div>

          <header
            class="ms-header"
            @touchstart.passive="onTouchStart"
            @touchmove="onTouchMove"
            @touchend="onTouchEnd"
            @touchcancel="onTouchEnd"
          >
            <div class="ms-title-group">
              <h2 id="ms-scanner-title" class="ms-title">
                {{ batchScan ? "连续扫码" : "扫码识别" }}
              </h2>
              <span v-if="batchScan" class="ms-batch-badge" role="status">
                已扫 {{ batchCount || 0 }} / {{ batchTotal || 0 }} 件
              </span>
            </div>
            <div class="ms-header-actions">
              <button
                type="button"
                class="ms-icon-btn ms-expand-btn"
                :title="expanded ? '收起半屏' : '展开全屏'"
                :aria-label="expanded ? '收起半屏' : '展开全屏'"
                @click="expanded = !expanded"
              >
                <svg v-if="!expanded" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <polyline points="15 3 21 3 21 9" />
                  <polyline points="9 21 3 21 3 15" />
                  <line x1="21" y1="3" x2="14" y2="10" />
                  <line x1="3" y1="21" x2="10" y2="14" />
                </svg>
                <svg v-else viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <polyline points="4 14 10 14 10 20" />
                  <polyline points="20 10 14 10 14 4" />
                  <line x1="14" y1="10" x2="21" y2="3" />
                  <line x1="3" y1="21" x2="10" y2="14" />
                </svg>
              </button>
              <button
                type="button"
                class="ms-icon-btn"
                title="关闭"
                aria-label="关闭扫码"
                @click="close"
              >
                <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <line x1="18" y1="6" x2="6" y2="18" />
                  <line x1="6" y1="6" x2="18" y2="18" />
                </svg>
              </button>
            </div>
          </header>

          <!-- Viewfinder stage -->
          <div class="ms-stage" :class="{ 'is-live': Boolean(stream), 'is-success': scanSuccess }">
            <video
              v-show="stream"
              ref="video"
              class="ms-video"
              autoplay
              playsinline
              muted
              aria-label="摄像头预览"
            />

            <!-- Scrim + Corner Brackets + Scan Beam when camera is live -->
            <div v-if="stream" class="ms-overlay" aria-hidden="true">
              <div class="ms-reticle" :class="{ 'is-success': scanSuccess }">
                <span class="ms-corner tl" />
                <span class="ms-corner tr" />
                <span class="ms-corner bl" />
                <span class="ms-corner br" />
                <span v-if="!starting && !scanSuccess" class="ms-beam" />
              </div>
              <span class="ms-stage-hint">
                {{ scanSuccess ? "已识别条码" : "对准条码或二维码自动识别" }}
              </span>
            </div>

            <!-- Loading state -->
            <div v-if="starting && !stream" class="ms-placeholder" role="status">
              <span class="ms-spinner" aria-hidden="true" />
              <span>正在打开相机…</span>
            </div>

            <!-- Fallback / Error state inside viewfinder -->
            <div v-else-if="!stream && !starting" class="ms-placeholder ms-placeholder-fallback">
              <svg class="ms-placeholder-icon" viewBox="0 0 24 24" width="32" height="32" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z" />
                <circle cx="12" cy="13" r="4" />
              </svg>
              <p class="ms-placeholder-text" :class="{ 'is-error': errorKind === 'denied' || errorKind === 'busy' || errorKind === 'other' }" role="alert">
                {{ error || "相机未开启，可点击下方重试或使用拍照/手动输入" }}
              </p>
              <button
                v-if="errorKind !== 'no-camera' && errorKind !== 'insecure'"
                type="button"
                class="ms-retry-pill"
                @click="start()"
              >
                重试摄像头
              </button>
            </div>

            <!-- Floating hardware controls (only rendered when actually supported) -->
            <div v-if="stream && (torchSupported || canSwitchCamera)" class="ms-cam-controls">
              <button
                v-if="torchSupported"
                type="button"
                class="ms-float-btn"
                :class="{ 'is-active': torchOn }"
                :title="torchOn ? '关闭手电筒' : '打开手电筒'"
                :aria-label="torchOn ? '关闭手电筒' : '打开手电筒'"
                :aria-pressed="torchOn"
                @click="toggleTorch"
              >
                <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
                </svg>
              </button>
              <button
                v-if="canSwitchCamera"
                type="button"
                class="ms-float-btn"
                title="切换摄像头"
                aria-label="切换摄像头"
                @click="switchCamera"
              >
                <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
                  <path d="M3 3v5h5" />
                  <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16" />
                  <path d="M16 16h5v5" />
                </svg>
              </button>
            </div>
          </div>

          <p v-if="batchScan" class="ms-batch-tip" role="status">
            扫码仅登记本批单件，不会自动扣减库存。
          </p>
          <p v-if="batchError || (stream && error)" class="ms-inline-error" role="alert">
            {{ batchError || error }}
          </p>

          <!-- Multiple barcode candidates -->
          <div v-if="choices.length" class="ms-choices">
            <p class="ms-choices-label">识别到多个条码，请选择：</p>
            <div class="ms-choices-list">
              <ElButton
                v-for="value in choices"
                :key="value"
                size="small"
                @click="accept(value)"
              >
                {{ value }}
              </ElButton>
            </div>
          </div>

          <!-- Bottom thumb action bar -->
          <div class="ms-actions">
            <LabosFilePicker
              v-if="!stream"
              class="ms-pill-picker"
              label="拍照识别"
              icon="ri:camera-line"
              accept="image/*"
              capture="environment"
              hide-file-name
              @change="image"
            />
            <LabosFilePicker
              class="ms-pill-picker"
              label="选图"
              icon="ri:image-line"
              accept="image/*"
              hide-file-name
              @change="image"
            />
            <button
              type="button"
              class="ms-action-pill"
              :class="{ 'is-active': manualOpen }"
              :aria-expanded="manualOpen"
              @click="toggleManual"
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <rect x="2" y="4" width="20" height="16" rx="2" />
                <path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10" />
              </svg>
              <span>{{ manualOpen ? "收起输入" : "手动输入" }}</span>
            </button>
            <button
              v-if="!stream && !starting && errorKind !== 'no-camera' && errorKind !== 'insecure'"
              type="button"
              class="ms-action-pill"
              @click="start()"
            >
              重试摄像头
            </button>
            <ElButton
              v-if="batchScan"
              type="primary"
              round
              class="ms-done-btn"
              @click="close"
            >
              结束扫码
            </ElButton>
          </div>

          <!-- Collapsible manual / USB barcode scanner input -->
          <ElForm
            v-if="manualOpen"
            class="ms-manual-form"
            @submit.prevent="accept(code)"
          >
            <ElInput
              ref="codeInput"
              v-model="code"
              maxlength="4096"
              autocomplete="off"
              clearable
              placeholder="输入条码或使用扫码枪直接扫入后回车"
            />
            <ElButton
              :icon="Check"
              type="primary"
              native-type="submit"
              :disabled="!code.trim()"
            >
              使用
            </ElButton>
          </ElForm>
        </section>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Check } from "@element-plus/icons-vue";
import type { InputInstance } from "element-plus";
import LabosFilePicker from "@/components/labos/LabosFilePicker.vue";
import { decodeCanvasCodes, scannerEngine } from "@/utils/material-scanner";

type ErrorKind = "" | "insecure" | "denied" | "no-camera" | "busy" | "other";

const props = defineProps<{
  modelValue: boolean;
  batchScan?: (value: string) => Promise<void>;
  batchCount?: number;
  batchTotal?: number;
  batchError?: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [boolean];
  scanned: [string];
}>();

const video = ref<HTMLVideoElement>();
const codeInput = ref<InputInstance>();
const code = ref("");
const error = ref("");
const errorKind = ref<ErrorKind>("");
const starting = ref(false);
const choices = ref<string[]>([]);
const stream = ref<MediaStream | null>(null);
const expanded = ref(false);
const manualOpen = ref(false);
const scanSuccess = ref(false);
const torchSupported = ref(false);
const torchOn = ref(false);
const facingMode = ref<"environment" | "user">("environment");
const videoDevices = ref<MediaDeviceInfo[]>([]);
const currentDeviceId = ref<string>("");
const canSwitchCamera = computed(() => videoDevices.value.length >= 2);

// Touch swipe state for Material 3 bottom sheet drag handle
const dragging = ref(false);
const dragOffset = ref(0);
let touchStartY = 0;

const sheetDragStyle = computed(() => {
  if (!dragging.value || dragOffset.value === 0) return undefined;
  return { transform: `translateY(${dragOffset.value}px)` };
});

let job = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
let successTimer: ReturnType<typeof setTimeout> | undefined;
let stopWaitingForFrame: (() => void) | undefined;

function close() {
  stop();
  emit("update:modelValue", false);
}

function onBackdropClick() {
  if (!props.batchScan) close();
}

function onTouchStart(event: TouchEvent) {
  if (event.touches.length !== 1) return;
  touchStartY = event.touches[0].clientY;
  dragging.value = true;
  dragOffset.value = 0;
}

function onTouchMove(event: TouchEvent) {
  if (!dragging.value || event.touches.length !== 1) return;
  const dy = event.touches[0].clientY - touchStartY;
  if (dy > 0) {
    event.preventDefault();
    dragOffset.value = Math.min(dy, 360);
  } else if (dy < -16) {
    // Allow subtle upward pull hint to expand
    dragOffset.value = Math.max(dy * 0.25, -36);
  }
}

function onTouchEnd() {
  if (!dragging.value) return;
  const dy = dragOffset.value;
  dragging.value = false;
  dragOffset.value = 0;
  if (dy > 72) {
    if (expanded.value) expanded.value = false;
    else close();
  } else if (dy < -18 && !expanded.value) {
    expanded.value = true;
  }
}

function focusManualInput() {
  void nextTick(() => {
    codeInput.value?.focus();
  });
}

function toggleManual() {
  manualOpen.value = !manualOpen.value;
  if (manualOpen.value) focusManualInput();
}

function stop() {
  job++;
  clearTimeout(timer);
  clearTimeout(successTimer);
  stopWaitingForFrame?.();
  stopWaitingForFrame = undefined;
  stream.value?.getTracks().forEach((track) => track.stop());
  stream.value = null;
  torchSupported.value = false;
  torchOn.value = false;
  if (video.value) {
    video.value.pause();
    video.value.srcObject = null;
  }
  starting.value = false;
}

async function accept(value: string) {
  const trimmed = value.trim();
  if (!props.modelValue || !trimmed) return;
  if (props.batchScan) {
    scanSuccess.value = true;
    try {
      navigator.vibrate?.(50);
    } catch {
      // ignore vibrate restrictions
    }
    clearTimeout(successTimer);
    successTimer = setTimeout(() => {
      scanSuccess.value = false;
    }, 520);
    await props.batchScan(trimmed);
    code.value = "";
    choices.value = [];
    return;
  }
  scanSuccess.value = true;
  try {
    navigator.vibrate?.(50);
  } catch {
    // ignore vibrate restrictions
  }
  // Brief visual lock confirmation before closing when decoded from live camera
  if (stream.value) {
    const activeJob = job;
    clearTimeout(timer);
    await new Promise((resolve) => setTimeout(resolve, 160));
    if (activeJob !== job || !props.modelValue) return;
  }
  stop();
  emit("scanned", trimmed);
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

async function waitForVideoElement(active: () => boolean): Promise<HTMLVideoElement | null> {
  for (let i = 0; i < 16; i++) {
    if (!active()) return null;
    if (video.value) return video.value;
    await nextTick();
    if (video.value) return video.value;
    await new Promise((resolve) => requestAnimationFrame(resolve));
  }
  return video.value ?? null;
}

function classifyCameraError(caught: unknown): { kind: ErrorKind; text: string; openManual: boolean } {
  const name = (caught as { name?: string })?.name || "";
  const msg = (caught as Error)?.message || "";
  if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
    return {
      kind: "denied",
      text: "相机权限已被拦截：请点击地址栏左侧图标开启「摄像头」权限后重试，或直接使用拍照/手输。",
      openManual: false,
    };
  }
  if (name === "NotFoundError" || name === "DevicesNotFoundError") {
    return {
      kind: "no-camera",
      text: "未检测到摄像头，可直接使用扫码枪扫入、手动输入条码或选择图片识别。",
      openManual: true,
    };
  }
  if (name === "NotReadableError" || name === "TrackStartError" || name === "AbortError") {
    return {
      kind: "busy",
      text: "摄像头可能正被其他程序占用，请关闭占用应用后点击重试。",
      openManual: false,
    };
  }
  return {
    kind: "other",
    text: msg ? `无法开启相机：${msg}` : "无法开启相机，请重试或改用拍照/手动输入。",
    openManual: false,
  };
}

async function refreshVideoDevices(activeTrack?: MediaStreamTrack) {
  try {
    if (!navigator.mediaDevices?.enumerateDevices) return;
    const all = await navigator.mediaDevices.enumerateDevices();
    videoDevices.value = all.filter((d) => d.kind === "videoinput");
    const activeId = activeTrack?.getSettings?.()?.deviceId;
    if (activeId) currentDeviceId.value = activeId;
  } catch {
    // ignore enumerate errors
  }
}

async function toggleTorch() {
  const track = stream.value?.getVideoTracks()?.[0];
  if (!track || !torchSupported.value) return;
  const next = !torchOn.value;
  try {
    await track.applyConstraints({ advanced: [{ torch: next }] } as unknown as MediaTrackConstraints);
    torchOn.value = next;
  } catch {
    torchSupported.value = false;
    torchOn.value = false;
  }
}

async function switchCamera() {
  if (!canSwitchCamera.value) return;
  const list = videoDevices.value;
  if (list.length >= 2 && currentDeviceId.value) {
    const idx = list.findIndex((d) => d.deviceId === currentDeviceId.value);
    const nextDevice = list[(idx + 1) % list.length];
    if (nextDevice?.deviceId) {
      await start(nextDevice.deviceId);
      return;
    }
  }
  facingMode.value = facingMode.value === "environment" ? "user" : "environment";
  await start();
}

async function requestCameraStream(preferredDeviceId?: string): Promise<MediaStream> {
  const videoConstraints: MediaTrackConstraints = preferredDeviceId
    ? { deviceId: { exact: preferredDeviceId }, width: { ideal: 1280 }, height: { ideal: 720 } }
    : { facingMode: { ideal: facingMode.value }, width: { ideal: 1280 }, height: { ideal: 720 } };
  try {
    return await navigator.mediaDevices.getUserMedia({ video: videoConstraints, audio: false });
  } catch (caught) {
    const name = (caught as { name?: string })?.name || "";
    if (name === "OverconstrainedError" || name === "ConstraintNotSatisfiedError") {
      return await navigator.mediaDevices.getUserMedia({ video: true, audio: false });
    }
    throw caught;
  }
}

async function start(preferredDeviceId?: string) {
  stop();
  error.value = "";
  errorKind.value = "";
  choices.value = [];
  scanSuccess.value = false;
  if (!window.isSecureContext || !navigator.mediaDevices?.getUserMedia) {
    errorKind.value = "insecure";
    error.value = "实时相机需要浏览器信任的 HTTPS 或本机地址，可直接使用拍照、选图或手动输入。";
    manualOpen.value = true;
    focusManualInput();
    return;
  }
  const current = job;
  const active = () => current === job && props.modelValue;
  starting.value = true;
  try {
    // Request camera immediately to preserve Chrome user-gesture activation
    const cameraRequest = requestCameraStream(preferredDeviceId);
    // Warm up offline WASM decoder in parallel
    const decoderReady = scannerEngine().then(
      () => null,
      (caught: Error) => caught,
    );
    const camera = await cameraRequest;
    if (!active()) {
      camera.getTracks().forEach((track) => track.stop());
      return;
    }
    stream.value = camera;
    const videoTrack = camera.getVideoTracks()[0];
    try {
      const caps = videoTrack?.getCapabilities?.() as { torch?: boolean } | undefined;
      torchSupported.value = Boolean(caps?.torch);
      torchOn.value = false;
    } catch {
      torchSupported.value = false;
    }
    void refreshVideoDevices(videoTrack);

    const preview = await waitForVideoElement(active);
    if (!preview || !active()) {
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
          const width = Math.round(preview.videoWidth * scale);
          const height = Math.round(preview.videoHeight * scale);
          if (canvas.width !== width || canvas.height !== height) {
            canvas.width = width;
            canvas.height = height;
          }
          context.drawImage(preview, 0, 0, width, height);
          const values = await decodeCanvasCodes(canvas);
          if (!active()) return;
          const frame = values.join("\n");
          if (
            !props.batchScan ||
            (frame !== lastFrame &&
              !choices.value.length &&
              (props.batchCount || 0) < (props.batchTotal || 0))
          ) {
            lastFrame = frame;
            if ((await results(values)) && !props.batchScan) return;
          }
        }
        if (active()) timer = setTimeout(tick, starting.value ? 40 : 170);
      } catch (caught) {
        if (active()) {
          errorKind.value = "other";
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
    begin();
  } catch (caught) {
    if (active()) {
      const info = classifyCameraError(caught);
      errorKind.value = info.kind;
      error.value = info.text;
      stop();
      if (info.openManual) {
        manualOpen.value = true;
        focusManualInput();
      }
    }
  }
}

async function image(event: Event) {
  stop();
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  const current = job;
  error.value = "";
  errorKind.value = "";
  choices.value = [];
  if (!file) return;
  let bitmap: ImageBitmap | undefined;
  try {
    if (!file.type.startsWith("image/") || file.size > 20 * 1024 * 1024) {
      throw Error("请选择不超过 20 MiB 的图片。");
    }
    bitmap = await createImageBitmap(file);
    const scale = Math.min(1, 2000 / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(bitmap.width * scale);
    canvas.height = Math.round(bitmap.height * scale);
    canvas.getContext("2d")?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const values = await decodeCanvasCodes(canvas);
    if (current !== job || !props.modelValue) return;
    if (!(await results(values))) throw Error("未识别到条码，请重新拍照或手动输入。");
  } catch (caught) {
    if (current === job) {
      errorKind.value = "other";
      error.value = (caught as Error).message;
    }
  } finally {
    bitmap?.close();
    input.value = "";
  }
}

const visibility = () => {
  if (document.hidden) stop();
};

const onKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape" && props.modelValue) close();
};

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      stop();
      expanded.value = false;
      manualOpen.value = false;
      scanSuccess.value = false;
      dragging.value = false;
      dragOffset.value = 0;
    } else {
      code.value = "";
      error.value = "";
      errorKind.value = "";
      choices.value = [];
      expanded.value = false;
      manualOpen.value = false;
      scanSuccess.value = false;
      void start();
    }
  },
  { immediate: true },
);

onMounted(() => {
  document.addEventListener("visibilitychange", visibility);
  window.addEventListener("keydown", onKeydown);
});

onBeforeUnmount(() => {
  stop();
  document.removeEventListener("visibilitychange", visibility);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<style scoped>
.ms-backdrop {
  position: fixed;
  inset: 0;
  z-index: 2500;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  background: rgba(15, 23, 42, 0.52);
  overscroll-behavior: contain;
}

.ms-sheet {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: min(520px, 100%);
  max-height: min(88dvh, 720px);
  padding: 16px 20px 20px;
  border-radius: 20px;
  background: var(--el-bg-color, #ffffff);
  color: var(--el-text-color-primary, #1d1d1f);
  box-shadow: 0 24px 60px rgba(15, 23, 42, 0.24), 0 4px 16px rgba(15, 23, 42, 0.1);
  overflow-y: auto;
  overscroll-behavior: contain;
  transition: transform 0.26s cubic-bezier(0.28, 0.11, 0.32, 1), max-height 0.26s cubic-bezier(0.28, 0.11, 0.32, 1);
}

.ms-sheet.is-dragging {
  transition: none;
}

.ms-handle-zone {
  display: none;
}

.ms-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.ms-title-group {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.ms-title {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: 0;
}

.ms-batch-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--el-color-primary-light-9, #ecf5ff);
  color: var(--el-color-primary, #0071e3);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}

.ms-header-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
}

.ms-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  padding: 0;
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: var(--el-text-color-secondary, #6e6e73);
  cursor: pointer;
  transition: background-color 0.16s ease, color 0.16s ease;
}

.ms-icon-btn:hover {
  background: var(--el-fill-color-light, #f5f5f7);
  color: var(--el-text-color-primary, #1d1d1f);
}

.ms-icon-btn:focus-visible {
  outline: 2px solid var(--el-color-primary, #0071e3);
  outline-offset: 2px;
}

.ms-expand-btn {
  display: none;
}

.ms-stage {
  position: relative;
  width: 100%;
  aspect-ratio: 4 / 3;
  max-height: 340px;
  border-radius: 16px;
  background: #0d1117;
  overflow: hidden;
  touch-action: none;
  flex-shrink: 0;
}

.ms-video {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.ms-overlay {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.ms-reticle {
  position: relative;
  width: min(60%, 196px);
  aspect-ratio: 1;
  margin-bottom: 26px;
  border-radius: 16px;
  box-shadow: 0 0 0 9999px rgba(9, 13, 20, 0.42);
  overflow: hidden;
}

.ms-corner {
  position: absolute;
  width: 22px;
  height: 22px;
  border-color: #ffffff;
  border-style: solid;
  border-width: 0;
  transition: border-color 0.18s ease;
}

.ms-reticle.is-success .ms-corner {
  border-color: #22c55e;
}

.ms-corner.tl { top: 0; left: 0; border-top-width: 3px; border-left-width: 3px; border-top-left-radius: 14px; }
.ms-corner.tr { top: 0; right: 0; border-top-width: 3px; border-right-width: 3px; border-top-right-radius: 14px; }
.ms-corner.bl { bottom: 0; left: 0; border-bottom-width: 3px; border-left-width: 3px; border-bottom-left-radius: 14px; }
.ms-corner.br { bottom: 0; right: 0; border-bottom-width: 3px; border-right-width: 3px; border-bottom-right-radius: 14px; }

.ms-beam {
  position: absolute;
  left: 10px;
  right: 10px;
  top: 12%;
  height: 2px;
  border-radius: 999px;
  background: linear-gradient(90deg, transparent, #38bdf8 25%, #60a5fa 50%, #38bdf8 75%, transparent);
  animation: ms-scan-line 2.2s cubic-bezier(0.4, 0, 0.2, 1) infinite alternate;
  will-change: transform;
}

@keyframes ms-scan-line {
  from { transform: translateY(0); }
  to { transform: translateY(150px); }
}

.ms-stage-hint {
  position: absolute;
  bottom: 12px;
  left: 50%;
  transform: translateX(-50%);
  padding: 4px 12px;
  border-radius: 999px;
  background: rgba(15, 23, 42, 0.6);
  color: rgba(255, 255, 255, 0.94);
  font-size: 12px;
  line-height: 1.4;
  white-space: nowrap;
  backdrop-filter: blur(6px);
}

.ms-stage.is-success .ms-stage-hint {
  background: rgba(22, 163, 74, 0.88);
}

.ms-cam-controls {
  position: absolute;
  right: 12px;
  bottom: 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  z-index: 2;
}

.ms-float-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  padding: 0;
  border: 1px solid rgba(255, 255, 255, 0.18);
  border-radius: 999px;
  background: rgba(15, 23, 42, 0.56);
  color: #ffffff;
  cursor: pointer;
  backdrop-filter: blur(8px);
  transition: background-color 0.16s ease, color 0.16s ease, border-color 0.16s ease;
}

.ms-float-btn:hover {
  background: rgba(15, 23, 42, 0.78);
}

.ms-float-btn.is-active {
  background: #f59e0b;
  border-color: #fbbf24;
  color: #111827;
}

.ms-placeholder {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 20px 24px;
  text-align: center;
  color: rgba(255, 255, 255, 0.88);
  font-size: 14px;
}

.ms-placeholder-icon {
  color: rgba(255, 255, 255, 0.55);
}

.ms-placeholder-text {
  margin: 0;
  max-width: 340px;
  font-size: 13px;
  line-height: 1.55;
  color: rgba(255, 255, 255, 0.85);
}

.ms-placeholder-text.is-error {
  color: #fca5a5;
}

.ms-retry-pill {
  padding: 8px 18px;
  border: 1px solid rgba(255, 255, 255, 0.28);
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.14);
  color: #ffffff;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: background-color 0.16s ease;
}

.ms-retry-pill:hover {
  background: rgba(255, 255, 255, 0.24);
}

.ms-spinner {
  width: 24px;
  height: 24px;
  border: 2.5px solid rgba(255, 255, 255, 0.24);
  border-top-color: #ffffff;
  border-radius: 50%;
  animation: ms-spin 0.75s linear infinite;
}

@keyframes ms-spin {
  to { transform: rotate(360deg); }
}

.ms-batch-tip {
  margin: -4px 0 0;
  font-size: 12px;
  color: var(--el-text-color-secondary, #6e6e73);
}

.ms-inline-error {
  margin: 0;
  padding: 8px 12px;
  border-radius: 10px;
  background: var(--el-color-danger-light-9, #fef0f0);
  color: var(--el-color-danger, #dc2626);
  font-size: 13px;
  line-height: 1.45;
}

.ms-choices {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.ms-choices-label {
  margin: 0;
  font-size: 12px;
  color: var(--el-text-color-secondary, #6e6e73);
}

.ms-choices-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.ms-choices-list .el-button {
  margin: 0;
  height: auto;
  white-space: normal;
  overflow-wrap: anywhere;
}

.ms-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.ms-actions :deep(.file-pick-control) {
  min-height: 38px;
  padding: 6px 14px;
  border-radius: 999px;
  border-color: var(--el-border-color, #dcdfe6);
  background: var(--el-fill-color-light, #f5f5f7);
  font-size: 13px;
  font-weight: 500;
}

.ms-action-pill {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 38px;
  padding: 6px 14px;
  border: 1px solid var(--el-border-color, #dcdfe6);
  border-radius: 999px;
  background: var(--el-fill-color-light, #f5f5f7);
  color: var(--el-text-color-primary, #1d1d1f);
  font-size: 13px;
  font-weight: 500;
  line-height: 20px;
  cursor: pointer;
  transition: border-color 0.16s ease, color 0.16s ease, background-color 0.16s ease;
}

.ms-action-pill:hover {
  border-color: var(--el-color-primary, #0071e3);
  color: var(--el-color-primary, #0071e3);
}

.ms-action-pill.is-active {
  border-color: var(--el-color-primary, #0071e3);
  background: var(--el-color-primary-light-9, #ecf5ff);
  color: var(--el-color-primary, #0071e3);
}

.ms-done-btn {
  margin-left: auto;
}

.ms-manual-form {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-top: 2px;
}

.ms-manual-form :deep(.el-input) {
  flex: 1;
  min-width: 0;
}

/* Transitions */
.ms-sheet-fade-enter-active,
.ms-sheet-fade-leave-active {
  transition: opacity 0.22s ease;
}

.ms-sheet-fade-enter-active .ms-sheet,
.ms-sheet-fade-leave-active .ms-sheet {
  transition: transform 0.26s cubic-bezier(0.28, 0.11, 0.32, 1), opacity 0.22s ease;
}

.ms-sheet-fade-enter-from,
.ms-sheet-fade-leave-to {
  opacity: 0;
}

.ms-sheet-fade-enter-from .ms-sheet,
.ms-sheet-fade-leave-to .ms-sheet {
  transform: translateY(20px) scale(0.98);
}

/* Mobile: Google Material Design 3 Modal Bottom Sheet */
@media (max-width: 767px) {
  .ms-backdrop {
    align-items: flex-end;
    padding: 0;
  }

  .ms-sheet {
    width: 100%;
    max-height: 86dvh;
    padding: 0 16px max(16px, env(safe-area-inset-bottom));
    border-radius: 26px 26px 0 0;
    gap: 10px;
    box-shadow: 0 -10px 36px rgba(15, 23, 42, 0.24);
  }

  .ms-sheet.is-expanded {
    height: 96dvh;
    max-height: 96dvh;
    border-radius: 20px 20px 0 0;
  }

  .ms-handle-zone {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 28px;
    margin: 0 -16px -4px;
    padding-top: 8px;
    touch-action: none;
    cursor: grab;
  }

  .ms-handle-pill {
    width: 36px;
    height: 4px;
    border-radius: 999px;
    background: var(--el-border-color-darker, #cbd5e1);
  }

  .ms-expand-btn {
    display: inline-flex;
  }

  .ms-icon-btn {
    width: 40px;
    height: 40px;
  }

  .ms-stage {
    aspect-ratio: auto;
    height: clamp(210px, 34dvh, 290px);
    max-height: none;
    border-radius: 18px;
  }

  .ms-sheet.is-expanded .ms-stage {
    flex: 1 1 auto;
    height: auto;
    min-height: 320px;
  }

  .ms-reticle {
    width: min(52%, 172px);
    margin-bottom: 24px;
  }

  .ms-actions {
    gap: 8px;
  }

  .ms-actions :deep(.file-pick-control),
  .ms-action-pill {
    min-height: 42px;
    padding: 6px 14px;
    font-size: 14px;
  }

  .ms-sheet-fade-enter-from .ms-sheet,
  .ms-sheet-fade-leave-to .ms-sheet {
    transform: translateY(100%);
  }
}

@media (prefers-reduced-motion: reduce) {
  .ms-beam,
  .ms-spinner {
    animation: none;
  }
  .ms-sheet,
  .ms-sheet-fade-enter-active,
  .ms-sheet-fade-leave-active,
  .ms-sheet-fade-enter-active .ms-sheet,
  .ms-sheet-fade-leave-active .ms-sheet {
    transition: none;
  }
}
</style>
