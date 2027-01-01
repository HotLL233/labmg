<template>
  <Teleport to="body">
    <Transition name="cc-sheet-fade">
      <div
        v-if="modelValue"
        class="cc-backdrop"
        :class="{ 'is-expanded': expanded }"
        role="presentation"
        @click.self="close"
      >
        <section
          class="cc-sheet"
          :class="{ 'is-expanded': expanded, 'is-dragging': dragging }"
          :style="sheetDragStyle"
          role="dialog"
          aria-modal="true"
          aria-labelledby="cc-camera-title"
        >
          <!-- Mobile Material 3 drag handle -->
          <div
            class="cc-handle-zone"
            @touchstart.passive="onTouchStart"
            @touchmove="onTouchMove"
            @touchend="onTouchEnd"
            @touchcancel="onTouchEnd"
          >
            <span class="cc-handle-pill" aria-hidden="true" />
          </div>

          <header
            class="cc-header"
            @touchstart.passive="onTouchStart"
            @touchmove="onTouchMove"
            @touchend="onTouchEnd"
            @touchcancel="onTouchEnd"
          >
            <div class="cc-title-group">
              <h2 id="cc-camera-title" class="cc-title">{{ title }}</h2>
              <span v-if="capturedUrl" class="cc-status-badge">预览确认</span>
            </div>
            <div class="cc-header-actions">
              <button
                type="button"
                class="cc-icon-btn cc-expand-btn"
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
                class="cc-icon-btn"
                title="关闭"
                aria-label="关闭相机"
                @click="close"
              >
                <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <line x1="18" y1="6" x2="6" y2="18" />
                  <line x1="6" y1="6" x2="18" y2="18" />
                </svg>
              </button>
            </div>
          </header>

          <!-- Viewfinder / Preview stage -->
          <div class="cc-stage" :class="{ 'is-preview': Boolean(capturedUrl) }">
            <video
              v-show="stream && !capturedUrl"
              ref="video"
              class="cc-video"
              autoplay
              playsinline
              muted
              aria-label="拍照取景画面"
            />
            <img
              v-if="capturedUrl"
              :src="capturedUrl"
              alt="拍摄预览"
              class="cc-preview-img"
            />
            <div v-if="snapFlash" class="cc-flash" aria-hidden="true" />

            <!-- Subtle framing guides while live -->
            <div v-if="stream && !capturedUrl" class="cc-frame-overlay" aria-hidden="true">
              <span class="cc-corner tl" />
              <span class="cc-corner tr" />
              <span class="cc-corner bl" />
              <span class="cc-corner br" />
              <span v-if="hint" class="cc-stage-hint">{{ hint }}</span>
            </div>

            <!-- Loading state -->
            <div v-if="starting && !stream && !capturedUrl" class="cc-placeholder" role="status">
              <span class="cc-spinner" aria-hidden="true" />
              <span>正在打开相机…</span>
            </div>

            <!-- Fallback / Error state -->
            <div v-else-if="!stream && !starting && !capturedUrl" class="cc-placeholder">
              <svg class="cc-placeholder-icon" viewBox="0 0 24 24" width="32" height="32" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z" />
                <circle cx="12" cy="13" r="4" />
              </svg>
              <p class="cc-placeholder-text" :class="{ 'is-error': errorKind === 'denied' || errorKind === 'busy' || errorKind === 'other' }" role="alert">
                {{ error || "相机未开启，请点击重试或直接从相册选择照片" }}
              </p>
              <button
                v-if="errorKind !== 'no-camera' && errorKind !== 'insecure'"
                type="button"
                class="cc-retry-pill"
                @click="start()"
              >
                重试摄像头
              </button>
            </div>

            <!-- Floating hardware controls -->
            <div v-if="stream && !capturedUrl && (torchSupported || canSwitchCamera)" class="cc-cam-controls">
              <button
                v-if="torchSupported"
                type="button"
                class="cc-float-btn"
                :class="{ 'is-active': torchOn }"
                :title="torchOn ? '关闭补光灯' : '打开补光灯'"
                :aria-label="torchOn ? '关闭补光灯' : '打开补光灯'"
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
                class="cc-float-btn"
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

          <p v-if="stream && error" class="cc-inline-error" role="alert">{{ error }}</p>

          <!-- Preview confirm controls -->
          <div v-if="capturedUrl" class="cc-confirm-bar">
            <button type="button" class="cc-action-pill" @click="retake">重拍</button>
            <button type="button" class="cc-primary-pill" @click="confirmCapture">使用这张照片</button>
          </div>

          <!-- Live shutter deck -->
          <div v-else class="cc-shutter-bar">
            <div class="cc-side-slot">
              <LabosFilePicker
                label="相册选图"
                icon="ri:image-line"
                accept="image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp"
                hide-file-name
                @change="pickFromGallery"
              />
            </div>
            <button
              type="button"
              class="cc-shutter-btn"
              :disabled="!stream || starting || snapping"
              title="拍照"
              aria-label="拍照"
              @click="snap"
            >
              <span class="cc-shutter-core" />
            </button>
            <div class="cc-side-slot is-right">
              <button
                v-if="!stream && !starting && errorKind !== 'no-camera' && errorKind !== 'insecure'"
                type="button"
                class="cc-action-pill"
                @click="start()"
              >
                重试
              </button>
              <button v-else type="button" class="cc-action-pill" @click="close">
                取消
              </button>
            </div>
          </div>
        </section>
      </div>
    </Transition>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import LabosFilePicker from "@/components/labos/LabosFilePicker.vue";

