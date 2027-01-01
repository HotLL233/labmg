<template>
  <ElDialog
    v-model="pickerOpen"
    title="使用向导"
    class="labos-fit-dialog labos-guide-dialog"
    width="min(680px, calc(100% - 24px))"
    align-center
    append-to-body
  >
    <p class="labos-guide-intro">
      选择一个常用流程，系统会自动跳转页面、打开对应的子页签或预览弹窗，并将提示气泡停在具体按钮旁边。
    </p>
    <div class="labos-guide-grid">
      <button
        v-for="item in availableScenarios"
        :key="item.id"
        type="button"
        class="labos-guide-card"
        :class="{
          'is-recommended': isRecommended(item),
          'is-done': completedIds.includes(item.id)
        }"
        @click="startScenario(item)"
      >
        <div class="labos-guide-card-head">
          <span class="labos-guide-card-title">{{ item.title }}</span>
          <span class="labos-guide-badges">
            <ElTag v-if="isRecommended(item)" size="small" type="primary" effect="plain">当前页推荐</ElTag>
            <ElTag v-else size="small" type="info" effect="plain">{{ item.badge }}</ElTag>
            <ElTag v-if="completedIds.includes(item.id)" size="small" type="success" effect="light">已完成</ElTag>
          </span>
        </div>
        <p class="labos-guide-card-desc">{{ item.summary }}</p>
        <div class="labos-guide-card-foot">
          <span>共 {{ item.visibleSteps.length }} 步</span>
          <span class="labos-guide-go">开始引导 →</span>
        </div>
      </button>
    </div>
    <template #footer>
      <div class="labos-guide-footer">
        <ElButton v-if="completedIds.length" link @click="resetProgress">重置完成标记</ElButton>
        <span v-else />
        <ElButton @click="pickerOpen = false">关闭</ElButton>
      </div>
    </template>
  </ElDialog>

  <Teleport to="body">
    <div v-if="tourOpen && activeStep" class="lg-root" :style="{ zIndex: rootZIndex }" role="dialog" aria-modal="false" :aria-label="`使用向导：${activeStep.title}`">
      <template v-if="holeRect">
        <div class="lg-mask" :style="maskTopStyle" />
        <div class="lg-mask" :style="maskBottomStyle" />
        <div class="lg-mask" :style="maskLeftStyle" />
        <div class="lg-mask" :style="maskRightStyle" />
        <div class="lg-spotlight" :style="spotlightStyle" aria-hidden="true" />
      </template>
      <div v-else class="lg-mask lg-mask-full" />

      <div ref="cardRef" class="lg-card" :style="cardStyle">
        <span v-if="holeRect" class="lg-arrow" :class="`is-${actualPlacement}`" :style="arrowStyle" aria-hidden="true" />
        <div class="lg-card-inner">
          <div class="lg-card-head">
            <div class="lg-card-meta-row">
              <span class="lg-scenario">{{ activeScenarioTitle }} · {{ currentIndex + 1 }} / {{ activeSteps.length }}</span>
              <button type="button" class="lg-close" aria-label="退出向导" title="退出向导 (ESC)" @click="stopTour">×</button>
            </div>
            <h3 class="lg-title">{{ activeStep.title }}</h3>
          </div>

          <p class="lg-desc">{{ activeStep.description }}</p>
          <p v-if="activeStep.tip" class="lg-tip">提示：{{ activeStep.tip }}</p>
          <p v-if="locating" class="lg-status">正在切换页面并定位目标…</p>
          <p v-else-if="activeStep.target && usedFallback" class="lg-status">
            当前页面暂无对应按钮（可能为空列表或无此权限），已高亮所在区域。
          </p>

          <div class="lg-foot">
            <div class="lg-dots" aria-hidden="true">
              <span
                v-for="n in activeSteps.length"
                :key="n"
                class="lg-dot"
                :class="{ 'is-active': n - 1 === currentIndex, 'is-passed': n - 1 < currentIndex }"
              />
            </div>
            <div class="lg-btns">
              <ElButton v-if="currentIndex > 0" size="small" @click="goStep(currentIndex - 1)">上一步</ElButton>
              <ElButton
                v-if="currentIndex < activeSteps.length - 1"
                size="small"
                type="primary"
                @click="goStep(currentIndex + 1)"
              >下一步</ElButton>
              <ElButton v-else size="small" type="primary" @click="finishTour">完成向导</ElButton>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GUIDE_SCENARIOS, type GuidePlacement, type GuideScenario, type GuideStep, type GuideTargetSpec } from '@/utils/labos-guides'
