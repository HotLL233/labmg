<template>
  <ElConfigProvider
    size="default"
    :locale="currentLocale"
    :z-index="3000"
    :card="{
      shadow: 'never'
    }"
  >
    <RouterView v-slot="{ Component, route }">
      <component :is="Component" :key="route.name === 'PublicBorrow' ? route.path : undefined" />
    </RouterView>
    <SessionRecovery />
  </ElConfigProvider>
</template>

<script setup lang="ts">
  import { useUserStore } from './store/modules/user'
  import zh from 'element-plus/es/locale/lang/zh-cn'
  import { ensureLocaleLoaded } from './locales'
  import { toggleTransition } from './utils/ui/animation'
  import { initializeTheme } from './hooks/core/useTheme'
  import SessionRecovery from './components/labos/SessionRecovery.vue'

  const userStore = useUserStore()
  const { language } = storeToRefs(userStore)

  const currentLocale = shallowRef<typeof zh>(zh)
  watch(
    language,
    async (lang) => {
      if (lang === 'en') {
        await ensureLocaleLoaded(lang)
        const mod = await import('element-plus/es/locale/lang/en')
        if (language.value === 'en') currentLocale.value = mod.default
      } else {
        currentLocale.value = zh
      }
    },
    { immediate: true }
  )

  onBeforeMount(() => {
    toggleTransition(true)
    initializeTheme()
  })

  onMounted(() => {
    toggleTransition(false)
  })
</script>
