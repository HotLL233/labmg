<template>
  <section class="labos-workspace" :aria-busy="loading || busy">
    <div class="native-toolbar"><span class="labos-count">{{ rows.length }} 条已删除记录</span><ElButton :icon="Refresh" circle title="刷新回收站" aria-label="刷新回收站" :loading="loading" @click="load" /></div>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p><p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <div class="labos-table"><ArtTable :data="rows" :columns="columns" :loading="loading" :show-table-header="false" row-key="id" border empty-height="auto" empty-text="回收站为空">
      <template #module="{ row }">{{ moduleTitles[row.module] || row.module }}</template>
      <template #actions="{ row }"><div class="native-table-actions"><ElButton v-if="can('trash.write') && can(row.module + '.write')" :icon="RefreshLeft" :disabled="busy || uncertain" @click="mutate(row, false)">恢复</ElButton><ElButton v-if="can('trash.delete') && can(row.module + '.delete')" type="danger" link :icon="Delete" :disabled="busy || uncertain" @click="mutate(row, true)">彻底删除</ElButton></div></template>
    </ArtTable></div>
  </section>
</template>
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { Delete, Refresh, RefreshLeft } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import type { ColumnOption } from '@/types/component'
import { adminError, getTrash, writeAdmin, type TrashRow } from '@/api/native-admin'
import { LabosError } from '@/api/labos-client'
import { hasPermission, moduleTitles } from '@/api/native-navigation'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
const user = useUserStore(), can = (permission: string) => hasPermission(user.info.buttons || [], permission)
const rows = ref<TrashRow[]>([]), loading = ref(false), busy = ref(false), uncertain = ref(false), error = ref(''), notice = ref('')
useUnsavedChanges({ dirty: false, busy, uncertain, onBlocked: message => { error.value = message } })
const columns: ColumnOption[] = [{ prop: 'title', label: '名称', minWidth: 220, className: 'labos-name-cell' }, { prop: 'module', label: '模块', width: 140, useSlot: true }, { prop: 'code', label: '编号', minWidth: 140 }, { prop: 'owner', label: '负责人', minWidth: 120 }, { prop: 'deleted_at', label: '删除时间', minWidth: 160 }, { prop: 'actions', label: '操作', minWidth: 220, useSlot: true }]
async function load() { if (loading.value) return; loading.value = true; try { rows.value = await getTrash(); if (!uncertain.value) error.value = '' } catch (caught) { error.value = adminError(caught) } finally { loading.value = false } }
async function mutate(row: TrashRow, permanent: boolean) {
  if (busy.value || uncertain.value || !window.confirm(permanent ? `彻底删除“${row.title}”及其附件？此操作不可恢复。` : `将“${row.title}”恢复到${moduleTitles[row.module] || row.module}？`)) return
  busy.value = true; error.value = ''; notice.value = ''
  try { await writeAdmin('/api/trash/' + row.id + (permanent ? '' : '/restore'), permanent ? 'DELETE' : 'POST'); notice.value = permanent ? '记录已彻底删除。' : '记录已恢复。'; await load() }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = adminError(caught) }
  finally { busy.value = false }
}
onMounted(load)
</script>
<style src="@/assets/styles/native-admin.css"></style>