import { hasPermission, inventoryViewerOnly } from '@/api/native-navigation'
import { useUserStore } from '@/store/modules/user'

interface Rect {
  left: number
  top: number
  right: number
  bottom: number
  width: number
  height: number
}

const STORAGE_KEY = 'labos.guides.completed.v1'
const PAD = 5
const MARGIN = 12
const GAP = 12

const props = defineProps<{ modelValue: boolean }>()
const emit = defineEmits<{ 'update:modelValue': [value: boolean] }>()

const route = useRoute()
const router = useRouter()
const user = useUserStore()

const pickerOpen = computed({
  get: () => props.modelValue,
  set: value => emit('update:modelValue', value)
})

const completedIds = ref<string[]>(loadCompleted())
const tourOpen = ref(false)
const currentIndex = ref(0)
const activeScenarioId = ref('')
const activeScenarioTitle = ref('')
const activeSteps = ref<GuideStep[]>([])
const activeStep = computed(() => activeSteps.value[currentIndex.value] || null)

const cardRef = ref<HTMLElement | null>(null)
const targetEl = ref<HTMLElement | null>(null)
const holeRect = ref<Rect | null>(null)
const viewport = reactive({ width: window.innerWidth, height: window.innerHeight })
const cardSize = reactive({ width: 344, height: 220 })
const actualPlacement = ref<GuidePlacement>('bottom')
const cardPos = reactive({ left: MARGIN, top: MARGIN })
const arrowPos = reactive<{ left?: string; top?: string }>({})
const locating = ref(false)
const usedFallback = ref(false)
const rootZIndex = ref(9000)

let stepTicket = 0
let pollTimer: number | undefined
let syncTimer: number | undefined
let rafId: number | undefined
let resizeObserver: ResizeObserver | undefined
let mutationObserver: MutationObserver | undefined

function loadCompleted(): string[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    const parsed = raw ? JSON.parse(raw) : []
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : []
  } catch {
    return []
  }
}

function saveCompleted(ids: string[]) {
  completedIds.value = ids
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(ids)) } catch { /* ignore private mode */ }
}

function resetProgress() {
  saveCompleted([])
}

function filterSteps(steps: GuideStep[]): GuideStep[] {
  const perms = user.info.buttons || []
  const roles = user.info.roles || []
  const isAdmin = roles.includes('admin') || perms.includes('*')
  const viewer = inventoryViewerOnly(perms)
  const canBackup = isAdmin || hasPermission(perms, 'backup.read') || hasPermission(perms, 'backup.create') || hasPermission(perms, 'backup.restore')
  return steps.filter(step => {
    if (step.hideForViewer && viewer) return false
    if (step.adminOrBackup && !canBackup) return false
    if (step.anyPermissions?.length && !isAdmin && !step.anyPermissions.some(p => hasPermission(perms, p))) {
      return false
    }
    return true
  })
}

const availableScenarios = computed(() =>
  GUIDE_SCENARIOS.map(scenario => ({ ...scenario, visibleSteps: filterSteps(scenario.steps) }))
    .filter(scenario => scenario.visibleSteps.length > 0)
)

function isRecommended(scenario: GuideScenario): boolean {
  return scenario.matchPaths.some(prefix => route.path.startsWith(prefix))
}

function clamp(val: number, min: number, max: number): number {
  return Math.min(Math.max(val, min), max)
}

