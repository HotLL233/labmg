<template>
  <div class="app-layout labos-layout">
    <aside id="app-sidebar" :role="drawerOpen ? 'dialog' : undefined" :aria-modal="drawerOpen || undefined" aria-label="主导航">
      <nav class="labos-native-nav" :class="{ collapsed: !settings.menuOpen }" aria-label="业务导航">
        <RouterLink to="/materials/inventory" class="labos-native-brand" aria-label="LabOS 库存台账"><ArtLogo /><strong v-if="settings.menuOpen">LabOS</strong></RouterLink>
        <p v-if="navigationError && settings.menuOpen" class="labos-error" role="alert">{{ navigationError }}<ElButton link @click="loadNavigation">重试</ElButton></p>
        <ElMenu :default-active="activePath" :collapse="!settings.menuOpen" :collapse-transition="false" @select="navigate">
          <template v-for="item in navigation" :key="item.key">
            <ElSubMenu v-if="item.target === 'materials' || ['management', 'permissions'].includes(item.target)" :index="'nav-' + item.key" :title="item.description || item.label">
              <template #title><ElIcon><span v-if="item.icon" aria-hidden="true">{{ item.icon }}</span><component v-else :is="item.target === 'materials' ? Box : Setting" /></ElIcon><span>{{ item.label }}</span></template>
              <ElMenuItem v-for="entry in item.target === 'materials' ? materialLinks : managementLinks" :key="entry.path" :index="entry.path">{{ entry.label }}</ElMenuItem>
            </ElSubMenu>
            <ElMenuItem v-else :index="item.path" :title="item.description || item.label"><ElIcon><span v-if="item.icon" aria-hidden="true">{{ item.icon }}</span><component v-else :is="item.target === 'dashboard' ? House : FolderOpened" /></ElIcon><template #title>{{ item.label }}</template></ElMenuItem>
          </template>
        </ElMenu>
      </nav>
      <ElButton v-if="drawerOpen" class="labos-drawer-close" :style="{ left: Math.max(8, Math.min(settings.menuOpenWidth, width) - 52) + 'px' }" :icon="Close" circle aria-label="关闭导航" @click="settings.setMenuOpen(false)" />
    </aside>
    <main id="app-main" :inert="drawerOpen">
      <header class="labos-header">
        <div class="labos-header-heading">
          <ElButton ref="menuToggle" circle :icon="settings.menuOpen ? Fold : Expand" title="展开或收起导航" aria-label="展开或收起导航" aria-controls="app-sidebar" :aria-expanded="settings.menuOpen" @click="toggleNavigation" />
          <div>
            <span class="labos-breadcrumb">{{ moduleTitle }}</span>
            <h1>{{ pageTitle }}</h1>
          </div>
        </div>
        <div class="labos-session">
          <details ref="accountMenu" class="labos-account">
            <summary ref="accountToggle" aria-label="账户菜单" title="账户菜单">
              <span class="labos-account-avatar"><ElIcon><UserFilled /></ElIcon></span>
              <span class="labos-account-name">{{ user.info.userName }}</span>
              <ElIcon class="labos-account-arrow"><ArrowDown /></ElIcon>
            </summary>
            <div class="labos-account-panel">
              <p class="labos-account-user">{{ user.info.userName }}</p>
              <span class="labos-version">{{ user.appVersion ? 'v' + user.appVersion : '版本不可用' }}</span>
              <ElButton :icon="SwitchButton" :loading="loggingOut" @click="logout">退出登录</ElButton>
            </div>
          </details>
        </div>
      </header>
      <p v-if="logoutError" class="labos-session-error" role="alert">{{ logoutError }}</p>
      <div id="app-content" class="labos-content" :inert="loggingOut"><RouterView :key="route.path" /></div>
    </main>
    <button v-if="drawerOpen" class="labos-drawer-mask" tabindex="-1" aria-label="关闭导航" @click="settings.setMenuOpen(false)" />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Fold, Expand, SwitchButton, Close, UserFilled, ArrowDown, Box, House, FolderOpened, Setting } from '@element-plus/icons-vue'
import { useWindowSize } from '@vueuse/core'
import { useSettingStore } from '@/store/modules/setting'
import { useUserStore } from '@/store/modules/user'
import { request } from '@/api/labos-client'
import ArtLogo from '@/components/core/base/art-logo/index.vue'
import { getNavigation } from '@/api/native-admin'
import { shellNavigation, moduleTitles, pathModule, type NavigationItem } from '@/api/native-navigation'
import { confirmLeave, releaseAfterConfirmedLogout } from '@/composables/useUnsavedChanges'

const route = useRoute()
const router = useRouter()
const settings = useSettingStore()
const user = useUserStore()
const navItems = ref<NavigationItem[]>([])
const navigationError = ref('')
const navigation = computed(() => shellNavigation(navItems.value, user.info.buttons || []))
const activePath = computed(() => String(route.meta.activePath || route.path))
const moduleTitle = computed(() => moduleTitles[pathModule(route.path)] || 'LabOS')
const pageTitle = computed(() => route.params.module ? moduleTitle.value : String(route.meta.title || moduleTitle.value))
const materialLinks = [
  { path: '/materials/inventory', label: '库存台账' }, { path: '/materials/catalog', label: '物资信息库' },
  { path: '/materials/requests', label: '物资申报' }, { path: '/materials/acceptance', label: '验收待办' },
  { path: '/materials/issues', label: '领用记录' }, { path: '/materials/tools', label: '物资维护与工具' }
]
const managementLinks = [
  { path: '/management/accounts', label: '人员账号' }, { path: '/management/roles', label: '角色权限' },
  { path: '/management/navigation', label: '导航配置' }, { path: '/management/dashboard', label: '工作台配置' }
]
const loggingOut = ref(false)
const logoutError = ref('')
const menuToggle = ref<{ $el: HTMLButtonElement }>()
const accountMenu = ref<HTMLDetailsElement>()
const accountToggle = ref<HTMLElement>()
const { width } = useWindowSize()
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
async function navigate(path: string) {
  await router.push(path)
  if (width.value < 768) settings.setMenuOpen(false)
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
.labos-native-nav { width: 224px; height: 100dvh; overflow-y: auto; border-right: 1px solid var(--labos-border); background: #fff; }
.labos-native-nav.collapsed { width: 68px; }
.labos-native-brand { display: flex; gap: 12px; align-items: center; height: 72px; padding: 0 17px; color: var(--labos-text); font-size: 22px; }
.labos-native-nav :deep(.el-menu) { border: 0; }
.labos-native-nav :deep(.el-menu-item), .labos-native-nav :deep(.el-sub-menu__title) { min-height: 44px; height: auto; line-height: 1.5; padding-top: 10px; padding-bottom: 10px; }
.labos-native-nav :deep(.el-menu-item > span), .labos-native-nav :deep(.el-sub-menu__title > span) { white-space: normal; overflow-wrap: anywhere; }
.labos-drawer-mask { position: fixed; inset: 0; z-index: 290; border: 0; background: #20262d55; }
@media (max-width: 767px) { #app-sidebar:not([aria-modal="true"]) { display: none; } }
</style>
