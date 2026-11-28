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
            <span class="labos-breadcrumb">{{ moduleTitle }}</span>
            <h1>{{ pageTitle }}</h1>
          </div>
        </div>
        </template>
        <template #session>
        <div class="labos-session">
          <ElButton v-if="canScan" class="labos-header-scan" aria-label="扫码" title="扫描物资标签" @click="openScanner">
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
              <ElButton v-if="canScan" :icon="Camera" @click="openScanner">扫码</ElButton>
              <ElButton :icon="SwitchButton" :loading="loggingOut" @click="logout">退出登录</ElButton>
            </div>
          </details>
        </div>
        </template>
      </ArtHeaderBar>
      <p v-if="logoutError" class="labos-session-error" role="alert">{{ logoutError }}</p>
      <div id="app-content" class="labos-content" :inert="loggingOut"><ArtPageContent /></div>
    </main>
    <ElDialog v-model="profileOpen" title="个人信息" width="min(420px, calc(100% - 24px))">
      <dl class="labos-profile"><dt>姓名</dt><dd>{{ user.info.userName }}</dd><dt>账号</dt><dd>{{ user.info.account || '—' }}</dd><dt>邮箱</dt><dd>{{ user.info.email || '—' }}</dd></dl>
    </ElDialog>
    <MaterialScanner v-model="scannerOpen" @scanned="routeScan" />
    <button v-if="drawerOpen" class="labos-drawer-mask" tabindex="-1" aria-label="关闭导航" @click="settings.setMenuOpen(false)" />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Fold, Expand, SwitchButton, Close, UserFilled, ArrowDown, Camera } from '@element-plus/icons-vue'
import { useWindowSize } from '@vueuse/core'
import { useSettingStore } from '@/store/modules/setting'
import { useUserStore } from '@/store/modules/user'
import { request } from '@/api/labos-client'
import ArtSidebarMenu from '@/components/core/layouts/art-menus/art-sidebar-menu/index.vue'
import ArtHeaderBar from '@/components/core/layouts/art-header-bar/index.vue'
import ArtSvgIcon from '@/components/core/base/art-svg-icon/index.vue'
import ArtPageContent from '@/components/core/layouts/art-page-content/index.vue'
import type { AppRouteRecord } from '@/types/router'
import MaterialScanner from '@/components/labos/MaterialScanner.vue'
import { mobileMaterialLabel } from '@/api/material-workbench'
import { getNavigation } from '@/api/native-admin'
import { shellNavigation, moduleTitles, pathModule, hasPermission, canOpenModule, type NavigationItem } from '@/api/native-navigation'
import { confirmLeave, releaseAfterConfirmedLogout } from '@/composables/useUnsavedChanges'

// Use the same offline Remix icon set as Art Design Pro.
const iconsByTarget: Record<string, string> = { dashboard: 'ri:dashboard-line', archives: 'ri:folder-3-line', templates: 'ri:book-2-line', finance: 'ri:money-cny-circle-line', assets: 'ri:computer-line', materials: 'ri:archive-line', quality: 'ri:shield-check-line', contracts: 'ri:building-2-line', people: 'ri:user-line', datahub: 'ri:download-cloud-line', management: 'ri:settings-3-line', permissions: 'ri:settings-3-line', audit: 'ri:history-line', trash: 'ri:delete-bin-line' }
const navigationIcon = (target: string) => iconsByTarget[target] || 'ri:folder-3-line'
const legacyIcons: Record<string, string> = { dashboard: '▦', archives: '▤', templates: '▧', finance: '￥', assets: '◈', materials: '◇', quality: '✓', contracts: '⌘', people: '♙', datahub: '⇩', management: '⚙', permissions: '⚙', audit: '◎', trash: '⌫' }
const customNavigationIcon = (item: NavigationItem) => Boolean(item.icon && item.icon !== legacyIcons[item.target])

const route = useRoute()
const router = useRouter()
const settings = useSettingStore()
const user = useUserStore()
const profileOpen = ref(false), scannerOpen = ref(false), pendingScan = ref('')
const canScan = computed(() => canOpenModule('materials', user.info.buttons || []))
provide('labos-pending-scan', pendingScan)
provide('labos-open-scanner', openScanner)
function openScanner() { closeAccount(); scannerOpen.value = true }
async function routeScan(value: string) {
  const mobile = mobileMaterialLabel(value)
  if (mobile) { await router.push(`/borrow/${mobile.kind}/${mobile.code}`); return }
  await router.push({ path: '/materials/tools', query: { mode: 'scan' } })
  if (route.path === '/materials/tools' && route.query.mode === 'scan') pendingScan.value = value
}
const navItems = ref<NavigationItem[]>([])
const navigationError = ref('')
const navigation = computed(() => shellNavigation(navItems.value, user.info.buttons || []))
const moduleTitle = computed(() => moduleTitles[pathModule(route.path)] || 'LabOS 物资管理')
const pageTitle = computed(() => route.params.module ? moduleTitle.value : String(route.meta.title || moduleTitle.value))
const materialLinks = computed(() => {
  const permissions = user.info.buttons || []
  const canHandleArrival = ['materials.receive', 'materials.receipt.review', 'materials.receipt.close', 'materials.receipt.withdraw', 'materials.receipt.reverse'].some(key => hasPermission(permissions, key))
  return [
    { path: '/materials/inventory', label: '库存台账' }, { path: '/materials/requests', label: '物资申报' },
    ...(canHandleArrival ? [{ path: '/materials/acceptance', label: '到货验收' }] : []),
    { path: '/materials/issues', label: '领用／借用' }, { path: '/materials/purchase-catalog', label: '公司存货档案' }, { path: '/materials/tools', label: '物资维护' }
  ]
})
const managementLinks = [
  { path: '/management/accounts', label: '人员账号' }, { path: '/management/roles', label: '角色权限' },
  { path: '/management/navigation', label: '导航配置' }
]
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

async function logout() {
  if (loggingOut.value || !confirmLeave()) return
  loggingOut.value = true
  logoutError.value = ''
  try {
    await request('/api/auth/logout', { method: 'POST' })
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
.labos-profile { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 16px; margin: 0; }
.labos-profile dd { margin: 0; overflow-wrap: anywhere; }
.labos-drawer-mask { position: fixed; inset: 0; z-index: 290; border: 0; background: #20262d55; }
@media (max-width: 767px) { #app-sidebar:not([aria-modal="true"]) { display: none; } }
</style>
