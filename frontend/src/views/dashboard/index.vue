<template>
  <section class="labos-workspace" :aria-busy="loading">
    <div class="native-toolbar"><span class="labos-count">{{ date }}</span><ElButton :icon="Refresh" circle title="刷新工作台" aria-label="刷新工作台" :loading="loading" @click="load" /></div>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
    <p v-else-if="loading" class="labos-loading" role="status">正在读取工作台…</p>
    <template v-else-if="data">
      <dl v-if="metrics.length" class="native-metrics"><div v-for="item in metrics" :key="item.key"><dt>{{ item.label }}</dt><dd>{{ metric(item.target) }}</dd><small class="labos-count">{{ item.description }}</small></div></dl>
      <section class="native-section"><h2>业务模块</h2>
        <div class="native-modules"><RouterLink v-for="item in modules" :key="item.key" :to="modulePath(item.target)" class="native-module"><span><strong>{{ item.label }}</strong><small v-if="item.description">{{ item.description }}</small><small>{{ data.totals[item.target] || 0 }} 条业务记录</small></span><ElIcon><ArrowRight /></ElIcon></RouterLink></div>
        <ElEmpty v-if="!modules.length" description="暂无可访问的工作台模块" />
      </section>
    </template>
  </section>
</template>
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { ArrowRight, Refresh } from '@element-plus/icons-vue'
import { getDashboard, getDashboardItems, adminError, type DashboardData, type DashboardItem } from '@/api/native-admin'
import { canOpenModule, modulePath } from '@/api/native-navigation'
import { useUserStore } from '@/store/modules/user'
const user = useUserStore()
const loading = ref(false), error = ref(''), data = ref<DashboardData | null>(null), items = ref<DashboardItem[]>([])
const date = new Date().toLocaleDateString('zh-CN')
const visible = computed(() => items.value.filter(item => item.visible !== 0 && item.visible !== false).sort((a, b) => a.sort_order - b.sort_order || a.key.localeCompare(b.key)))
const metrics = computed(() => visible.value.filter(item => item.kind === 'metric'))
const modules = computed(() => visible.value.filter(item => item.kind === 'module' && canOpenModule(item.target, user.info.buttons || [])))
function metric(target: string) {
  if (!data.value) return '—'
  if (target === 'total') return Object.values(data.value.totals).reduce((sum, count) => sum + count, 0).toLocaleString()
  if (target === 'warnings') return data.value.warnings.toLocaleString()
  if (target === 'income' || target === 'expense') return '¥' + data.value.finance[target].toLocaleString('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
  return '—'
}
async function load() { if (loading.value) return; loading.value = true; error.value = ''; try { const [nextData, nextItems] = await Promise.all([getDashboard(), getDashboardItems()]); data.value = nextData; items.value = nextItems } catch (caught) { error.value = adminError(caught) } finally { loading.value = false } }
onMounted(load)
</script>
<style src="@/assets/styles/native-admin.css"></style>