function sleep(ms: number): Promise<void> {
  return new Promise(resolve => { window.setTimeout(resolve, ms) })
}

function clearTimers() {
  if (pollTimer !== undefined) { window.clearTimeout(pollTimer); pollTimer = undefined }
  if (syncTimer !== undefined) { window.clearInterval(syncTimer); syncTimer = undefined }
  if (rafId !== undefined) { window.cancelAnimationFrame(rafId); rafId = undefined }
}

function disconnectObserver() {
  resizeObserver?.disconnect()
  resizeObserver = undefined
  mutationObserver?.disconnect()
  mutationObserver = undefined
}

function matchVisible(spec: GuideTargetSpec): HTMLElement | null {
  const nodes = document.querySelectorAll<HTMLElement>(spec.selector)
  let partial: HTMLElement | null = null
  for (const el of nodes) {
    const style = window.getComputedStyle(el)
    if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') continue
    const r = el.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0) continue

    if (spec.formItemLabel) {
      const items = el.querySelectorAll<HTMLElement>('.el-form-item')
      for (const item of items) {
        const lbl = item.querySelector<HTMLElement>('.el-form-item__label')
        const lblText = (lbl?.textContent || '').replace(/\s+/g, ' ').trim()
        if (!lblText.includes(spec.formItemLabel)) continue
        const ir = item.getBoundingClientRect()
        if (ir.width <= 0 || ir.height <= 0) continue
        const content = item.querySelector<HTMLElement>('.el-form-item__content')
        if (content && content.getBoundingClientRect().width > 0 && content.getBoundingClientRect().height > 0) {
          return content
        }
        return item
      }
      continue
    }

    const label = (el.textContent || '').replace(/\s+/g, ' ').trim()
    if (spec.exactText) {
      if (label === spec.exactText) return el
      continue
    }
    if (spec.text) {
      if (label.includes(spec.text) && !partial) partial = el
      continue
    }
    return el
  }
  return partial
}

function waitForSpec(spec: GuideTargetSpec, timeoutMs: number, ticket: number): Promise<HTMLElement | null> {
  return new Promise(resolve => {
    const deadline = performance.now() + timeoutMs
    const tick = () => {
      if (ticket !== stepTicket) { resolve(null); return }
      const el = matchVisible(spec)
      if (el) { resolve(el); return }
      if (performance.now() >= deadline) { resolve(null); return }
      pollTimer = window.setTimeout(tick, 60)
    }
    tick()
  })
}

function sameDestination(targetRoute: string): boolean {
  const resolved = router.resolve(targetRoute)
  if (resolved.path !== route.path) return false
  for (const [k, v] of Object.entries(resolved.query)) {
    if (String(route.query[k] ?? '') !== String(v ?? '')) return false
  }
  return true
}

function isVisibleElement(el: HTMLElement | null): boolean {
  if (!el || !el.isConnected) return false
  const style = window.getComputedStyle(el)
  if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false
  const r = el.getBoundingClientRect()
  return r.width > 0 && r.height > 0
}

function getVisibleDialogs(): HTMLElement[] {
  const dialogs: HTMLElement[] = []
  for (const dialog of document.querySelectorAll<HTMLElement>('.el-dialog')) {
    if (dialog.classList.contains('labos-guide-dialog')) continue
    const overlay = dialog.closest<HTMLElement>('.el-overlay')
    if (overlay && !isVisibleElement(overlay)) continue
    if (!isVisibleElement(dialog)) continue
    dialogs.push(dialog)
  }
  return dialogs.sort((a, b) => {
    const za = Number.parseInt(window.getComputedStyle(a.closest<HTMLElement>('.el-overlay') || a).zIndex, 10) || 0
    const zb = Number.parseInt(window.getComputedStyle(b.closest<HTMLElement>('.el-overlay') || b).zIndex, 10) || 0
    return zb - za
  })
}

