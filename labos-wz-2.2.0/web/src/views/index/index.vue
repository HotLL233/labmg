<template>
  <div class="app-layout labos-layout">
    <aside id="app-sidebar" :role="drawerOpen ? 'dialog' : undefined" :aria-modal="drawerOpen || undefined" aria-label="主导航">
      <p v-if="navigationError && settings.menuOpen" class="labos-error" role="alert">{{ navigationError }}<ElButton link @click="loadNavigation">重试</ElButton></p>
      <ArtSidebarMenu :items="artNavigation" />
      <ElButton v-if="drawerOpen" class="labos-drawer-close" :style="{ left: Math.max(8, Math.min(settings.menuOpenWidth, width) - 52) + 'px' }" :icon="Close" circle aria-label="关闭导航" @click="settings.setMenuOpen(false)" />
    </aside>
    <main id="app-main" :inert="drawerOpen">
      <ArtHeaderBar>
        <template #leading>
        <div class="labos-header-heading">
          <ElButton ref="menuToggle" circle :icon="settings.menuOpen ? Fold : Expand" title="展开或收起导航" aria-label="展开或收起导航" aria-controls="app-sidebar" :aria-expanded="settings.menuOpen" @click="toggleNavigation" />
          <div>
            <span v-if="moduleTitle && moduleTitle !== pageTitle" class="labos-breadcrumb">{{ moduleTitle }}</span>
            <h1>{{ pageTitle }}</h1>
          </div>
        </div>
        </template>
        <template #session>
        <div class="labos-session">
          <ElButton aria-label="使用向导" title="打开分步使用向导" @click="openGuide"><ArtSvgIcon icon="ri:compass-3-line" aria-hidden="true" /><span class="labos-session-label">向导</span></ElButton>
          <ElBadge v-if="canNotify" :value="unreadCount" :hidden="unreadCount <= 0" :max="99">
            <ElButton aria-label="通知中心" title="通知中心" @click="router.push('/materials/notifications')"><ArtSvgIcon icon="ri:notification-3-line" aria-hidden="true" /><span class="labos-session-label">通知</span></ElButton>
          </ElBadge>
          <ElButton v-if="canScan" class="labos-header-scan" aria-label="扫码" title="扫描物资标签" @click="openScanner()">
            <ArtSvgIcon icon="ri:qr-scan-2-line" aria-hidden="true" /><span>扫码</span>
          </ElButton>
          <details ref="accountMenu" class="labos-account">
            <summary ref="accountToggle" aria-label="账户菜单" title="账户菜单">
              <span class="labos-account-avatar"><ElIcon><UserFilled /></ElIcon></span>
              <span class="labos-account-name">{{ user.info.userName }}</span>
              <ElIcon class="labos-account-arrow"><ArrowDown /></ElIcon>
            </summary>
            <div class="labos-account-panel">
              <p class="labos-account-user">{{ user.info.userName }}</p>
              <span class="labos-version">{{ user.appVersion ? 'v' + user.appVersion : '版本不可用' }}</span>
              <ElButton :icon="UserFilled" @click="closeAccount(); profileOpen = true">个人信息</ElButton>
              <ElButton :icon="Lock" @click="openPassword">修改密码</ElButton>
              <ElButton v-if="canScan" :icon="Camera" @click="openScanner()">扫码</ElButton>
              <ElButton :icon="Guide" @click="openGuide">使用向导</ElButton>
              <ElButton :icon="SwitchButton" :loading="loggingOut" @click="logout">退出登录</ElButton>
            </div>
          </details>
        </div>
        </template>
      </ArtHeaderBar>
      <p v-if="logoutError" class="labos-session-error" role="alert">{{ logoutError }}</p>
      <div id="app-content" class="labos-content" :inert="loggingOut"><ArtPageContent /></div>
    </main>
    <ElDialog v-model="profileOpen" title="个人信息" width="min(420px, calc(100% - 24px))" class="labos-fit-dialog" align-center append-to-body>
      <dl class="labos-profile"><dt>姓名</dt><dd>{{ user.info.userName || '—' }}</dd><dt>账号</dt><dd>{{ user.info.account || '—' }}</dd><dt>职责</dt><dd>{{ profileRoles }}</dd><template v-if="user.info.email"><dt>邮箱</dt><dd>{{ user.info.email }}</dd></template></dl>
    </ElDialog>
    <ElDialog v-model="passwordOpen" title="修改密码" width="min(440px, calc(100% - 24px))" class="labos-fit-dialog"
      align-center append-to-body :close-on-click-modal="false" :close-on-press-escape="!passwordBusy && !passwordUnknown"
      :show-close="!passwordBusy && !passwordUnknown" @closed="clearPasswordForm">
      <ElForm v-if="!passwordUnknown" id="personal-password-form" label-position="top" :disabled="passwordBusy" @submit.prevent="changePassword">
        <p>修改后，当前账号在所有设备上都需用新密码重新登录。</p>
        <ElFormItem label="旧密码" required><ElInput v-model="passwordForm.old" type="password" autocomplete="current-password" /></ElFormItem>
        <ElFormItem label="新密码" required><ElInput v-model="passwordForm.next" type="password" autocomplete="new-password" maxlength="64" /></ElFormItem>
        <ElFormItem label="确认新密码" required><ElInput v-model="passwordForm.confirmation" type="password" autocomplete="new-password" maxlength="64" /></ElFormItem>
        <p class="labos-secondary">{{ passwordRule }}</p>
      </ElForm>
      <ElAlert v-if="passwordError" :title="passwordError" :type="passwordUnknown ? 'warning' : 'error'" :closable="false" role="alert" />
      <template #footer>
        <ElButton v-if="passwordUnknown" type="primary" @click="finishPasswordSession">重新登录核对</ElButton>
        <template v-else>
          <ElButton :disabled="passwordBusy" @click="passwordOpen = false">取消</ElButton>
          <ElButton form="personal-password-form" native-type="submit" type="primary" :loading="passwordBusy">保存并重新登录</ElButton>
        </template>
      </template>
    </ElDialog>
    <MaterialScanner v-if="scannerLoaded" v-model="scannerOpen" @scanned="routeScan" />
    <LabosGuide v-if="guideLoaded" v-model="guideOpen" />
    <button v-if="drawerOpen" class="labos-drawer-mask" tabindex="-1" aria-label="关闭导航" @click="settings.setMenuOpen(false)" />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, provide, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Fold, Expand, SwitchButton, Close, UserFilled, ArrowDown, Camera, Lock, Guide } from '@element-plus/icons-vue'