type ErrorKind = "" | "insecure" | "denied" | "no-camera" | "busy" | "other";

const props = withDefaults(
  defineProps<{
    modelValue: boolean;
    title?: string;
    hint?: string;
    filePrefix?: string;
  }>(),
  {
    title: "现场拍照",
    hint: "对准目标后点击快门拍照",
    filePrefix: "photo",
  },
);

const emit = defineEmits<{
  "update:modelValue": [boolean];
  captured: [File];
}>();

const video = ref<HTMLVideoElement>();
const stream = ref<MediaStream | null>(null);
const starting = ref(false);
const snapping = ref(false);
const snapFlash = ref(false);
const error = ref("");
const errorKind = ref<ErrorKind>("");
const expanded = ref(false);
const torchSupported = ref(false);
const torchOn = ref(false);
const facingMode = ref<"environment" | "user">("environment");
const videoDevices = ref<MediaDeviceInfo[]>([]);
const currentDeviceId = ref("");
const canSwitchCamera = computed(() => videoDevices.value.length >= 2);

const capturedBlob = ref<Blob | null>(null);
const capturedUrl = ref("");

// Touch swipe state for Material 3 bottom sheet drag handle
const dragging = ref(false);
const dragOffset = ref(0);
let touchStartY = 0;

const sheetDragStyle = computed(() => {
  if (!dragging.value || dragOffset.value === 0) return undefined;
  return { transform: `translateY(${dragOffset.value}px)` };
});

let job = 0;
let flashTimer: ReturnType<typeof setTimeout> | undefined;

function clearCaptured() {
  if (capturedUrl.value) {
    URL.revokeObjectURL(capturedUrl.value);
    capturedUrl.value = "";
  }
  capturedBlob.value = null;
}

