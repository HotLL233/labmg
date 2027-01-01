import type { App } from 'vue'
import { createRouter, createWebHashHistory } from 'vue-router'
import { staticRoutes } from './routes/staticRoutes'
import { configureNProgress } from '@/utils/router'
import { setupBeforeEachGuard } from './guards/beforeEach'
import { setupAfterEachGuard } from './guards/afterEach'
import { confirmLeave, hasUnsavedChanges } from '@/composables/useUnsavedChanges'
import { nativeOriginalPath, mountBasePath } from '@/api/labos-client'

if (typeof window !== 'undefined' && window.location.pathname.endsWith('/sso') && !window.location.hash.startsWith('#/sso')) {
  const base = mountBasePath()
  window.history.replaceState(null, '', `${base}/#/sso${window.location.search}`)
}

// 创建路由实例
export const router = createRouter({
  history: createWebHashHistory(),
  routes: staticRoutes // 静态路由
})

// 初始化路由
export function initRouter(app: App<Element>): void {
  configureNProgress() // 顶部进度条
  router.beforeEach((to, from) => {
    const hash = window.location.hash.replace(/^#\//, '#')
    const original = nativeOriginalPath(hash)
    // WebHashHistory prefixes legacy hashes with '/', before guards receive them.
    if (original && to.fullPath !== original && to.fullPath.endsWith('/' + hash.slice(1))) {
      const target = router.resolve(original)
      return { path: target.path, query: target.query, replace: true }
    }
    return to.fullPath === from.fullPath || confirmLeave()
  })
  window.addEventListener('beforeunload', event => {
    if (hasUnsavedChanges()) { event.preventDefault(); event.returnValue = '' }
  })
  setupBeforeEachGuard(router) // 路由前置守卫
  setupAfterEachGuard(router) // 路由后置守卫
  app.use(router)
}

// 主页路径，默认使用菜单第一个有效路径，配置后使用此路径
export const HOME_PAGE_PATH = ''