async function closeVisibleDialogs(ticket: number) {
  const dialogs = getVisibleDialogs()
  if (!dialogs.length) return
  let clicked = false
  for (const dialog of dialogs) {
    const closeBtn = dialog.querySelector<HTMLButtonElement>(':scope > .el-dialog__header > .el-dialog__headerbtn, .el-dialog__headerbtn')
    if (!closeBtn || !isVisibleElement(closeBtn)) continue
    closeBtn.click()
    clicked = true
  }
  if (!clicked) return
  const deadline = performance.now() + 700
  while (performance.now() < deadline) {
    if (ticket !== stepTicket) return
    if (!dialogs.some(dialog => {
      const overlay = dialog.closest<HTMLElement>('.el-overlay')
      return (!overlay || isVisibleElement(overlay)) && isVisibleElement(dialog)
    })) {
      break
    }
    await sleep(40)
  }
  if (ticket !== stepTicket) return
  await nextTick()
  await sleep(60)
}

function pickPlacement(preferred: GuidePlacement, r: Rect, cw: number, ch: number, vw: number, vh: number): GuidePlacement {
  const spaces: Record<GuidePlacement, number> = {
    bottom: vh - r.bottom - GAP - MARGIN,
    top: r.top - GAP - MARGIN,
    right: vw - r.right - GAP - MARGIN,
    left: r.left - GAP - MARGIN
  }
  const fits = (side: GuidePlacement) => (side === 'bottom' || side === 'top' ? spaces[side] >= ch : spaces[side] >= cw)
  const order: GuidePlacement[] = [preferred, 'bottom', 'top', 'right', 'left']
  for (const side of order) {
    if (fits(side)) return side
  }
  const scores: [GuidePlacement, number][] = [
    ['bottom', spaces.bottom / Math.max(ch, 1)],
    ['top', spaces.top / Math.max(ch, 1)],
    ['right', spaces.right / Math.max(cw, 1)],
    ['left', spaces.left / Math.max(cw, 1)]
  ]
  scores.sort((a, b) => b[1] - a[1])
  return scores[0][0]
}

function refreshZIndex() {
  let maxZ = 3100
  for (const el of document.querySelectorAll<HTMLElement>('.el-overlay, .el-overlay-dialog, .el-popper, .el-dialog')) {
    const z = Number.parseInt(window.getComputedStyle(el).zIndex, 10)
    if (Number.isFinite(z) && z > maxZ && z < 2147483000) maxZ = z
  }
  rootZIndex.value = Math.max(9000, maxZ + 20)
}