function stop() {
  job++;
  clearTimeout(flashTimer);
  snapFlash.value = false;
  snapping.value = false;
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

function close() {
  stop();
  clearCaptured();
  emit("update:modelValue", false);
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

function classifyCameraError(caught: unknown): { kind: ErrorKind; text: string } {
  const name = (caught as { name?: string })?.name || "";
  const msg = (caught as Error)?.message || "";
  if (name === "NotAllowedError" || name === "PermissionDeniedError" || name === "SecurityError") {
    return {
      kind: "denied",
      text: "相机权限已被拦截：请点击地址栏左侧图标开启「摄像头」权限后重试，或点击「相册选图」。",
    };
  }
  if (name === "NotFoundError" || name === "DevicesNotFoundError") {
    return {
      kind: "no-camera",
      text: "未检测到摄像头，可点击下方「相册选图」直接上传本地照片。",
    };
  }
  if (name === "NotReadableError" || name === "TrackStartError" || name === "AbortError") {
    return {
      kind: "busy",
      text: "摄像头可能正被其他程序占用，请关闭占用应用后点击重试。",
    };
  }
  return {
    kind: "other",
    text: msg ? `无法开启相机：${msg}` : "无法开启相机，请重试或改用相册选图。",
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
    ? { deviceId: { exact: preferredDeviceId }, width: { ideal: 1920 }, height: { ideal: 1080 } }
    : { facingMode: { ideal: facingMode.value }, width: { ideal: 1920 }, height: { ideal: 1080 } };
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
  clearCaptured();
  error.value = "";
  errorKind.value = "";
  if (!window.isSecureContext || !navigator.mediaDevices?.getUserMedia) {
    errorKind.value = "insecure";
    error.value = "实时相机需要浏览器信任的 HTTPS 或本机地址，请点击下方「相册选图」上传照片。";
    return;
  }
  const current = job;
  const active = () => current === job && props.modelValue;
  starting.value = true;
  try {
    // Request camera immediately to preserve Chrome user-gesture activation
    const cameraRequest = requestCameraStream(preferredDeviceId);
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
    await preview.play();
    if (active()) starting.value = false;
  } catch (caught) {
    if (active()) {
      const info = classifyCameraError(caught);
      errorKind.value = info.kind;
      error.value = info.text;
      stop();
    }
  }
}

function makeFilename(): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  const prefix = props.filePrefix.replace(/[^a-zA-Z0-9_-]/g, "") || "photo";
  return `${prefix}-${stamp}.jpg`;
}

async function snap() {
  const preview = video.value;
  if (!preview || !stream.value || snapping.value) return;
  if (!preview.videoWidth || !preview.videoHeight) {
    error.value = "相机画面尚未就绪，请稍候再拍。";
    return;
  }
  snapping.value = true;
  error.value = "";
  try {
    const maxEdge = 1920;
    const scale = Math.min(1, maxEdge / Math.max(preview.videoWidth, preview.videoHeight));
    const width = Math.max(1, Math.round(preview.videoWidth * scale));
    const height = Math.max(1, Math.round(preview.videoHeight * scale));
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw Error("无法捕获相机画面。");
    ctx.drawImage(preview, 0, 0, width, height);

    snapFlash.value = true;
    try {
      navigator.vibrate?.(35);
    } catch {
      // ignore vibrate restrictions
    }
    clearTimeout(flashTimer);
    flashTimer = setTimeout(() => {
      snapFlash.value = false;
    }, 140);

    const blob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob((b) => resolve(b), "image/jpeg", 0.9),
    );
    if (!blob) throw Error("生成照片失败，请重试。");
    clearCaptured();
    capturedBlob.value = blob;
    capturedUrl.value = URL.createObjectURL(blob);
    preview.pause();
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : "拍照失败，请重试。";
  } finally {
    snapping.value = false;
  }
}

function retake() {
  clearCaptured();
  error.value = "";
  if (stream.value && video.value) {
    void video.value.play().catch(() => {
      void start();
    });
  } else {
    void start();
  }
}

function confirmCapture() {
  const blob = capturedBlob.value;
  if (!blob) return;
  const file = new File([blob], makeFilename(), { type: "image/jpeg", lastModified: Date.now() });
  stop();
  clearCaptured();
  emit("captured", file);
  emit("update:modelValue", false);
}

function pickFromGallery(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  stop();
  clearCaptured();
  emit("captured", file);
  emit("update:modelValue", false);
}

const visibility = () => {
  if (document.hidden && !capturedUrl.value) stop();
};

const onKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape" && props.modelValue) close();
};

