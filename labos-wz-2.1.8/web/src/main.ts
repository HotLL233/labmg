import App from './App.vue'
import { createApp } from 'vue'
import { initStore } from './store'
import { initRouter } from './router'
import language from './locales'
import { useUserStore } from './store/modules/user'
import { fetchSession, userInfo } from './api/auth'
import { nativeOriginalPath } from './api/labos-client'
import 'element-plus/es/components/message-box/style/css'
import '@styles/core/tailwind.css'
import '@styles/index.scss'
import '@styles/labos.css'
import '@styles/native-admin.css'
import { setupRippleDirective } from './directives/business/ripple'

async function start() {
  const original = nativeOriginalPath(location.hash)
  if (original) history.replaceState(null, '', location.pathname + location.search + '#' + original)
  const app = createApp(App)
  initStore(app)
  const user = useUserStore()
  try {
    const session = await fetchSession()
    user.appVersion = session.appVersion
    if (session.user) {
      user.setUserInfo(userInfo(session.user))
      user.setLoginStatus(true)
    }
  } catch (error) {
    user.sessionError = error instanceof Error ? error.message : '会话读取失败'
  }
  window.addEventListener('labos-session-expired', () => {
    if (user.isLogin) user.sessionError = '登录已过期，请重新验证当前账号。当前页面输入仍保留。'
  })
  initRouter(app)
  setupRippleDirective(app)
  app.use(language)
  app.mount('#app')
}

start()