function measureAndLayout() {
  refreshZIndex()
  viewport.width = window.innerWidth
  viewport.height = window.innerHeight
  const vw = viewport.width
  const vh = viewport.height

  const cardEl = cardRef.value
  const cw = cardEl ? Math.min(cardEl.offsetWidth || 344, vw - MARGIN * 2) : Math.min(344, vw - MARGIN * 2)
  const ch = cardEl ? Math.min(cardEl.offsetHeight || 220, vh - MARGIN * 2) : 220
  cardSize.width = cw
  cardSize.height = ch

  const el = targetEl.value
  if (!el || !el.isConnected) {
    holeRect.value = null
    cardPos.left = Math.max(MARGIN, (vw - cw) / 2)
    cardPos.top = Math.max(MARGIN, (vh - ch) / 2)
    arrowPos.left = undefined
    arrowPos.top = undefined
    return
  }

  const raw = el.getBoundingClientRect()
  if (raw.width <= 0 || raw.height <= 0) {
    holeRect.value = null
    cardPos.left = Math.max(MARGIN, (vw - cw) / 2)
    cardPos.top = Math.max(MARGIN, (vh - ch) / 2)
    arrowPos.left = undefined
    arrowPos.top = undefined
    return
  }

  const hLeft = clamp(raw.left - PAD, 0, vw)
  const hTop = clamp(raw.top - PAD, 0, vh)
  const hRight = clamp(raw.right + PAD, 0, vw)
  const hBottom = clamp(raw.bottom + PAD, 0, vh)
  const r: Rect = {
    left: hLeft,
    top: hTop,
    right: hRight,
    bottom: hBottom,
    width: Math.max(0, hRight - hLeft),
    height: Math.max(0, hBottom - hTop)
  }
  holeRect.value = r

  const step = activeStep.value
  const preferred: GuidePlacement = usedFallback.value
    ? step?.target?.fallbackPlacement || 'bottom'
    : step?.placement || 'bottom'
  const side = pickPlacement(preferred, r, cw, ch, vw, vh)
  actualPlacement.value = side

  const targetCx = r.left + r.width / 2
  const targetCy = r.top + r.height / 2
  let left = MARGIN
  let top = MARGIN
  if (side === 'bottom') {
    left = targetCx - cw / 2
    top = r.bottom + GAP
  } else if (side === 'top') {
    left = targetCx - cw / 2
    top = r.top - GAP - ch
  } else if (side === 'right') {
    left = r.right + GAP
    top = targetCy - ch / 2
  } else {
    left = r.left - GAP - cw
    top = targetCy - ch / 2
  }

  left = clamp(left, MARGIN, Math.max(MARGIN, vw - cw - MARGIN))
  top = clamp(top, MARGIN, Math.max(MARGIN, vh - ch - MARGIN))
  cardPos.left = Math.round(left)
  cardPos.top = Math.round(top)

  if (side === 'bottom' || side === 'top') {
    arrowPos.left = `${Math.round(clamp(targetCx - cardPos.left, 20, Math.max(20, cw - 20)))}px`
    arrowPos.top = undefined
  } else {
    arrowPos.left = undefined
    arrowPos.top = `${Math.round(clamp(targetCy - cardPos.top, 20, Math.max(20, ch - 20)))}px`
  }
}

function scheduleLayout() {
  if (!tourOpen.value || rafId !== undefined) return
  rafId = window.requestAnimationFrame(() => {
    rafId = undefined
    if (tourOpen.value) measureAndLayout()
  })
}

const maskTopStyle = computed(() => {
  const r = holeRect.value
  if (!r) return {}
  return { top: '0px', left: '0px', width: '100vw', height: `${r.top}px` }
})
const maskBottomStyle = computed(() => {
  const r = holeRect.value
  if (!r) return {}
  return { top: `${r.bottom}px`, left: '0px', width: '100vw', height: `${Math.max(0, viewport.height - r.bottom)}px` }
})
const maskLeftStyle = computed(() => {
  const r = holeRect.value
  if (!r) return {}
  return { top: `${r.top}px`, left: '0px', width: `${r.left}px`, height: `${r.height}px` }
})
const maskRightStyle = computed(() => {
  const r = holeRect.value
  if (!r) return {}
  return { top: `${r.top}px`, left: `${r.right}px`, width: `${Math.max(0, viewport.width - r.right)}px`, height: `${r.height}px` }
})
const spotlightStyle = computed(() => {
  const r = holeRect.value
  if (!r) return {}
  return { top: `${r.top}px`, left: `${r.left}px`, width: `${r.width}px`, height: `${r.height}px` }
})
const cardStyle = computed(() => ({
  left: `${cardPos.left}px`,
  top: `${cardPos.top}px`,
  maxHeight: `calc(100vh - ${MARGIN * 2}px)`
}))
const arrowStyle = computed(() => arrowPos)

function attachObservers(el: HTMLElement | null) {
  disconnectObserver()
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(scheduleLayout)
    if (el) resizeObserver.observe(el)
    if (cardRef.value) resizeObserver.observe(cardRef.value)
    const mainEl = document.getElementById('app-main')
    if (mainEl) resizeObserver.observe(mainEl)
  }
  if (typeof MutationObserver !== 'undefined') {
    const mainEl = document.getElementById('app-main')
    if (mainEl) {
      mutationObserver = new MutationObserver(scheduleLayout)
      mutationObserver.observe(mainEl, { childList: true, subtree: true })
    }
  }
}

