<template>
  <section class="labos-workspace" :aria-busy="loading || busy">
    <div class="native-toolbar">
      <label>对象模块<ElSelect v-model="entity" :disabled="busy || uncertain" @change="load"><ElOption v-for="(label, key) in modules" :key="key" :label="label" :value="key" /></ElSelect></label>
      <div><ElButton :icon="Refresh" circle title="刷新日志" aria-label="刷新日志" :loading="loading" @click="load" /><ElButton v-if="can('export.read')" :icon="Download" :disabled="loading || !rows.length" @click="exportRows">导出已加载日志</ElButton></div>
    </div>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p><p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <p class="labos-count">{{ rows.length }} 条已加载日志，最多显示当前模块最新 500 条</p>
    <div class="labos-table"><ArtTable :data="pageRows" :columns="columns" :loading="loading" :show-table-header="false" row-key="id" border empty-height="auto" empty-text="暂无审计日志" :pagination="pagination" :pagination-options="paginationOptions" @pagination:current-change="page = $event">
      <template #detail="{ row }"><span class="labos-note">{{ row.detail || '—' }}</span></template>
      <template #actions="{ row }"><ElButton v-if="can('audit.delete')" type="danger" link :icon="Delete" :disabled="busy || uncertain" @click="remove(row.id)">删除</ElButton></template>
    </ArtTable></div>
    <section v-if="can('audit.delete')" class="native-section"><h2>日志清理</h2><div class="native-toolbar"><label>截止日期（含当天）<ElInput v-model="before" type="date" :disabled="busy || uncertain" /></label><ElButton type="danger" :icon="Delete" :disabled="busy || uncertain || loading" @click="clear">清理当前筛选日志</ElButton></div></section>
  </section>
</template>
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { Delete, Download, Refresh } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { adminError, downloadCsv, getAudit, writeAdmin, type AuditRow } from '@/api/native-admin'
import { LabosError } from '@/api/labos-client'
import { hasPermission } from '@/api/native-navigation'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
const user = useUserStore(), can = (permission: string) => hasPermission(user.info.buttons || [], permission)
const modules = { '': '全部日志', records: '业务记录', files: '文件附件', users: '人员账号', role_permissions: '角色权限', nav_items: '侧边栏配置' }
const rows = ref<AuditRow[]>([]), entity = ref(''), before = ref(''), loading = ref(false), busy = ref(false), uncertain = ref(false), error = ref(''), notice = ref(''), page = ref(1)
useUnsavedChanges({ dirty: false, busy, uncertain, onBlocked: message => { error.value = message } })
const columns: ColumnOption[] = [{ prop: 'created_at', label: '时间', minWidth: 160 }, { prop: 'display_name', label: '用户', minWidth: 110 }, { prop: 'action', label: '操作', width: 100 }, { prop: 'entity', label: '对象模块', minWidth: 120 }, { prop: 'entity_id', label: '对象编号', width: 100 }, { prop: 'detail', label: '详情', minWidth: 240, useSlot: true }, { prop: 'actions', label: '操作', width: 100, useSlot: true }]
const pageRows = computed(() => rows.value.slice((page.value - 1) * 20, page.value * 20)), pagination = computed(() => ({ current: page.value, size: 20, total: rows.value.length }))
const paginationOptions = { layout: 'total, prev, pager, next', pagerCount: 5 }
async function load() { if (loading.value) return; loading.value = true; try { rows.value = await getAudit(entity.value); page.value = 1; if (!uncertain.value) error.value = '' } catch (caught) { error.value = adminError(caught) } finally { loading.value = false } }
async function mutate(url: string) {
  if (busy.value || uncertain.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try { const result = await writeAdmin<{ deleted?: number }>(url, 'DELETE'); notice.value = result.deleted === undefined ? '日志已删除。' : `已删除 ${result.deleted} 条日志。`; await load() }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = adminError(caught) }
  finally { busy.value = false }
}
function remove(id: number) { if (window.confirm('确定永久删除此条审计日志？此操作不可恢复。')) void mutate('/api/audit/' + id) }
function clear() {
  if (before.value && !/^\d{4}-\d{2}-\d{2}$/.test(before.value)) { error.value = '请选择有效的截止日期。'; return }
  if (!window.confirm(`永久删除${modules[entity.value as keyof typeof modules]}${before.value ? '截至 ' + before.value : '全部日期'}的全部日志？范围可能超过已加载的 500 条，删除后不可恢复。`)) return
  const params = new URLSearchParams(); if (entity.value) params.set('entity', entity.value); if (before.value) params.set('before', before.value)
  void mutate('/api/audit' + (params.size ? '?' + params : ''))
}
function exportRows() { downloadCsv([['时间', '用户', '操作', '对象模块', '对象编号', '详情'], ...rows.value.map(row => [row.created_at, row.display_name, row.action, row.entity, row.entity_id, row.detail])], '审计日志-已加载范围.csv') }
onMounted(load)
</script>
<style src="@/assets/styles/native-admin.css"></style>
