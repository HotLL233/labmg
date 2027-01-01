<template>
  <section class="labos-workspace" :aria-busy="loading || busy">
    <ElTabs ref="tabsRef" :model-value="section" class="native-tabs" @update:model-value="openSection"><ElTabPane v-for="tab in tabs" :key="tab.key" :label="tab.label" :name="tab.key" /></ElTabs>
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p><p v-if="notice" class="native-status" role="status">{{ notice }}</p>
    <p v-if="uncertain" class="labos-error" role="alert">本次写入结果待确认，输入已保留，禁止再次提交。请先核对服务器最新记录；本接口没有请求状态查询或安全重试合同。</p>
    <div v-if="section !== 'integration' && section !== 'sso' && section !== 'notifications' && (section !== 'accounts' || uncertain)" class="native-toolbar"><span class="labos-count">{{ canWrite ? '可编辑' : '只读' }}</span><ElButton :icon="Refresh" :loading="loading" :disabled="busy" @click="refresh">{{ uncertain ? '核对最新数据' : '刷新' }}</ElButton></div>
    <section v-if="uncertain && reviewedAt" class="native-section native-review" aria-label="待确认写入核对">
      <h2>服务器最新字段核对</h2><p class="labos-count">读取时间：{{ reviewedAt }}。此接口不提供版本号或请求处理状态；字段相同也不能证明本次请求成功。密码不会从服务器返回，无法核验。</p>
      <dl v-for="row in reviewRows" :key="row.key" class="native-review-row"><dt>{{ row.key }}</dt><dd><strong>待确认输入</strong><pre>{{ reviewText(row.expected) }}</pre></dd><dd><strong>服务器最新字段</strong><pre>{{ reviewText(row.actual) }}</pre></dd></dl>
      <ElCheckbox v-model="reviewAccepted">我已人工核对具体字段及无法验证的敏感项</ElCheckbox>
      <div class="native-actions"><ElButton :disabled="!reviewAccepted || loading || busy" @click="resolveUncertain">解除锁定并丢弃待确认输入</ElButton></div>
    </section>
    <IntegrationPanel v-if="section === 'integration'" :can-manage="canWrite" />
    <SsoIntegrationPanel v-else-if="section === 'sso'" :can-manage="canWrite" />
    <NotificationsPanel v-else-if="section === 'notifications'" :config-mode="true" />
    <template v-else-if="section === 'accounts'">
      <div class="native-toolbar"><ElInput v-model="search" aria-label="搜索账号" clearable placeholder="搜索登录账号、姓名" class="account-search" /><div>
        <ElButton v-if="canWrite" type="primary" :icon="Plus" :disabled="locked" @click="editAccount()">新增账号</ElButton>
        <ElButton v-if="canWrite" :icon="Upload" :disabled="locked" @click="importOpen = true">批量导入</ElButton>
        <ElButton :icon="Download" @click="exportAccounts">导出账号 CSV</ElButton>
        <ElButton :icon="Refresh" circle aria-label="刷新账号" title="刷新账号" :loading="loading" :disabled="busy" @click="refresh" />
      </div></div>
      <p class="labos-count">业务账号可同时分配多个角色。本人改密请使用右上角「修改密码」。</p>
      <div class="labos-table"><ArtTable :data="filteredUsers" :columns="userColumns" :loading="loading" row-key="id" border :show-table-header="false" empty-height="auto" empty-text="暂无符合条件的账号" column-settings-key="management-accounts">
        <template #roles="{ row }">{{ row.roles.map(roleLabel).join('、') }}</template>
        <template #active="{ row }"><ElTag :type="row.active ? 'success' : 'info'">{{ row.active ? '启用' : '停用' }}</ElTag></template>
        <template #actions="{ row }"><div v-if="canWrite && !protectedAccount(row)" class="labos-row-actions">
          <ElButton :icon="Edit" link :disabled="locked" @click="editAccount(row)">编辑</ElButton>
          <ElButton link type="primary" :disabled="locked" @click="openPasswordReset(row)">重置密码</ElButton>
          <ElButton link :disabled="locked" @click="setAccountActive(row)">{{ row.active ? '停用' : '启用' }}</ElButton>
          <ElButton type="danger" :icon="Delete" link :disabled="locked" @click="deleteAccount(row)">删除</ElButton>
        </div></template>
      </ArtTable></div>
      <ElDialog v-if="canWrite" :model-value="accountOpen && !uncertain" :title="account.id ? '编辑账号' : '新增账号'" class="labos-fit-dialog" width="min(640px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :before-close="closeAccount">
        <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
        <form id="management-account-form" @submit.prevent="saveAccount"><div class="native-form"><label>登录账号<ElInput v-model="account.username" :disabled="locked || !!account.id" autocomplete="off" maxlength="30" required /></label><label>人员姓名<ElInput v-model="account.display_name" :disabled="locked" maxlength="30" required /></label><label>角色（可多选）<ElSelect v-model="account.roles" multiple aria-label="角色（可多选）" placeholder="请选择角色" :disabled="locked"><ElOption v-for="role in assignableRoles" :key="role.role" :label="roleLabel(role.role)" :value="role.role" /></ElSelect></label><label v-if="!account.id">初始密码<ElInput v-model="account.password" type="password" autocomplete="new-password" :disabled="locked" required maxlength="64" /></label></div></form>
        <template #footer><ElButton :disabled="locked" @click="closeAccount()">取消</ElButton><ElButton form="management-account-form" native-type="submit" type="primary" :icon="Check" :loading="busy" :disabled="locked || !accountDirty">保存账号</ElButton></template>
      </ElDialog>
      <ElDialog :model-value="Boolean(resetTarget) && !uncertain" title="重置密码" class="labos-fit-dialog" width="min(440px, calc(100% - 24px))"
        align-center append-to-body :close-on-click-modal="false" :close-on-press-escape="!locked" :show-close="!locked" @update:model-value="closePasswordReset">
        <ElForm id="management-reset-password-form" label-position="top" :disabled="locked" @submit.prevent="savePasswordReset">
          <p><strong>{{ resetTarget?.display_name }}</strong>（{{ resetTarget?.username }}）的现有会话将失效，需用新密码重新登录。</p>
          <ElFormItem label="新密码" required><ElInput v-model="resetForm.password" type="password" autocomplete="new-password" maxlength="64" /></ElFormItem>
          <ElFormItem label="确认新密码" required><ElInput v-model="resetForm.confirmation" type="password" autocomplete="new-password" maxlength="64" /></ElFormItem>
          <p class="labos-secondary">{{ passwordRule }}</p>
        </ElForm>
        <ElAlert v-if="error" :title="error" type="error" :closable="false" role="alert" />
        <template #footer><ElButton :disabled="locked" @click="closePasswordReset(false)">取消</ElButton><ElButton form="management-reset-password-form" native-type="submit" type="primary" :loading="busy" :disabled="locked">确认重置</ElButton></template>
      </ElDialog>
      <ElDialog v-if="canWrite" v-model="importOpen" title="批量导入账号" width="min(760px, calc(100% - 24px))" :close-on-click-modal="false" :before-close="closeImport">
        <p class="labos-count">多个角色用顿号分隔。新账号必填密码；已有账号将按 CSV 更新角色，密码留空则保留。</p>
        <div class="native-actions"><ElButton :icon="Download" @click="importTemplate">下载 CSV 模板</ElButton><LabosFilePicker label="选择账号 CSV" accept=".csv,text/csv" :disabled="locked || readingImport" :file-name="importName" @change="readImport" /></div>
        <p v-if="importError" class="labos-error" role="alert">{{ importError }}</p>
        <p v-if="readingImport" role="status">正在读取 CSV…</p>
        <div v-if="importRows.length" class="labos-table"><ArtTable :data="importRows" :columns="importColumns" :show-table-header="false" max-height="360" border empty-height="auto" column-settings-key="management-account-import"><template #roles="{ row }">{{ row.roles.map(roleLabel).join('、') }}</template></ArtTable></div>
        <template #footer><ElButton :disabled="busy || readingImport" @click="closeImport()">取消</ElButton><ElButton type="primary" :icon="Upload" :disabled="locked || readingImport || !importRows.length" :loading="busy" @click="submitImport">{{ importRows.length ? `导入 ${importRows.length} 条账号` : '导入账号' }}</ElButton></template>
      </ElDialog>
    </template>
    <template v-else-if="section === 'roles' && permissions">
      <div class="labos-table">
        <ArtTable :data="permissions.roles" :columns="roleColumns" row-key="role" border empty-height="auto" column-settings-key="management-roles">
          <template #name="{ row }">{{ roleLabel(row.role) }}</template>
          <template #responsibilities="{ row }">{{ roleResponsibilities[row.role] }}</template>
          <template #actions="{ row }"><ElButton v-if="row.assignable && canWrite" :icon="Edit" link :disabled="locked || loading" @click="editRole(row)">{{ row.inventoryScope ? '配置查看范围' : '配置权限' }}</ElButton><span v-else>固定权限</span></template>
        </ArtTable>
      </div>
      <ElDialog :model-value="!!roleDraft && !uncertain" :title="roleDraft ? roleLabel(roleDraft.role) + '权限' : '角色权限'" class="labos-fit-dialog" width="min(860px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :before-close="closeRole">
        <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
        <ElForm v-if="roleDraft?.inventoryScope" label-position="top" :disabled="locked || loading">
          <ElFormItem label="查看范围"><ElSelect v-model="roleDraft.inventoryScope.mode" aria-label="查看范围">
            <ElOption label="不开放库存" value="none" /><ElOption label="全部库存" value="all" /><ElOption label="按区域或仓库限制" value="selected" />
          </ElSelect></ElFormItem>
          <template v-if="roleDraft.inventoryScope.mode === 'selected'">
            <ElFormItem label="区域"><ElSelect v-model="roleDraft.inventoryScope.regionIds" multiple filterable aria-label="允许查看的区域" placeholder="不限制区域"><ElOption v-for="region in permissions.inventoryRegions" :key="region.id" :value="region.id" :label="region.name" /></ElSelect></ElFormItem>
            <ElFormItem label="仓库"><ElSelect v-model="roleDraft.inventoryScope.warehouses" multiple aria-label="允许查看的仓库" placeholder="不限制仓库"><ElOption v-for="warehouse in permissions.inventoryWarehouses" :key="warehouse.code" :value="warehouse.code" :label="warehouse.name" /></ElSelect></ElFormItem>
            <p class="labos-count">同时选择区域和仓库时，只显示两项都符合的库存。</p>
          </template>
        </ElForm>
        <ElCheckboxGroup v-else-if="roleDraft" v-model="roleDraft.permissions" class="native-permissions" :disabled="locked || loading">
          <section v-for="group in permissions.groups" :key="group.label">
            <h3>{{ group.label }}</h3>
            <ElCheckbox v-for="grant in group.grants.filter(item => !item.role || item.role === roleDraft?.role)" :key="grant.key" :value="grant.key">{{ grant.label }}</ElCheckbox>
          </section>
        </ElCheckboxGroup>
        <p v-if="roleMissing" class="labos-error" role="alert">{{ roleMissing }}</p>
        <template #footer><ElButton :disabled="locked" @click="closeRole()">取消</ElButton><ElButton type="primary" :icon="Check" :loading="busy" :disabled="locked || loading || !roleDirty || !!roleMissing" @click="saveRole">保存权限</ElButton></template>
      </ElDialog>
      <p class="labos-count">基础填报、基础库存查询和本人申请不受勾选影响。重开期初仍由系统管理员、主任或物资管理员办理。</p>
    </template>
    <template v-else-if="section === 'navigation' || section === 'dashboard'">
      <div v-if="canWrite" class="native-actions configuration-actions"><ElButton type="primary" :icon="Check" :disabled="locked || !configurationDirty" :loading="busy" @click="saveConfiguration">保存更改</ElButton><ElButton v-if="section === 'navigation'" :icon="Plus" :disabled="locked" @click="openNewNavigation">新增导航</ElButton><span v-if="configurationDirty" class="labos-count" role="status">有未保存的更改</span></div>
      <div class="labos-table native-section"><ArtTable :data="configurationRows" :columns="configurationColumns" :loading="loading" :show-table-header="false" row-key="key" border empty-height="auto" empty-text="暂无配置项目" :column-settings-key="`management-config-${section}`">
        <template #label="{ row }"><ElInput v-model="row.label" :aria-label="row.key + ' 名称'" :disabled="!canWrite || locked" maxlength="200" /></template>
        <template #description="{ row }"><ElInput v-model="row.description" :aria-label="row.key + ' 说明'" type="textarea" autosize :disabled="!canWrite || locked" maxlength="1000" /></template>
        <template #target="{ row }"><ElSelect v-if="section === 'navigation'" v-model="row.target" :aria-label="row.key + ' 目标'" :disabled="!canWrite || locked"><ElOption v-for="(label, key) in moduleTitles" :key="key" :label="label" :value="key" /></ElSelect><span v-else>{{ row.kind === 'metric' ? '统计' : '模块' }} / {{ moduleTitles[row.target] || row.target }}</span></template>
        <template #icon="{ row }"><ElInput v-model="row.icon" :aria-label="row.key + ' 图标'" :disabled="!canWrite || locked" maxlength="4" /></template>
        <template #sort_order="{ row }"><ElInputNumber v-model="row.sort_order" :aria-label="row.key + ' 排序'" :disabled="!canWrite || locked" :step="10" controls-position="right" /></template>
        <template #visible="{ row }"><ElSwitch v-model="row.visible" :active-value="1" :inactive-value="0" :aria-label="row.key + ' 显示'" :disabled="!canWrite || locked || section === 'navigation' && reservedHidden.includes(row.key)" /></template>
        <template #actions="{ row }"><ElButton v-if="canWrite && !['dashboard', 'permissions'].includes(row.key)" link type="danger" :icon="Delete" :disabled="locked" @click="deleteNavigation(row)">删除</ElButton></template>
      </ArtTable></div>
      <ElDialog v-if="section === 'navigation' && canWrite" :model-value="navOpen && !uncertain" title="新增导航" class="labos-fit-dialog" width="min(640px, calc(100% - 24px))" align-center append-to-body :close-on-click-modal="false" :before-close="closeNewNavigation">
        <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
        <form id="management-navigation-form" @submit.prevent="createNavigation"><div class="native-form"><label>唯一标识<ElInput v-model="newNav.key" :disabled="locked" required pattern="[a-z0-9_-]+" maxlength="100" /></label><label>名称<ElInput v-model="newNav.label" :disabled="locked" required maxlength="200" /></label><label>业务目标<ElSelect v-model="newNav.target" :disabled="locked"><ElOption v-for="(label, key) in moduleTitles" :key="key" :label="label" :value="key" /></ElSelect></label><label>图标<ElInput v-model="newNav.icon" :disabled="locked" maxlength="4" /></label><label class="native-wide">说明<ElInput v-model="newNav.description" :disabled="locked" maxlength="1000" /></label><label>排序<ElInputNumber v-model="newNav.sort_order" :disabled="locked" :step="10" /></label><ElCheckbox v-model="newNav.visible" :disabled="locked">显示</ElCheckbox></div></form>
        <template #footer><ElButton :disabled="locked" @click="closeNewNavigation()">取消</ElButton><ElButton form="management-navigation-form" native-type="submit" :icon="Plus" type="primary" :disabled="locked">新增导航</ElButton></template>
      </ElDialog>
    </template>
  </section>