function bindGlobalListeners(active: boolean) {
  if (active) {
    window.addEventListener('resize', scheduleLayout, { passive: true })
    window.addEventListener('scroll', scheduleLayout, { passive: true, capture: true })
    document.addEventListener('keydown', onKeydown, true)
    if (syncTimer === undefined) {
      syncTimer = window.setInterval(() => {
        if (tourOpen.value) measureAndLayout()
      }, 150)
    }
  } else {
    window.removeEventListener('resize', scheduleLayout)
    window.removeEventListener('scroll', scheduleLayout, true)
    document.removeEventListener('keydown', onKeydown, true)
    if (syncTimer !== undefined) { window.clearInterval(syncTimer); syncTimer = undefined }
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape' && tourOpen.value) {
    event.preventDefault()
    event.stopPropagation()
    stopTour()
  }
}

async function ensureSidebarExpanded(ticket: number) {
  const toggle = document.querySelector<HTMLButtonElement>('button[aria-controls="app-sidebar"]')
  if (toggle && toggle.getAttribute('aria-expanded') === 'false') {
    toggle.click()
    await sleep(260)
    if (ticket !== stepTicket) return
  }
  const subTitles = [...document.querySelectorAll<HTMLElement>('#app-sidebar .el-sub-menu__title')]
  const matTitle = subTitles.find(el => (el.textContent || '').replace(/\s+/g, ' ').trim() === '物资管理')
  if (matTitle) {
    const parentSub = matTitle.closest('.el-sub-menu')
    if (parentSub && !parentSub.classList.contains('is-opened')) {
      matTitle.click()
      await sleep(260)
    }
  }
}

async function prepareStep(index: number) {
  const step = activeSteps.value[index]
  if (!step) return
  const ticket = ++stepTicket
  if (pollTimer !== undefined) { window.clearTimeout(pollTimer); pollTimer = undefined }
  disconnectObserver()
  usedFallback.value = false
  targetEl.value = null
  holeRect.value = null
  locating.value = Boolean(step.target || step.openTarget)

  const openSpecs = step.openTarget
    ? (Array.isArray(step.openTarget) ? step.openTarget : [step.openTarget])
    : []
  const needNavigate = Boolean(step.route && !sameDestination(step.route))
  const targetInsideDialog = Boolean(step.target?.selector.includes('.el-dialog') || openSpecs.some(s => s.selector.includes('.el-dialog')))
  if (step.closeDialogBefore || needNavigate || !targetInsideDialog) {
    await closeVisibleDialogs(ticket)
    if (ticket !== stepTicket) return
  }

  if (needNavigate && step.route) {
    try {
      await router.push(step.route)
    } catch {
      /* navigation cancelled */
    }
    if (ticket !== stepTicket) return
    if (!sameDestination(step.route)) {
      locating.value = false
      return
    }
  }

  currentIndex.value = index
  tourOpen.value = true
  await nextTick()
  if (ticket !== stepTicket) return
  measureAndLayout()

  if (step.ensureSidebar) {
    await ensureSidebarExpanded(ticket)
    if (ticket !== stepTicket) return
    await nextTick()
    if (ticket !== stepTicket) return
  }

  if (openSpecs.length) {
    const hasTabOpener = openSpecs.some(s => s.selector.includes('.el-tabs__item'))
    const alreadyOpen = !hasTabOpener && step.target
      ? matchVisible(step.target)
      : null
    if (!alreadyOpen) {
      for (let i = 0; i < openSpecs.length; i++) {
        const spec = openSpecs[i]
        const isLast = i === openSpecs.length - 1
        const isTabOpener = spec.selector.includes('.el-tabs__item')
        const isDialogOpener = !isTabOpener && !spec.selector.includes('.el-dialog') && targetInsideDialog
        if (isDialogOpener && getVisibleDialogs().length > 0) continue
        if (isLast && !isTabOpener && step.target && matchVisible(step.target)) break
        const opener = await waitForSpec(spec, 2200, ticket)
        if (ticket !== stepTicket) return
        if (!opener) continue
        const isTab = opener.classList.contains('el-tabs__item')
        if (isTab && opener.classList.contains('is-active')) continue
        opener.click()
        await sleep(isTab ? 160 : 320)
        if (ticket !== stepTicket) return
        await nextTick()
        if (ticket !== stepTicket) return
      }
    }
  }

  if (!step.target) {
    locating.value = false
    attachObservers(null)
    measureAndLayout()
    return
  }

  const primary = await waitForSpec(step.target, step.waitMs ?? 2200, ticket)
  if (ticket !== stepTicket) return
  let chosen: HTMLElement | null = primary
  let isFallback = false
  if (!chosen && step.target.fallbackSelector) {
    chosen = matchVisible({
      selector: step.target.fallbackSelector,
      exactText: step.target.fallbackExactText,
      text: step.target.fallbackText
    })
    isFallback = Boolean(chosen)
  }

  usedFallback.value = isFallback
  locating.value = false
  targetEl.value = chosen
  if (chosen) {
    chosen.scrollIntoView({ block: 'center', inline: 'center' })
  }
  await nextTick()
  if (ticket !== stepTicket) return
  attachObservers(chosen)
  measureAndLayout()
  window.requestAnimationFrame(() => {
    if (ticket === stepTicket) measureAndLayout()
  })
}