import { ElMessage } from 'element-plus'
import { useWindowSize } from '@vueuse/core'
import { useSettingStore } from '@/store/modules/setting'
import { useUserStore } from '@/store/modules/user'
import { clearToken, LabosError, request } from '@/api/labos-client'
import { invalidateSessionCache } from '@/api/auth'
import { newPasswordProblem, passwordRule } from '@/api/account-password'
import ArtSidebarMenu from '@/components/core/layouts/art-menus/art-sidebar-menu/index.vue'
import ArtHeaderBar from '@/components/core/layouts/art-header-bar/index.vue'
import ArtSvgIcon from '@/components/core/base/art-svg-icon/index.vue'
import ArtPageContent from '@/components/core/layouts/art-page-content/index.vue'
import type { AppRouteRecord } from '@/types/router'
const MaterialScanner = defineAsyncComponent(() => import('@/components/labos/MaterialScanner.vue'))
const LabosGuide = defineAsyncComponent(() => import('@/components/labos/LabosGuide.vue'))
import { mobileMaterialLabel } from '@/api/material-workbench'
import { getNavigation } from '@/api/native-admin'
import { shellNavigation, moduleTitles, pathModule, hasPermission, canOpenModule, inventoryViewerOnly, managementSections, type NavigationItem } from '@/api/native-navigation'
import { confirmLeave, releaseAfterConfirmedLogout, useUnsavedChanges } from '@/composables/useUnsavedChanges'