watch(
  () => props.modelValue,
  (open) => {
    if (!open) {
      stop();
      clearCaptured();
      expanded.value = false;
      dragging.value = false;
      dragOffset.value = 0;
    } else {
      error.value = "";
      errorKind.value = "";
      expanded.value = false;
      clearCaptured();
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
  clearCaptured();
  document.removeEventListener("visibilitychange", visibility);
  window.removeEventListener("keydown", onKeydown);
});
</script>

<style scoped>
.cc-backdrop {
  position: fixed;
  inset: 0;
  z-index: 2550;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  background: rgba(15, 23, 42, 0.52);
  overscroll-behavior: contain;
}

.cc-sheet {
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

.cc-sheet.is-dragging {
  transition: none;
}

.cc-handle-zone {
  display: none;
}

.cc-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.cc-title-group {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.cc-title {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: 0;
}

.cc-status-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 10px;
  border-radius: 999px;
  background: var(--el-color-primary-light-9, #ecf5ff);
  color: var(--el-color-primary, #0071e3);
  font-size: 12px;
  font-weight: 600;
}

.cc-header-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
}

.cc-icon-btn {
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

.cc-icon-btn:hover {
  background: var(--el-fill-color-light, #f5f5f7);
  color: var(--el-text-color-primary, #1d1d1f);
}

.cc-icon-btn:focus-visible {
  outline: 2px solid var(--el-color-primary, #0071e3);
  outline-offset: 2px;
}

.cc-expand-btn {
  display: none;
}

.cc-stage {
  position: relative;
  width: 100%;
  aspect-ratio: 4 / 3;
  max-height: 360px;
  border-radius: 16px;
  background: #0d1117;
  overflow: hidden;
  touch-action: none;
  flex-shrink: 0;
}

.cc-video {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.cc-preview-img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #0d1117;
}

.cc-flash {
  position: absolute;
  inset: 0;
  background: rgba(255, 255, 255, 0.72);
  pointer-events: none;
  z-index: 3;
}

.cc-frame-overlay {
  position: absolute;
  inset: 14px;
  pointer-events: none;
}

.cc-corner {
  position: absolute;
  width: 18px;
  height: 18px;
  border-color: rgba(255, 255, 255, 0.72);
  border-style: solid;
  border-width: 0;
}

.cc-corner.tl { top: 0; left: 0; border-top-width: 2px; border-left-width: 2px; border-top-left-radius: 8px; }
.cc-corner.tr { top: 0; right: 0; border-top-width: 2px; border-right-width: 2px; border-top-right-radius: 8px; }
.cc-corner.bl { bottom: 0; left: 0; border-bottom-width: 2px; border-left-width: 2px; border-bottom-left-radius: 8px; }
.cc-corner.br { bottom: 0; right: 0; border-bottom-width: 2px; border-right-width: 2px; border-bottom-right-radius: 8px; }

.cc-stage-hint {
  position: absolute;
  bottom: 0;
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

.cc-cam-controls {
  position: absolute;
  right: 12px;
  bottom: 12px;
  display: flex;
  align-items: center;
  gap: 8px;
  z-index: 2;
}

.cc-float-btn {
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
  transition: background-color 0.16s ease, color 0.16s ease;
}

.cc-float-btn:hover {
  background: rgba(15, 23, 42, 0.78);
}

.cc-float-btn.is-active {
  background: #f59e0b;
  border-color: #fbbf24;
  color: #111827;
}

.cc-placeholder {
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

.cc-placeholder-icon {
  color: rgba(255, 255, 255, 0.55);
}

.cc-placeholder-text {
  margin: 0;
  max-width: 340px;
  font-size: 13px;
  line-height: 1.55;
  color: rgba(255, 255, 255, 0.85);
}

.cc-placeholder-text.is-error {
  color: #fca5a5;
}

.cc-retry-pill {
  padding: 8px 18px;
  border: 1px solid rgba(255, 255, 255, 0.28);
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.14);
  color: #ffffff;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
}

.cc-retry-pill:hover {
  background: rgba(255, 255, 255, 0.24);
}

.cc-spinner {
  width: 24px;
  height: 24px;
  border: 2.5px solid rgba(255, 255, 255, 0.24);
  border-top-color: #ffffff;
  border-radius: 50%;
  animation: cc-spin 0.75s linear infinite;
}

@keyframes cc-spin {
  to { transform: rotate(360deg); }
}

.cc-inline-error {
  margin: 0;
  padding: 8px 12px;
  border-radius: 10px;
  background: var(--el-color-danger-light-9, #fef0f0);
  color: var(--el-color-danger, #dc2626);
  font-size: 13px;
}

.cc-shutter-bar {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  gap: 12px;
  padding-top: 2px;
}

.cc-side-slot {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  min-width: 0;
}

.cc-side-slot.is-right {
  justify-content: flex-end;
}

.cc-shutter-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 56px;
  height: 56px;
  padding: 4px;
  border: 3px solid var(--el-color-primary, #0071e3);
  border-radius: 999px;
  background: transparent;
  cursor: pointer;
  transition: transform 0.14s ease, opacity 0.16s ease;
}

.cc-shutter-btn:not(:disabled):active {
  transform: scale(0.92);
}

.cc-shutter-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.cc-shutter-core {
  width: 100%;
  height: 100%;
  border-radius: 999px;
  background: var(--el-color-primary, #0071e3);
}

.cc-confirm-bar {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  padding-top: 2px;
}

.cc-shutter-bar :deep(.file-pick-control) {
  min-height: 38px;
  padding: 6px 14px;
  border-radius: 999px;
  border-color: var(--el-border-color, #dcdfe6);
  background: var(--el-fill-color-light, #f5f5f7);
  font-size: 13px;
  font-weight: 500;
}

.cc-action-pill {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 38px;
  padding: 6px 16px;
  border: 1px solid var(--el-border-color, #dcdfe6);
  border-radius: 999px;
  background: var(--el-fill-color-light, #f5f5f7);
  color: var(--el-text-color-primary, #1d1d1f);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: border-color 0.16s ease, color 0.16s ease;
}

.cc-action-pill:hover {
  border-color: var(--el-color-primary, #0071e3);
  color: var(--el-color-primary, #0071e3);
}

.cc-primary-pill {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 38px;
  padding: 6px 20px;
  border: 0;
  border-radius: 999px;
  background: var(--el-color-primary, #0071e3);
  color: #ffffff;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: opacity 0.16s ease;
}

.cc-primary-pill:hover {
  opacity: 0.9;
}

/* Transitions */
.cc-sheet-fade-enter-active,
.cc-sheet-fade-leave-active {
  transition: opacity 0.22s ease;
}

.cc-sheet-fade-enter-active .cc-sheet,
.cc-sheet-fade-leave-active .cc-sheet {
  transition: transform 0.26s cubic-bezier(0.28, 0.11, 0.32, 1), opacity 0.22s ease;
}

.cc-sheet-fade-enter-from,
.cc-sheet-fade-leave-to {
  opacity: 0;
}

.cc-sheet-fade-enter-from .cc-sheet,
.cc-sheet-fade-leave-to .cc-sheet {
  transform: translateY(20px) scale(0.98);
}

/* Mobile: Google Material Design 3 Modal Bottom Sheet */
@media (max-width: 767px) {
  .cc-backdrop {
    align-items: flex-end;
    padding: 0;
  }

  .cc-sheet {
    width: 100%;
    max-height: 86dvh;
    padding: 0 16px max(16px, env(safe-area-inset-bottom));
    border-radius: 26px 26px 0 0;
    gap: 10px;
    box-shadow: 0 -10px 36px rgba(15, 23, 42, 0.24);
  }

  .cc-sheet.is-expanded {
    height: 96dvh;
    max-height: 96dvh;
    border-radius: 20px 20px 0 0;
  }

  .cc-handle-zone {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 28px;
    margin: 0 -16px -4px;
    padding-top: 8px;
    touch-action: none;
    cursor: grab;
  }

  .cc-handle-pill {
    width: 36px;
    height: 4px;
    border-radius: 999px;
    background: var(--el-border-color-darker, #cbd5e1);
  }

  .cc-expand-btn {
    display: inline-flex;
  }

  .cc-icon-btn {
    width: 40px;
    height: 40px;
  }

  .cc-stage {
    aspect-ratio: auto;
    height: clamp(220px, 36dvh, 300px);
    max-height: none;
    border-radius: 18px;
  }

  .cc-sheet.is-expanded .cc-stage {
    flex: 1 1 auto;
    height: auto;
    min-height: 320px;
  }

  .cc-shutter-btn {
    width: 60px;
    height: 60px;
  }

  .cc-shutter-bar :deep(.file-pick-control),
  .cc-action-pill,
  .cc-primary-pill {
    min-height: 42px;
    font-size: 14px;
  }

  .cc-confirm-bar {
    display: grid;
    grid-template-columns: 1fr 1.6fr;
  }

  .cc-sheet-fade-enter-from .cc-sheet,
  .cc-sheet-fade-leave-to .cc-sheet {
    transform: translateY(100%);
  }
}

@media (prefers-reduced-motion: reduce) {
  .cc-spinner {
    animation: none;
  }
  .cc-sheet,
  .cc-sheet-fade-enter-active,
  .cc-sheet-fade-leave-active,
  .cc-sheet-fade-enter-active .cc-sheet,
  .cc-sheet-fade-leave-active .cc-sheet {
    transition: none;
  }
}
</style>