async function startScenario(scenario: GuideScenario & { visibleSteps: GuideStep[] }) {
  if (!scenario.visibleSteps.length) return
  pickerOpen.value = false
  activeScenarioId.value = scenario.id
  activeScenarioTitle.value = scenario.title
  activeSteps.value = scenario.visibleSteps
  currentIndex.value = 0
  await prepareStep(0)
}

function goStep(index: number) {
  if (index < 0 || index >= activeSteps.value.length) return
  void prepareStep(index)
}

function finishTour() {
  if (activeScenarioId.value && !completedIds.value.includes(activeScenarioId.value)) {
    saveCompleted([...completedIds.value, activeScenarioId.value])
  }
  stopTour()
}

function stopTour() {
  stepTicket++
  clearTimers()
  disconnectObserver()
  bindGlobalListeners(false)
  locating.value = false
  usedFallback.value = false
  targetEl.value = null
  holeRect.value = null
  tourOpen.value = false
}

watch(tourOpen, open => {
  bindGlobalListeners(open)
})

onBeforeUnmount(() => {
  stepTicket++
  clearTimers()
  disconnectObserver()
  bindGlobalListeners(false)
})
</script>

<style scoped>
.labos-guide-intro {
  margin: 0 0 14px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--el-text-color-regular);
}
.labos-guide-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}
.labos-guide-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px 16px;
  text-align: left;
  cursor: pointer;
  background: var(--el-bg-color);
  border: 1px solid var(--el-border-color);
  border-radius: 10px;
  transition: border-color 0.15s ease, box-shadow 0.15s ease, background-color 0.15s ease;
}
.labos-guide-card:hover,
.labos-guide-card:focus-visible {
  outline: none;
  border-color: var(--el-color-primary);
  box-shadow: 0 4px 14px color-mix(in srgb, var(--el-color-primary) 14%, transparent);
}
.labos-guide-card.is-recommended {
  border-color: var(--el-color-primary-light-5);
  background: var(--el-color-primary-light-9);
}
.labos-guide-card.is-done {
  border-color: var(--el-color-success-light-5);
}
.labos-guide-card-head {
  display: flex;
  gap: 8px;
  align-items: flex-start;
  justify-content: space-between;
}
.labos-guide-card-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--el-text-color-primary);
  line-height: 1.4;
}
.labos-guide-badges {
  display: flex;
  flex-shrink: 0;
  gap: 4px;
  flex-wrap: wrap;
  justify-content: flex-end;
}
.labos-guide-card-desc {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--el-text-color-regular);
  flex: 1;
}
.labos-guide-card-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--el-text-color-secondary);
}
.labos-guide-go {
  font-weight: 500;
  color: var(--el-color-primary);
}
.labos-guide-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
}