// Use the same offline Remix icon set as Art Design Pro.
const iconsByTarget: Record<string, string> = { dashboard: 'ri:dashboard-line', archives: 'ri:folder-3-line', templates: 'ri:book-2-line', finance: 'ri:money-cny-circle-line', assets: 'ri:computer-line', materials: 'ri:archive-line', quality: 'ri:shield-check-line', contracts: 'ri:building-2-line', people: 'ri:user-line', datahub: 'ri:download-cloud-line', management: 'ri:settings-3-line', permissions: 'ri:settings-3-line', audit: 'ri:history-line', trash: 'ri:delete-bin-line' }
const navigationIcon = (target: string) => iconsByTarget[target] || 'ri:folder-3-line'
const legacyIcons: Record<string, string> = { dashboard: '▦', archives: '▤', templates: '▧', finance: '￥', assets: '◈', materials: '◇', quality: '✓', contracts: '⌘', people: '♙', datahub: '⇩', management: '⚙', permissions: '⚙', audit: '◎', trash: '⌫' }
const customNavigationIcon = (item: NavigationItem) => Boolean(item.icon && item.icon !== legacyIcons[item.target])

const route = useRoute()
const router = useRouter()
const settings = useSettingStore()
const user = useUserStore()
const roleLabels: Record<string, string> = { admin: '系统管理员', LAB_MANAGER: '实验室主任', MATERIAL: '物资管理员', common: '普通成员', INVENTORY_VIEWER: '库存只读' }
const unreadCount = ref(0)
let unreadTimer: number | undefined
let unreadDebounceTimer: number | undefined
let lastUnreadAt = 0
const canNotify = computed(() => canOpenModule('notifications', user.info.buttons || []))
async function refreshUnreadCount(force = false) {
  if (!canNotify.value || document.visibilityState === 'hidden') return
  const now = Date.now()
  if (!force && now - lastUnreadAt < 8000) return
  lastUnreadAt = now
  try {
    const res = await request<{ count: number }>('/api/lab/notifications/inbox/unread-count')
    unreadCount.value = Number(res?.count) || 0
  } catch { /* ignore polling error */ }
}
const onFocusOrVisible = () => {
  if (document.visibilityState !== 'visible') return
  if (unreadDebounceTimer) window.clearTimeout(unreadDebounceTimer)
  unreadDebounceTimer = window.setTimeout(() => { void refreshUnreadCount() }, 250)
}
const onInboxChanged = () => { void refreshUnreadCount(true) }
onMounted(() => {
  void refreshUnreadCount(true)
  unreadTimer = window.setInterval(() => { void refreshUnreadCount(true) }, 60000)
  window.addEventListener('focus', onFocusOrVisible)
  document.addEventListener('visibilitychange', onFocusOrVisible)
  window.addEventListener('labos-inbox-changed', onInboxChanged)
})
onBeforeUnmount(() => {
  if (unreadTimer) window.clearInterval(unreadTimer)
  if (unreadDebounceTimer) window.clearTimeout(unreadDebounceTimer)
  window.removeEventListener('focus', onFocusOrVisible)
  document.removeEventListener('visibilitychange', onFocusOrVisible)
  window.removeEventListener('labos-inbox-changed', onInboxChanged)
})
const profileRoles = computed(() => (user.info.roles || []).map(role => roleLabels[role] || role).join('、') || '未分配角色')
const profileOpen = ref(false), scannerOpen = ref(false), scannerLoaded = ref(false), pendingScan = ref('')
const guideOpen = ref(false), guideLoaded = ref(false)
function openGuide() { closeAccount(); guideLoaded.value = true; guideOpen.value = true }
const passwordOpen = ref(false), passwordBusy = ref(false), passwordUnknown = ref(false), passwordError = ref('')
const passwordForm = reactive({ old: '', next: '', confirmation: '' })
useUnsavedChanges({ dirty: () => passwordOpen.value && Object.values(passwordForm).some(Boolean), busy: passwordBusy, uncertain: passwordUnknown })
const canScan = computed(() => hasPermission(user.info.buttons || [], 'materials.basic'))
provide('labos-pending-scan', pendingScan)
provide('labos-open-scanner', openScanner)
let scannerAction: 'return' | undefined
function openScanner(action?: 'return') { closeAccount(); scannerAction = action === 'return' ? action : undefined; scannerLoaded.value = true; scannerOpen.value = true }
async function routeScan(value: string) {
  const action = scannerAction
  const mobile = mobileMaterialLabel(value)
  if (mobile) { await router.push({ path: '/materials/tools', query: { mode: 'scan', action, labelKind: mobile.kind, labelCode: mobile.code } }); return }
  await router.push({ path: '/materials/tools', query: { mode: 'scan', action } })
  if (route.path === '/materials/tools' && route.query.mode === 'scan') pendingScan.value = value
}
const navItems = ref<NavigationItem[]>([])
const navigationError = ref('')
const navigation = computed(() => shellNavigation(navItems.value, user.info.buttons || []))
const moduleTitle = computed(() => moduleTitles[pathModule(route.path)] || 'LabOS 物资管理')
const pageTitle = computed(() => route.params.module ? moduleTitle.value : String(route.meta.title || moduleTitle.value))
const materialLinks = computed(() => {
  const permissions = user.info.buttons || []
  const stockLinks = [
    { path: '/materials/inventory-reagent', label: '试剂耗材台账' },
    { path: '/materials/inventory-office', label: '办公劳保台账' }
  ]
  if (inventoryViewerOnly(permissions)) return stockLinks
  const canHandleArrival = ['materials.receive', 'materials.receipt.review', 'materials.receipt.close', 'materials.receipt.withdraw', 'materials.receipt.reverse'].some(key => hasPermission(permissions, key))
  const canOpenTools = hasPermission(permissions, 'materials.read')
  return [
    ...stockLinks, { path: '/materials/requests', label: '物资申报' },
    ...(canHandleArrival ? [{ path: '/materials/acceptance', label: '到货验收' }] : []),
    { path: '/materials/issues', label: '领用记录' }, { path: '/materials/purchase-catalog', label: '公司存货档案' },
    ...(canOpenTools ? [{ path: '/materials/tools', label: '物资维护' }] : [])
  ]
})
const managementLinks = managementSections.map(({ key, label }) => ({ path: `/management/${key}`, label }))
// Adapt the permission-filtered, administrator-configured LabOS navigation to Art's menu model.
const artNavigation = computed<AppRouteRecord[]>(() => navigation.value.map(item => {
  const links = item.target === 'materials' ? materialLinks.value : ['management', 'permissions'].includes(item.target) ? managementLinks : []
  return {
    path: item.path,
    component: '/index/index',
    meta: { title: item.label, icon: customNavigationIcon(item) ? item.icon : navigationIcon(item.target) },
    ...(links.length ? { children: links.map(entry => ({ path: entry.path, component: '/index/index', meta: { title: entry.label } })) } : {})
  } as AppRouteRecord
}))
const loggingOut = ref(false)
const logoutError = ref('')
const menuToggle = ref<{ $el: HTMLButtonElement }>()
const accountMenu = ref<HTMLDetailsElement>()
const accountToggle = ref<HTMLElement>()
const { width } = useWindowSize()
watch(() => width.value >= 768, desktop => settings.setWorkTab(desktop), { immediate: true })
const drawerOpen = computed(() => width.value < 768 && settings.menuOpen)
let bodyOverflow: string | undefined
settings.setMenuOpenWidth(224)
watch(width, (nextWidth, previousWidth) => {
  if (nextWidth < 1200 && (previousWidth === undefined || previousWidth >= 1200 || nextWidth < 768 && previousWidth >= 768)) settings.setMenuOpen(false)
}, { immediate: true })