</template>
<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Check, Delete, Download, Edit, Plus, Refresh, Upload } from '@element-plus/icons-vue'
import { newPasswordProblem, passwordRule } from '@/api/account-password'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
const IntegrationPanel = defineAsyncComponent(() => import('./integration.vue'))
const SsoIntegrationPanel = defineAsyncComponent(() => import('./sso.vue'))
const NotificationsPanel = defineAsyncComponent(() => import('../materials/notifications.vue'))
import { invalidateMetaCache } from '@/api/materials'
import type { ColumnOption } from '@/types/component'
import { adminError, adminReviewFields, adminReviewIntent, downloadAdmin, downloadCsv, getDashboardItems, getNavigation, getPermissions, getUsers, writeAdmin, type AdminReviewRow, type DashboardItem, type PermissionData, type UserRow } from '@/api/native-admin'
import { hasPermission, managementSections as tabs, moduleTitles, type NavigationItem } from '@/api/native-navigation'
import { userImportRows, type UserImportRow } from '@/api/user-import'
import { LabosError } from '@/api/labos-client'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import type { RoleRow } from '@/api/native-admin'
const route = useRoute(), router = useRouter(), user = useUserStore()
const tabsRef = ref<{ $el?: HTMLElement; tabNavRef?: { scrollToActiveTab?: () => void } }>()
function revealActiveTab() {
  void nextTick(() => {
    requestAnimationFrame(() => {
      tabsRef.value?.tabNavRef?.scrollToActiveTab?.()
      tabsRef.value?.$el?.querySelector<HTMLElement>('.el-tabs__item.is-active')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    })
  })
}
const canWrite = computed(() => hasPermission(user.info.buttons || [], 'permissions.write'))
const section = computed(() => route.path.split('/').at(-1) || 'accounts')
const loading = ref(false), busy = ref(false), uncertain = ref(false), error = ref(''), notice = ref('')
const reviewIntent = ref<AdminReviewRow[]>([]), reviewSnapshot = ref<Record<string, any>[]>([]), reviewedAt = ref(''), reviewAccepted = ref(false)
const reviewRows = computed(() => reviewIntent.value.map(row => {
  const latest = reviewSnapshot.value.find(item => String(section.value === 'accounts' ? item.username : section.value === 'roles' ? item.role : item.key) === row.key)
  return { key: row.key, expected: { ...row.fields, ...(row.deleted ? { 预期结果: '此项已删除' } : {}), ...(row.passwordChanged ? { 密码: '已提交非空密码，内容不展示' } : {}) }, actual: latest ? { ...adminReviewFields(section.value, latest), ...(row.passwordChanged ? { 密码: '服务端不返回，无法核验' } : {}) } : { 查询结果: '未找到此项' } }
}))
const reviewText = (value: unknown) => JSON.stringify(value, null, 2)
const locked = computed(() => busy.value || uncertain.value)
const permissions = ref<PermissionData | null>(null), users = ref<UserRow[]>([]), navigation = ref<NavigationItem[]>([]), dashboard = ref<DashboardItem[]>([]), search = ref('')
const originalConfig = new Map<string, string>()
const assignableRoles = computed(() => permissions.value?.roles.filter(role => role.assignable) || [])
const roleDraft = ref<RoleRow | null>(null), roleBase = ref('')
const grants = computed(() => permissions.value?.groups.flatMap(group => group.grants) || [])
const roleSettings = (row: RoleRow) => row.inventoryScope || [...row.permissions].sort()
const roleDirty = computed(() => !!roleDraft.value && JSON.stringify(roleSettings(roleDraft.value)) !== roleBase.value)
const roleMissing = computed(() => {
  const scope = roleDraft.value?.inventoryScope
  if (scope) return scope.mode === 'selected' && !scope.regionIds.length && !scope.warehouses.length ? '请至少选择一个区域或仓库。' : ''
  const selected = roleDraft.value?.permissions || []
  for (const grant of grants.value) {
    if (!selected.includes(grant.key)) continue
    const missing = grant.requires.find(key => !selected.includes(key))
    if (missing) return `“${grant.label}”需要同时勾选“${grants.value.find(item => item.key === missing)?.label}”。`
  }
  return ''
})
const accountOpen = ref(false), account = reactive({ id: 0, username: '', display_name: '', roles: ['common'], password: '' }), accountBase = ref('')
const resetTarget = ref<UserRow | null>(null), resetForm = reactive({ password: '', confirmation: '' })
const importRows = ref<UserImportRow[]>([]), importOpen = ref(false), importName = ref(''), importError = ref(''), readingImport = ref(false)
const emptyNav = () => ({ key: '', label: '', icon: '', description: '', target: 'dashboard', sort_order: 999, visible: true })
const newNav = reactive(emptyNav()), navOpen = ref(false), reservedHidden = ['permissions', 'people', 'trash', 'datahub']
const newNavDirty = computed(() => JSON.stringify(newNav) !== JSON.stringify(emptyNav()))
const accountDirty = computed(() => accountOpen.value && JSON.stringify(account) !== accountBase.value)
const configurationRows = computed(() => section.value === 'navigation' ? navigation.value : dashboard.value)
const configurationDirty = computed(() => configurationRows.value.some(row => originalConfig.get(row.key) !== JSON.stringify(row)))
const dirty = computed(() => section.value === 'accounts' ? accountDirty.value || !!importRows.value.length || Boolean(resetForm.password || resetForm.confirmation) : section.value === 'roles' ? roleDirty.value : configurationDirty.value || section.value === 'navigation' && newNavDirty.value)
useUnsavedChanges({ dirty, busy, uncertain, onBlocked: message => { error.value = message } })
const roleLabel = (role: string) => permissions.value?.roleNames[role] || role
const roleResponsibilities: Record<string, string> = {
  admin: '配置系统，维护人员账号和角色，查看审计和物资记录，重新开启期初。',
  LAB_MANAGER: '查看库存、金额、报表及审计，审核申报，重新开启期初。',
  MATERIAL: '办理建档、申报汇总及正式提交、验收入库、领用和归还、标签、盘点及期初登记，重新开启期初。',
  common: '查询基本库存信息，填写申报，申请领用，查看本人相关记录。',
  INVENTORY_VIEWER: '在配置范围内查看库存和批次。兼任其他角色时，按其他角色已有权限办理业务。'
}
const roleColumns: ColumnOption[] = [
  { prop: 'name', label: '角色', minWidth: 150, useSlot: true },
  { prop: 'responsibilities', label: '默认职责', minWidth: 360, useSlot: true },
  { prop: 'actions', label: '操作', minWidth: 140, useSlot: true }
]
function editRole(row: RoleRow) {
  if (roleDirty.value && !window.confirm('放弃尚未保存的权限修改？')) return
  const selected = grants.value.filter(grant => (!grant.role || grant.role === row.role) && row.permissions.includes(grant.key)).map(grant => grant.key).sort()
  const scope = row.inventoryScope
  roleDraft.value = { ...row, permissions: selected, inventoryScope: scope ? { ...scope, regionIds: [...scope.regionIds], warehouses: [...scope.warehouses] } : undefined }
  roleBase.value = JSON.stringify(roleSettings(roleDraft.value)); error.value = ''
}
function closeRole(done?: () => void) { if (locked.value || roleDirty.value && !window.confirm('放弃尚未保存的权限修改？')) return; roleDraft.value = null; done?.() }
async function saveRole() {
  const draft = roleDraft.value
  if (!draft || roleMissing.value || !roleDirty.value) return
  await run('/api/lab/permissions/roles/' + encodeURIComponent(draft.role), 'PUT', { permissions: draft.permissions, inventoryScope: draft.inventoryScope, version: draft.version }, (saved: RoleRow) => {
    invalidateMetaCache()
    if (permissions.value) permissions.value.roles = permissions.value.roles.map(row => row.role === saved.role ? saved : row)
    roleDraft.value = null
  })
}
const filteredUsers = computed(() => users.value.filter(row => (row.username + '\n' + row.display_name).toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase())))
const userColumns: ColumnOption[] = [{ prop: 'username', label: '登录账号', minWidth: 140, className: 'labos-name-cell' }, { prop: 'display_name', label: '人员姓名', minWidth: 130 }, { prop: 'roles', label: '角色', minWidth: 180, useSlot: true }, { prop: 'active', label: '状态', minWidth: 92, align: 'center', useSlot: true }, { prop: 'actions', label: '操作', minWidth: 236, useSlot: true, className: 'labos-action-cell' }]
const importColumns: ColumnOption[] = [{ prop: 'sourceRow', label: 'CSV行', width: 80 }, { prop: 'username', label: '登录账号', minWidth: 180 }, { prop: 'display_name', label: '人员姓名', minWidth: 180 }, { prop: 'roles', label: '角色', useSlot: true, minWidth: 200 }]
const configurationColumns = computed<ColumnOption[]>(() => [{ prop: 'key', label: '标识', minWidth: 120 }, { prop: 'label', label: '名称', minWidth: 160, useSlot: true }, { prop: 'description', label: '说明', minWidth: 220, useSlot: true }, { prop: 'target', label: '目标', minWidth: 180, useSlot: true }, ...(section.value === 'navigation' ? [{ prop: 'icon', label: '图标', width: 90, useSlot: true }] : []), { prop: 'sort_order', label: '排序', width: 150, useSlot: true }, { prop: 'visible', label: '显示', width: 80, useSlot: true }, ...(section.value === 'navigation' ? [{ prop: 'actions', label: '操作', width: 100, useSlot: true }] : [])])
async function openSection(value: string | number) { await router.push('/management/' + value) }
async function load() {
  if (['integration', 'sso', 'notifications'].includes(section.value)) return
  loading.value = true
  try {
    if (section.value === 'accounts') {
      const [permData, userData] = await Promise.all([getPermissions(), getUsers()])
      permissions.value = permData
      users.value = userData
    } else if (section.value === 'roles') {
      permissions.value = await getPermissions()
    } else {
      const rows = section.value === 'navigation' ? await getNavigation() : await getDashboardItems()
      if (section.value === 'navigation') navigation.value = rows as NavigationItem[]
      else dashboard.value = rows as DashboardItem[]
      originalConfig.clear()
      for (const row of rows) originalConfig.set(row.key, JSON.stringify(row))
    }
  } catch (caught) { error.value = adminError(caught) } finally { loading.value = false }
}
async function refresh() {
  if (loading.value || busy.value) return
  if (dirty.value && !uncertain.value && !window.confirm('刷新会放弃当前未保存输入，继续吗？')) return
  if (uncertain.value) {
    loading.value = true; error.value = ''; reviewedAt.value = ''; reviewAccepted.value = false
    try {
      if (section.value === 'accounts') reviewSnapshot.value = await getUsers()
      else if (section.value === 'roles') reviewSnapshot.value = (await getPermissions()).roles
      else reviewSnapshot.value = section.value === 'navigation' ? await getNavigation() : await getDashboardItems()
      reviewedAt.value = new Date().toLocaleString('zh-CN')
    } catch (caught) { error.value = adminError(caught) } finally { loading.value = false }
    return
  }
  error.value = ''; await load(); if (section.value === 'accounts') { resetAccount(); discardImport(); clearPasswordReset() }; roleDraft.value = null; resetNewNavigation()
}
function markUncertain(intent: AdminReviewRow[]) { uncertain.value = true; reviewIntent.value = intent; reviewSnapshot.value = []; reviewedAt.value = ''; reviewAccepted.value = false }
function resolveUncertain() {
  if (!uncertain.value || !reviewedAt.value || !reviewAccepted.value || !window.confirm('仅解除本页锁定并丢弃本页全部未保存输入，不会重新发送请求，也不表示上次写入成功。密码修改无法通过查询核验。确定继续？')) return
  if (section.value === 'accounts') { users.value = reviewSnapshot.value as UserRow[]; resetAccount(); discardImport() }
  else if (section.value === 'roles') { if (permissions.value) permissions.value.roles = reviewSnapshot.value as RoleRow[]; roleDraft.value = null }
  else { const rows = reviewSnapshot.value; if (section.value === 'navigation') navigation.value = rows as NavigationItem[]; else dashboard.value = rows as DashboardItem[]; originalConfig.clear(); for (const row of rows) originalConfig.set(row.key, JSON.stringify(row)); resetNewNavigation(); if (section.value === 'navigation') window.dispatchEvent(new Event('labos-navigation-updated')) }
  uncertain.value = false; reviewIntent.value = []; reviewedAt.value = ''; reviewAccepted.value = false; error.value = ''; notice.value = '已按人工核对结果解除锁定，待确认输入已丢弃；未重发请求。'
}
async function run(url: string, method: 'POST' | 'PUT' | 'DELETE', payload: unknown, done: (result: any) => void | Promise<void>) {
  if (locked.value || !canWrite.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try { const result = await writeAdmin(url, method, payload); notice.value = '已保存。'; try { await done(result) } catch (caught) { error.value = '已保存，但刷新失败：' + adminError(caught) } }
  catch (caught) { if (caught instanceof LabosError && caught.uncertain) markUncertain(adminReviewIntent(section.value, url, method, payload)); error.value = adminError(caught) }
  finally { busy.value = false }
}
function resetAccount() { Object.assign(account, { id: 0, username: '', display_name: '', roles: ['common'], password: '' }); accountBase.value = JSON.stringify(account); accountOpen.value = false }
function editAccount(row?: UserRow) { if (accountDirty.value && !window.confirm('放弃当前未保存的账号修改？')) return; Object.assign(account, row ? { id: row.id, username: row.username, display_name: row.display_name, roles: [...row.roles], password: '' } : { id: 0, username: '', display_name: '', roles: ['common'], password: '' }); error.value = ''; accountOpen.value = true; accountBase.value = JSON.stringify(account) }
function closeAccount(done?: () => void) { if (locked.value || accountDirty.value && !window.confirm('放弃当前未保存的账号修改？')) return; resetAccount(); done?.() }
async function saveAccount() { if (!account.username.trim() || !account.display_name.trim() || !account.roles.length || !account.id && !account.password) { error.value = '账号、姓名、角色和新账号密码不能为空。'; return }; const body = { username: account.username.trim(), display_name: account.display_name.trim(), roles: account.roles, ...(!account.id ? { password: account.password } : {}) }; await run('/api/users' + (account.id ? '/' + account.id : ''), account.id ? 'PUT' : 'POST', body, async () => { resetAccount(); users.value = await getUsers() }) }
const protectedAccount = (row: UserRow) => row.id === 1 || row.id === user.info.userId
function clearPasswordReset() { resetTarget.value = null; resetForm.password = ''; resetForm.confirmation = '' }
function closePasswordReset(visible: boolean) { if (!visible && !locked.value) { clearPasswordReset(); error.value = '' } }
function openPasswordReset(row: UserRow) {
  if (locked.value || protectedAccount(row)) return
  clearPasswordReset(); resetTarget.value = row; error.value = ''
}
async function savePasswordReset() {
  const row = resetTarget.value
  if (!row || locked.value || protectedAccount(row)) return
  error.value = newPasswordProblem(resetForm.password, resetForm.confirmation)
  if (error.value) return
  await run('/api/users/' + row.id, 'PUT', { username: row.username, password: resetForm.password }, () => {
    clearPasswordReset(); notice.value = '密码已重置，该账号需用新密码重新登录。'
  })
  if (uncertain.value) clearPasswordReset()
}
async function setAccountActive(row: UserRow) {
  const active = !row.active
  if (!window.confirm(`确定${active ? '启用' : '停用'}账号“${row.username}”？${active ? '' : '停用后该账号不能登录，现有会话将失效。'}`)) return
  await run('/api/users/' + row.id, 'PUT', { username: row.username, active }, async () => { users.value = await getUsers() })
}
async function deleteAccount(row: UserRow) {
  if (!window.confirm(`确定删除账号“${row.username}”？账号将不能登录，历史业务记录会保留。`)) return
  await run('/api/users/' + row.id, 'DELETE', { username: row.username }, async () => { users.value = await getUsers() })
}
async function exportAccounts() { try { await downloadAdmin('/api/users/export', '人员账号.csv') } catch (caught) { error.value = adminError(caught) } }
function discardImport() { importRows.value = []; importName.value = ''; importError.value = ''; importOpen.value = false }
function closeImport(done?: () => void) {
  if (busy.value || readingImport.value) return
  if (importRows.value.length && !uncertain.value && !window.confirm('放弃尚未导入的账号？')) return
  if (uncertain.value) { importOpen.value = false; done?.(); return }
  discardImport(); done?.()
}
async function readImport(event: Event) {
  const file = (event.target as HTMLInputElement).files?.[0]; if (!file || !permissions.value || locked.value || readingImport.value) return
  importRows.value = []; importName.value = file.name; importError.value = ''; readingImport.value = true
  try {
    if (!/\.csv$/i.test(file.name)) throw Error('请选择 CSV 文件。')
    if (file.size > 5 * 1024 * 1024) throw Error('CSV 文件过大，请分批导入，每次最多 200 条。')
    const text = await file.text()
    if (importOpen.value && section.value === 'accounts' && permissions.value) importRows.value = userImportRows(text, permissions.value)
  } catch (caught) { importError.value = adminError(caught) }
  finally { readingImport.value = false }
}
function importTemplate() { downloadCsv([['登录账号', '人员姓名', '角色', '密码']], '人员账号导入模板.csv') }
async function submitImport() {
  if (!importRows.value.length || locked.value || readingImport.value || !window.confirm(`导入 ${importRows.value.length} 条账号？同名账号将被更新，非空密码会重置密码并使其会话失效。`)) return
  importError.value = ''
  await run('/api/users/import', 'POST', { rows: importRows.value }, async () => { discardImport(); users.value = await getUsers() })
  if (importOpen.value && uncertain.value) importOpen.value = false
  else if (importOpen.value) importError.value = error.value
}
function openNewNavigation() { error.value = ''; navOpen.value = true }
function resetNewNavigation() { Object.assign(newNav, emptyNav()); navOpen.value = false }
function closeNewNavigation(done?: () => void) { if (locked.value || newNavDirty.value && !window.confirm('放弃尚未保存的导航？')) return; resetNewNavigation(); done?.() }
async function createNavigation() { await run('/api/ui-config/nav', 'POST', { ...newNav }, (row: NavigationItem) => { navigation.value.push(row); originalConfig.set(row.key, JSON.stringify(row)); resetNewNavigation(); window.dispatchEvent(new Event('labos-navigation-updated')) }) }
async function deleteNavigation(row: NavigationItem) { if (!window.confirm(`删除导航“${row.label}”？仅删除菜单配置，不删除业务记录。`)) return; await run('/api/ui-config/nav/' + encodeURIComponent(row.key), 'DELETE', undefined, () => { navigation.value = navigation.value.filter(item => item.key !== row.key); originalConfig.delete(row.key); window.dispatchEvent(new Event('labos-navigation-updated')) }) }
async function saveConfiguration() {
  if (locked.value || !canWrite.value) return
  busy.value = true; error.value = ''; notice.value = ''; let saved = 0
  try { for (const row of configurationRows.value) { if (originalConfig.get(row.key) === JSON.stringify(row)) continue; const next = await writeAdmin<NavigationItem | DashboardItem>('/api/ui-config/' + (section.value === 'navigation' ? 'nav/' : 'dashboard/') + encodeURIComponent(row.key), 'PUT', { ...row, visible: !!row.visible }); Object.assign(row, next); originalConfig.set(row.key, JSON.stringify(row)); saved++ }; notice.value = `已保存 ${saved} 项配置。`; if (section.value === 'navigation') window.dispatchEvent(new Event('labos-navigation-updated')) }
  catch (caught) { if (caught instanceof LabosError && caught.uncertain) markUncertain(configurationRows.value.filter(row => originalConfig.get(row.key) !== JSON.stringify(row)).flatMap(row => adminReviewIntent(section.value, '/api/ui-config/' + row.key, 'PUT', row))); error.value = `已保存 ${saved} 项，其余输入已保留。` + adminError(caught) }
  finally { busy.value = false }
}
watch(section, revealActiveTab)
onMounted(() => { revealActiveTab(); void load() })
</script>
<style scoped>
.native-tabs :deep(.el-tabs__item) { padding: 0 12px; }
.account-search { flex: 1 1 220px; max-width: 340px; min-width: 0; }
.account-search :deep(.el-input__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  box-shadow: 0 0 0 1px transparent inset;
  padding-inline: 14px;
}
.account-search :deep(.el-input__wrapper.is-focus) {
  background: #fff;
  box-shadow: 0 0 0 1.5px var(--labos-primary) inset;
}
.configuration-actions { position: sticky; z-index: 5; top: 86px; padding-block: 6px; background: var(--labos-surface); }
.el-dialog .labos-table { margin-top: 10px; }
@media (max-width: 767px) { .configuration-actions { top: 54px; } }
@media (max-width: 520px) { .account-search { flex-basis: 100%; max-width: none; } }
</style>