/* Native Teleport spotlight & clamped card */
.lg-root {
  position: fixed;
  inset: 0;
  z-index: 9000;
  pointer-events: none;
}
.lg-mask {
  position: fixed;
  pointer-events: auto;
  background: rgba(15, 23, 42, 0.42);
}
.lg-mask-full {
  inset: 0;
}
.lg-spotlight {
  position: fixed;
  pointer-events: none;
  border: 2px solid #409eff;
  border-radius: 8px;
  box-shadow: 0 0 0 4px rgba(64, 158, 255, 0.22);
  transition: top 0.1s ease, left 0.1s ease, width 0.1s ease, height 0.1s ease;
}
.lg-card {
  position: fixed;
  box-sizing: border-box;
  width: min(352px, calc(100vw - 24px));
  overflow: visible;
  pointer-events: auto;
  background: #ffffff;
  border: 1px solid #d9e2ec;
  border-radius: 12px;
  box-shadow: 0 14px 36px rgba(15, 23, 42, 0.22);
  transition: top 0.1s ease, left 0.1s ease;
}
.lg-card-inner {
  position: relative;
  z-index: 2;
  box-sizing: border-box;
  max-height: calc(100vh - 28px);
  padding: 14px 16px;
  overflow-y: auto;
  background: #ffffff;
  border-radius: 11px;
}
.lg-arrow {
  position: absolute;
  z-index: 1;
  width: 12px;
  height: 12px;
  background: #ffffff;
  border: 1px solid #d9e2ec;
  transform: translate(-50%, -50%) rotate(45deg);
}
.lg-arrow.is-bottom {
  top: 0;
  border-right: 0;
  border-bottom: 0;
}
.lg-arrow.is-top {
  top: 100%;
  border-top: 0;
  border-left: 0;
}
.lg-arrow.is-right {
  left: 0;
  border-top: 0;
  border-right: 0;
}
.lg-arrow.is-left {
  left: 100%;
  border-bottom: 0;
  border-left: 0;
}
.lg-card-head {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-bottom: 8px;
}
.lg-card-meta-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.lg-scenario {
  font-size: 12px;
  font-weight: 500;
  color: #409eff;
}
.lg-close {
  width: 24px;
  height: 24px;
  padding: 0;
  font-size: 18px;
  line-height: 22px;
  color: #64748b;
  cursor: pointer;
  background: transparent;
  border: 0;
  border-radius: 6px;
}
.lg-close:hover {
  color: #0f172a;
  background: #f1f5f9;
}
.lg-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  line-height: 1.4;
  color: #0f172a;
}
.lg-desc {
  margin: 0;
  font-size: 13px;
  line-height: 1.65;
  color: #334155;
}
.lg-tip {
  margin: 8px 0 0;
  padding: 7px 10px;
  font-size: 12px;
  line-height: 1.5;
  color: #1d4ed8;
  background: #eff6ff;
  border-left: 3px solid #409eff;
  border-radius: 6px;
}
.lg-status {
  margin: 8px 0 0;
  font-size: 12px;
  line-height: 1.5;
  color: #64748b;
}
.lg-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 14px;
}
.lg-dots {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.lg-dot {
  width: 6px;
  height: 6px;
  background: #cbd5e1;
  border-radius: 999px;
  transition: width 0.18s ease, background-color 0.18s ease;
}
.lg-dot.is-passed {
  background: #93c5fd;
}
.lg-dot.is-active {
  width: 16px;
  background: #409eff;
}
.lg-btns {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}
@media (max-width: 600px) {
  .labos-guide-grid {
    grid-template-columns: 1fr;
  }
}
</style>
