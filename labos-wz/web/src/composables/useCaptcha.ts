import { computed, ref } from 'vue'
import { request } from '@/api/labos-client'

/** Fail closed if captcha configuration cannot be read; never bypass an enabled challenge. */
export function useCaptcha() {
  const enabled = ref<boolean | null>(null), image = ref(''), uuid = ref(''), code = ref(''), loading = ref(false), failure = ref('')
  let ticket = 0
  const ready = computed(() => enabled.value === false || (enabled.value === true && !!uuid.value && !!image.value))
  function reset() {
    ticket++
    loading.value = false
    enabled.value = null
    image.value = ''; uuid.value = ''; code.value = ''; failure.value = ''
  }
  async function refresh() {
    reset()
    const current = ticket; loading.value = true
    try {
      const result = await request<{ captchaEnabled: boolean; uuid?: string; img?: string }>('/api/captchaImage', { cache: 'no-store' })
      if (typeof result?.captchaEnabled !== 'boolean') throw new Error('验证码配置格式无效。')
      if (result.captchaEnabled && (typeof result.uuid !== 'string' || !/^[A-Za-z0-9-]{1,80}$/.test(result.uuid) ||
          typeof result.img !== 'string' || result.img.length > 300000 || !/^[A-Za-z0-9+/]+={0,2}$/.test(result.img))) throw new Error('验证码响应格式无效。')
      if (current !== ticket) return
      enabled.value = result.captchaEnabled; uuid.value = result.uuid || ''; image.value = result.img || ''
    } catch (error) {
      if (current === ticket) failure.value = error instanceof Error ? error.message : '验证码加载失败。'
    } finally { if (current === ticket) loading.value = false }
  }
  function payload() { return enabled.value ? { code: code.value.trim(), uuid: uuid.value } : {} }
  return { enabled, image, uuid, code, loading, failure, ready, refresh, payload, reset }
}