async function loadNavigation() {
  try { navItems.value = await getNavigation(); navigationError.value = '' }
  catch (error) { navigationError.value = error instanceof Error ? error.message : '导航加载失败。' }
}

function closeAccount() {
  if (accountMenu.value) accountMenu.value.open = false
}

function toggleNavigation() {
  closeAccount()
  settings.setMenuOpen(!settings.menuOpen)
}

function outsideAccount(event: PointerEvent) {
  if (event.target instanceof Node && !accountMenu.value?.contains(event.target)) closeAccount()
}

watch(drawerOpen, async open => {
  if (open) {
    bodyOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
  } else if (bodyOverflow !== undefined) {
    document.body.style.overflow = bodyOverflow
    bodyOverflow = undefined
  }
  await nextTick()
  if (open) document.querySelector<HTMLButtonElement>('.labos-drawer-close')?.focus()
  else menuToggle.value?.$el.focus()
})

function drawerKeys(event: KeyboardEvent) {
  if (event.key === 'Escape' && accountMenu.value?.open) {
    event.preventDefault()
    closeAccount()
    accountToggle.value?.focus()
  }
  if (!drawerOpen.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    settings.setMenuOpen(false)
  }
  if (event.key === 'Tab') {
    const controls = [...document.querySelectorAll<HTMLElement>('#app-sidebar button, #app-sidebar [href], #app-sidebar [tabindex="0"]')]
      .filter(node => node.getClientRects().length)
    const first = controls[0], last = controls.at(-1)
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault(); last?.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault(); first?.focus()
    }
  }
}
onMounted(() => {
  loadNavigation()
  document.addEventListener('keydown', drawerKeys)
  document.addEventListener('pointerdown', outsideAccount)
  window.addEventListener('labos-navigation-updated', loadNavigation)
})
onBeforeUnmount(() => {
  document.removeEventListener('keydown', drawerKeys)
  document.removeEventListener('pointerdown', outsideAccount)
  window.removeEventListener('labos-navigation-updated', loadNavigation)
  if (bodyOverflow !== undefined) document.body.style.overflow = bodyOverflow
})

function clearPasswordForm() { Object.assign(passwordForm, { old: '', next: '', confirmation: '' }); passwordError.value = ''; passwordUnknown.value = false }
function openPassword() {
  if (!confirmLeave()) return
  closeAccount(); clearPasswordForm(); passwordOpen.value = true
}
function finishPasswordSession() {
  passwordOpen.value = false; clearPasswordForm()
  invalidateSessionCache()
  clearToken()
  releaseAfterConfirmedLogout(); user.logOut()
}
async function changePassword() {
  if (passwordBusy.value || passwordUnknown.value) return
  passwordError.value = !passwordForm.old ? '请输入旧密码。' : newPasswordProblem(passwordForm.next, passwordForm.confirmation)
  if (passwordError.value) return
  passwordBusy.value = true
  try {
    await request('/api/lab/users/me/password', { method: 'PUT', body: JSON.stringify({ oldPassword: passwordForm.old, newPassword: passwordForm.next }) })
    ElMessage.success('密码已修改，请使用新密码重新登录。')
    finishPasswordSession()
  } catch (error) {
    passwordUnknown.value = error instanceof LabosError && error.uncertain
    passwordError.value = passwordUnknown.value ? '未能确认修改结果。请重新登录核对，不要重复提交。' : error instanceof Error ? error.message : '修改失败，请重试。'
    passwordForm.old = ''
    if (passwordUnknown.value) { passwordForm.next = ''; passwordForm.confirmation = '' }
  } finally { passwordBusy.value = false }
}

async function logout() {
  if (loggingOut.value || !confirmLeave()) return
  loggingOut.value = true
  logoutError.value = ''
  try {
    await request('/api/auth/logout', { method: 'POST' })
    invalidateSessionCache()
    releaseAfterConfirmedLogout()
    user.logOut()
  } catch (error) {
    logoutError.value = error instanceof Error ? error.message : '退出失败，请重试。'
  } finally {
    loggingOut.value = false
  }
}
</script>

<style lang="scss" scoped>
@use './style';
.labos-profile { display: grid; grid-template-columns: 56px minmax(0, 1fr); gap: 10px; margin: 0; }
.labos-profile dd { margin: 0; overflow-wrap: anywhere; }
.labos-drawer-mask { position: fixed; inset: 0; z-index: 290; border: 0; background: #20262d55; }
@media (max-width: 767px) { #app-sidebar:not([aria-modal="true"]) { display: none; } }
</style>
