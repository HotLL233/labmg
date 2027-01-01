<template>
  <section class="labos-workspace datahub-workspace" :aria-busy="busy">
    <ElTabs :model-value="tab" @update:model-value="changeTab">
      <ElTabPane label="备份与恢复" name="materials" />
      <ElTabPane v-if="caps.backup || caps.restore || isAdmin" label="自动备份与网盘" name="schedule" />
      <ElTabPane v-if="can('backup.read') && can('materials.read') && can('materials.amount.read')" label="旧物资归档" name="legacy" />
      <ElTabPane label="恢复与升级说明" name="recovery" />
    </ElTabs>

    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <ElAlert v-if="status" :title="status" type="success" :closable="false" show-icon />
    <ElAlert v-if="uncertain" title="恢复结果待确认，数据可能已经写入。所选文件已保留，请联系管理员核对，勿再次恢复。" type="warning" :closable="false" show-icon />

    <!-- Tab 1: Full / Incremental Backup & Restore -->
    <section v-if="tab === 'materials'" class="datahub-section">
      <div class="datahub-heading">
        <h2>全量 / 增量备份与恢复</h2>
        <ElButton :icon="Refresh" circle title="刷新状态" aria-label="刷新状态" :loading="metaLoading" :disabled="busy || uncertain" @click="refreshAll" />
      </div>
      <p>备份包包含完整 PostgreSQL 数据库导出（含柜型、规则、字典、照片元数据及全部业务数据）和部署主机照片目录（全量打包全部照片，增量仅打包新增/变更照片并记录删除清单）。</p>

      <div v-if="caps.backup || isAdmin" class="datahub-actions" style="margin: 10px 0">
        <ElInput v-model="backupNote" class="bk-note-input" placeholder="可选填写备份备注（如：月底盘点前）" maxlength="120" style="width: 260px" />
        <ElButton :icon="Download" type="primary" :loading="busy" :disabled="uncertain" @click="triggerBackup('full')">立即全量备份</ElButton>
        <ElButton :icon="Download" :loading="busy" :disabled="uncertain" @click="triggerBackup('incremental')">立即增量备份</ElButton>
      </div>

      <div v-if="bkStatus" class="bk-stat-grid" style="margin-bottom: 12px">
        <div class="bk-stat-card">
          <div class="bk-stat-label">主机磁盘可用 / 总量</div>
          <div class="bk-stat-val">{{ fmtBytes(bkStatus.diskFreeBytes) }} / {{ fmtBytes(bkStatus.diskTotalBytes) }}</div>
          <div class="bk-stat-sub" :title="bkStatus.backupDir">目录：{{ bkStatus.backupDir }}</div>
        </div>
        <div class="bk-stat-card">
          <div class="bk-stat-label">主机照片目录占用</div>
          <div class="bk-stat-val">{{ fmtBytes(bkStatus.imageBytesOnDisk) }}</div>
          <div class="bk-stat-sub">{{ bkStatus.activeImageRecords }} 条记录 / {{ bkStatus.imageFilesOnDisk }} 个文件</div>
        </div>
        <div class="bk-stat-card">
          <div class="bk-stat-label">本地备份包占用</div>
          <div class="bk-stat-val">{{ fmtBytes(bkStatus.backupBytesOnDisk) }}</div>
          <div class="bk-stat-sub">共 {{ bkStatus.backupFilesOnDisk }} 个压缩包文件</div>
        </div>
        <div class="bk-stat-card">
          <div class="bk-stat-label">上传限制与工具状态</div>
          <div class="bk-stat-val">照片 ≤ {{ bkStatus.maxImageUploadMb }} MB</div>
          <div class="bk-stat-sub">
            请求体 ≤ {{ bkStatus.maxRequestBodyMb }} MB ·
            pg_dump: {{ bkStatus.pgDumpReady ? '就绪' : '未检测到' }} ·
            pg_restore: {{ bkStatus.pgRestoreReady ? '就绪' : '未检测到' }}
          </div>
        </div>
      </div>

      <p v-if="metaLoading" role="status">正在读取备份状态…</p>
      <p v-else-if="metaError" role="alert" class="labos-search-error">{{ metaError }}</p>
      <p v-else-if="!caps.backup && !caps.restore && !isAdmin">当前账号没有物资备份或恢复权限。</p>

      <ElTable v-if="caps.backup || isAdmin" :data="bkRecords" size="small" border empty-text="暂无备份记录，点击上方按钮执行首次全量备份" style="margin-top: 8px">
        <ElTableColumn prop="id" label="编号" width="60" />
        <ElTableColumn label="类型" width="76">
          <template #default="{ row }">
            <ElTag size="small" :type="row.backupMode === 'full' ? 'primary' : 'success'">{{ row.backupModeLabel }}</ElTag>
          </template>
        </ElTableColumn>
        <ElTableColumn label="触发" width="62" prop="triggerKindLabel" />
        <ElTableColumn prop="fileName" label="文件名" min-width="210" show-overflow-tooltip />
        <ElTableColumn label="总大小" width="88">
          <template #default="{ row }">{{ fmtBytes(row.fileSizeBytes) }}</template>
        </ElTableColumn>
        <ElTableColumn label="照片数" width="86">
          <template #default="{ row }">
            {{ row.imageCount }}<span v-if="row.deletedImageCount" class="labos-count"> (-{{ row.deletedImageCount }})</span>
          </template>
        </ElTableColumn>
        <ElTableColumn label="网盘同步" min-width="210">
          <template #default="{ row }">
            <div v-if="row.pushResults?.length" class="bk-push-tags">
              <ElTag
                v-for="(p, i) in row.pushResults"
                :key="i"
                size="small"
                :type="p.ok ? 'success' : 'danger'"
                :title="p.message"
              >
                {{ p.name }}：{{ p.status }}
              </ElTag>
            </div>
            <span v-else class="labos-count">未推送</span>
          </template>
        </ElTableColumn>
        <ElTableColumn prop="createdAt" label="创建时间" width="150" />
        <ElTableColumn label="操作" width="210">
          <template #default="{ row }">
            <ElButton link type="primary" @click="downloadRecord(row)">下载</ElButton>
            <ElButton v-if="isAdmin" link type="primary" :disabled="busy" @click="pushRecord(row)">推送</ElButton>
            <ElButton v-if="isAdmin" link type="warning" :disabled="busy" @click="restoreRecord(row)">恢复</ElButton>
            <ElButton v-if="isAdmin" link type="danger" :disabled="busy" @click="removeRecord(row)">删除</ElButton>
          </template>
        </ElTableColumn>
      </ElTable>

      <section v-if="caps.restore || isAdmin" class="datahub-restore">
        <h3>上传备份包预检与恢复</h3>
        <p>支持上传本系统生成的 <strong>.zip</strong> 备份包（全量或增量）；恢复会覆盖当前库并写入对应照片文件，请先确认已做好当前库备份。</p>
        <LabosFilePicker label="选择备份 .zip" accept=".zip,application/zip" :file-name="restoreFile?.name" :disabled="busy || uncertain" @change="selectZip($event)" />
        <span v-if="restoreFile" class="labos-count">{{ restoreFile.name }} · {{ fmtBytes(restoreFile.size) }}</span>
        <div class="native-actions">
          <ElButton :disabled="busy || uncertain || !restoreFile" :loading="busy" @click="preflightZip">预检备份包</ElButton>
          <ElButton :icon="Upload" type="danger" plain :disabled="busy || uncertain || !restoreFile || !isAdmin" :loading="busy" @click="restoreZip">从压缩包恢复</ElButton>
        </div>
      </section>
    </section>

    <!-- Tab 2: Auto-Backup Frequency, Retention & Netdisk Targets -->
    <section v-else-if="tab === 'schedule'" class="datahub-section">
      <h2>自动备份频率与保留个数</h2>
      <p>开启后由后台定时任务自动执行并按保留个数清理过期包；被增量备份引用的基线全量包会自动保护不被误删。</p>
      <ElForm label-position="top" size="small" class="bk-cfg-form" @submit.prevent="submitConfig">
        <ElFormItem label="启用自动定时备份" class="bk-wide">
          <ElSwitch v-model="cfgForm.autoEnabled" />
        </ElFormItem>
        <ElFormItem label="全量备份频率（小时，168 = 每周）">
          <ElInputNumber v-model="cfgForm.fullIntervalHours" :min="1" :max="8760" style="width: 100%" />
        </ElFormItem>
        <ElFormItem label="增量备份频率（小时，0 = 关闭增量，24 = 每天）">
          <ElInputNumber v-model="cfgForm.incrIntervalHours" :min="0" :max="8760" style="width: 100%" />
        </ElFormItem>
        <ElFormItem label="保留全量备份个数">
          <ElInputNumber v-model="cfgForm.keepFullCount" :min="1" :max="200" style="width: 100%" />
        </ElFormItem>
        <ElFormItem label="保留增量备份个数">
          <ElInputNumber v-model="cfgForm.keepIncrCount" :min="0" :max="500" style="width: 100%" />
        </ElFormItem>
        <div class="bk-wide">
          <ElButton type="primary" :loading="busy" native-type="submit">保存自动备份策略</ElButton>
          <span v-if="bkStatus?.config?.updatedAt" class="labos-count" style="margin-left: 10px">
            上次修改：{{ bkStatus.config.updatedBy }} · {{ bkStatus.config.updatedAt }}
          </span>
        </div>
      </ElForm>

      <div class="bk-divider" />
      <div class="datahub-heading">
        <h2>网盘 / 远端备份目标</h2>
        <ElButton v-if="isAdmin" type="primary" size="small" @click="openTargetEditor()">新增目标</ElButton>
      </div>
      <p>支持 <strong>WebDAV 网盘</strong>（坚果云、群晖 NAS、Nextcloud、或经 Alist 挂载的百度/阿里/夸克网盘）以及 <strong>本地/同步盘目录</strong>（百度网盘同步盘、OneDrive、群晖 Drive、局域网共享盘）。</p>
      <ElTable :data="bkTargets" size="small" border empty-text="暂未配置网盘或同步目录">
        <ElTableColumn prop="name" label="名称" min-width="120" />
        <ElTableColumn prop="kindLabel" label="类型" width="120" />
        <ElTableColumn label="地址 / 目录" min-width="220" show-overflow-tooltip>
          <template #default="{ row }">{{ row.kind === 'webdav' ? `${row.endpointUrl}${row.remoteDir ? ' / ' + row.remoteDir : ''}` : row.remoteDir }}</template>
        </ElTableColumn>
        <ElTableColumn label="自动推送" width="80">
          <template #default="{ row }">{{ row.autoUpload ? '是' : '否' }}</template>
        </ElTableColumn>
        <ElTableColumn label="最近状态" min-width="160" show-overflow-tooltip>
          <template #default="{ row }">{{ row.lastStatus ? `${row.lastStatus}：${row.lastMessage}` : '未测试' }}</template>
        </ElTableColumn>
        <ElTableColumn v-if="isAdmin" label="操作" width="160">
          <template #default="{ row }">
            <ElButton link type="primary" @click="testTarget(row)">测试</ElButton>
            <ElButton link type="primary" @click="openTargetEditor(row)">编辑</ElButton>
            <ElButton link type="danger" @click="removeTarget(row)">删除</ElButton>
          </template>
        </ElTableColumn>
      </ElTable>
    </section>

    <!-- Tab 3: Legacy Archives (preserved intact) -->
    <section v-else-if="tab === 'legacy'" class="datahub-section">
      <h2>旧物资归档（只读）</h2>
      <p>这里保留旧 Node 备份的原始历史和附件，不代表已经入库；需要库存时请核对后另走有原因的期初或补录。</p>
      <ElButton :loading="legacyLoading" @click="loadLegacy">刷新归档</ElButton>
      <ElSelect v-model="legacyId" aria-label="选择旧物资归档" placeholder="选择归档" @change="loadLegacyTables"><ElOption v-for="a in legacyArchives" :key="a.id" :value="a.id" :label="`归档 #${a.id} · ${a.createdAt}`" /></ElSelect>
      <ElSelect v-if="legacyId" v-model="legacyTable" aria-label="选择历史表" placeholder="选择历史表" @change="legacyPage = 1; loadLegacyRows()"><ElOption v-for="t in legacyTables" :key="t.name" :value="t.name" :label="`${t.name} · ${t.count} 条`" /></ElSelect>
      <p v-if="legacyTable">共 {{ legacyTotal }} 条历史记录，仅供核对。</p>
      <article v-for="(entry, index) in visibleLegacyRows" :key="String(entry.id ?? index)" class="legacy-row"><pre>{{ JSON.stringify(entry, null, 2) }}</pre><ElButton v-if="legacyTable === 'material_requests' && entry.revision > 0" link @click="router.push({ path: `/materials/original/${entry.id}`, query: { archiveId: String(legacyId), revision: String(entry.revision) } })">查看历史原单</ElButton><ElButton v-if="legacyTable === 'material_request_revisions'" link @click="router.push({ path: `/materials/original/${entry.request_id}`, query: { archiveId: String(legacyId), revision: String(entry.revision) } })">查看此版原单</ElButton><ElButton v-if="legacyTable === 'material_attachments'" link @click="downloadLegacyFile(entry)">下载历史附件</ElButton></article>
      <ElPagination v-if="legacyTotal > 20" :current-page="legacyPage" :page-size="20" :total="legacyTotal" layout="total, prev, next" @current-change="legacyPage = $event; loadLegacyRows()" />
    </section>

    <!-- Tab 4: Recovery Notes -->
    <section v-else class="datahub-section">
      <h2>恢复与升级说明</h2>
      <dl class="datahub-recovery">
        <div><dt>全量备份</dt><dd>包含 PostgreSQL 全库导出（db.dump）及主机照片目录下全部压缩预览图与缩略图，可独立恢复整套业务与图片。</dd></div>
        <div><dt>增量备份</dt><dd>每次增量仍附带最新压缩数据库快照（确保恢复链可靠），照片仅打包自基线全量以来新增或变化的文件，大幅节省网盘与磁盘空间。恢复增量记录时系统会自动按「基线全量 → 增量链」顺序还原。</dd></div>
        <div><dt>主机目录与大小限制</dt><dd>照片存储于主机磁盘 uploads/material-images/，按 sha256 去重。单张原图上传上限 20 MB，服务端自动压缩为预览图（≤1280px）和缩略图（≤320px）。</dd></div>
        <div><dt>网盘安全提示</dt><dd>若推送至第三方 WebDAV 网盘，建议先使用网盘自带加密空间或仅推送至受控私有 NAS/Nextcloud。</dd></div>
      </dl>
    </section>

    <!-- Backup Target Editor Dialog -->
    <ElDialog v-model="targetDialog" :title="targetForm.id ? '编辑备份目标' : '新增网盘 / 同步盘目标'" width="min(560px, calc(100% - 24px))" append-to-body destroy-on-close>
      <ElForm label-position="top" size="small" @submit.prevent="submitTarget">
        <ElFormItem label="目标名称" required>
          <ElInput v-model="targetForm.name" maxlength="80" placeholder="例如：坚果云 / 群晖备份盘" />
        </ElFormItem>
        <ElFormItem label="目标类型">
          <ElSelect v-model="targetForm.kind" style="width: 100%">
            <ElOption value="webdav" label="WebDAV 网盘（坚果云 / NAS / Nextcloud / Alist）" />
            <ElOption value="local_dir" label="本地 / 同步盘目录（百度同步盘 / OneDrive / 共享盘）" />
          </ElSelect>
        </ElFormItem>
        <template v-if="targetForm.kind === 'webdav'">
          <ElFormItem label="WebDAV 地址" required>
            <ElInput v-model="targetForm.endpointUrl" placeholder="例如：https://dav.jianguoyun.com/dav/" />
          </ElFormItem>
          <ElFormItem label="远端目录（可选）">
            <ElInput v-model="targetForm.remoteDir" placeholder="例如：LabOS备份" />
          </ElFormItem>
          <ElFormItem label="账号 / 用户名">
            <ElInput v-model="targetForm.username" />
          </ElFormItem>
          <ElFormItem label="应用密码 / 访问令牌">
            <ElInput v-model="targetForm.secret" type="password" autocomplete="new-password" :disabled="targetForm.clearSecret" :placeholder="targetForm.secretHint" />
            <ElCheckbox v-if="targetForm.hasSecret" v-model="targetForm.clearSecret" style="margin-top: 4px">保存时清空已存密码</ElCheckbox>
          </ElFormItem>
        </template>
        <ElFormItem v-else label="本机 / 同步盘绝对路径" required>
          <ElInput v-model="targetForm.remoteDir" placeholder="例如：D:\SynologyDrive\LabOS备份" />
        </ElFormItem>
        <ElFormItem>
          <ElCheckbox v-model="targetForm.autoUpload">每次备份完成后自动推送</ElCheckbox>
          <ElCheckbox v-model="targetForm.enabled">启用该目标</ElCheckbox>
        </ElFormItem>
        <div style="display: flex; justify-content: flex-end; gap: 8px">
          <ElButton @click="targetDialog = false">取消</ElButton>
          <ElButton type="primary" :loading="busy" native-type="submit">保存</ElButton>
        </div>
      </ElForm>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { Download, Refresh, Upload } from '@element-plus/icons-vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { LabosError, request, requestBlob } from '@/api/labos-client'
import { downloadBlob } from '@/api/records'
import {
  deleteBackupById,
  deleteBackupTarget,
  downloadBackupBlob,
  getBackupStatus,
  listBackups,
  listBackupTargets,
  preflightBackupZip,
  pushBackupById,
  restoreBackupById,
  restoreBackupZip,
  runBackupNow,
  saveBackupConfig,
  saveBackupTarget,
  testBackupTarget,
  type BackupRecordItem,
  type BackupStatusView,
  type BackupTargetItem
} from '@/api/material-images'

const user = useUserStore(), router = useRouter()
const tab = ref('materials'), busy = ref(false), uncertain = ref(false), error = ref(''), status = ref('')
const metaLoading = ref(false), metaError = ref(''), caps = ref<Record<string, boolean>>({})
const bkStatus = ref<BackupStatusView | null>(null)
const bkRecords = ref<BackupRecordItem[]>([])
const bkTargets = ref<BackupTargetItem[]>([])
const backupNote = ref('')
const restoreFile = shallowRef<File | null>(null)
const cfgForm = ref({ autoEnabled: false, fullIntervalHours: 168, incrIntervalHours: 24, keepFullCount: 4, keepIncrCount: 14 })
const targetDialog = ref(false)
const targetForm = ref({
  id: 0,
  name: '',
  kind: 'webdav' as 'webdav' | 'local_dir',
  endpointUrl: '',
  remoteDir: '',
  username: '',
  secret: '',
  clearSecret: false,
  hasSecret: false,
  secretHint: '请输入应用密码或令牌',
  autoUpload: true,
  enabled: true
})

let alive = true, metaTicket = 0
const legacyLoading = ref(false), legacyId = ref<number | null>(null), legacyTable = ref(''), legacyPage = ref(1), legacyTotal = ref(0)
const legacyArchives = ref<Record<string, any>[]>([]), legacyTables = ref<Record<string, any>[]>([]), legacyRows = ref<Record<string, any>[]>([])
let legacyTableTicket = 0, legacyRowTicket = 0
const legacyRowsKey = ref('')
const visibleLegacyRows = computed(() => legacyRowsKey.value === `${legacyId.value}:${legacyTable.value}:${legacyPage.value}` ? legacyRows.value : [])

const can = (permission: string) => Boolean(user.info.buttons?.includes('*') || user.info.buttons?.includes(permission))
const isAdmin = computed(() => Boolean(user.info.roles?.includes('admin') || user.info.buttons?.includes('*')))
const { canLeave } = useUnsavedChanges({ dirty: () => Boolean(restoreFile.value), busy, uncertain, onBlocked: message => { error.value = message } })

function fmtBytes(n?: number | null) {
  if (n == null || n < 0) return '—'
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`
  return `${(n / 1024 / 1024 / 1024).toFixed(2)} GB`
}

function changeTab(value: unknown) {
  const next = String(value)
  if (next === tab.value || !['materials', 'schedule', 'legacy', 'recovery'].includes(next) || !canLeave()) return
  restoreFile.value = null; error.value = ''; status.value = ''; tab.value = next
  if (next === 'legacy') void loadLegacy()
  if (next === 'schedule' || next === 'materials') void refreshAll()
}

async function refreshAll() {
  const current = ++metaTicket
  metaLoading.value = true; metaError.value = ''
  try {
    const result = await request<{ capabilities: Record<string, boolean> }>('/api/materials/meta')
    if (!alive || current !== metaTicket) return
    caps.value = result.capabilities || {}
    if (caps.value.backup || isAdmin.value) {
      const [st, recs, tgts] = await Promise.all([getBackupStatus(), listBackups(), listBackupTargets()])
      if (!alive || current !== metaTicket) return
      bkStatus.value = st
      bkRecords.value = recs.items
      bkTargets.value = tgts.items
      cfgForm.value.autoEnabled = st.config.autoEnabled
      cfgForm.value.fullIntervalHours = st.config.fullIntervalHours
      cfgForm.value.incrIntervalHours = st.config.incrIntervalHours
      cfgForm.value.keepFullCount = st.config.keepFullCount
      cfgForm.value.keepIncrCount = st.config.keepIncrCount
    }
  } catch (caught) {
    if (alive && current === metaTicket) metaError.value = message(caught)
  } finally {
    if (alive && current === metaTicket) metaLoading.value = false
  }
}

async function triggerBackup(mode: 'full' | 'incremental') {
  busy.value = true; error.value = ''; status.value = ''
  try {
    const res = await runBackupNow(mode, backupNote.value.trim())
    backupNote.value = ''
    status.value = `${res.backupModeLabel}备份完成：${res.fileName}（${fmtBytes(res.fileSizeBytes)}，打包照片 ${res.imageCount} 张）`
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function downloadRecord(row: BackupRecordItem) {
  try {
    const blob = await downloadBackupBlob(row.id)
    downloadBlob(blob, row.fileName)
  } catch (e) { error.value = message(e) }
}

async function pushRecord(row: BackupRecordItem) {
  busy.value = true; error.value = ''; status.value = ''
  try {
    const res = await pushBackupById(row.id)
    const okCnt = (res.results || []).filter(x => x.ok).length
    status.value = `推送完成：成功 ${okCnt}/${(res.results || []).length} 个目标`
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function restoreRecord(row: BackupRecordItem) {
  try {
    await ElMessageBox.confirm(`确认从「${row.fileName}」（${row.backupModeLabel}）恢复数据库与主机照片？当前库数据将被覆盖。`, '确认恢复', { type: 'warning', confirmButtonText: '确认恢复', cancelButtonText: '取消' })
  } catch { return }
  busy.value = true; error.value = ''; status.value = ''
  try {
    await restoreBackupById(row.id)
    status.value = `已从「${row.fileName}」恢复数据库与照片`
    await refreshAll()
  } catch (e) {
    if (e instanceof LabosError && e.uncertain) uncertain.value = true
    error.value = message(e)
  }
  finally { busy.value = false }
}

async function removeRecord(row: BackupRecordItem) {
  try {
    await ElMessageBox.confirm(`确认删除备份包「${row.fileName}」？`, '删除备份', { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' })
  } catch { return }
  busy.value = true; error.value = ''; status.value = ''
  try {
    await deleteBackupById(row.id)
    status.value = '备份包已删除'
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

function selectZip(event: Event) {
  const input = event.target as HTMLInputElement
  const f = input.files?.[0]
  if (!f) return
  restoreFile.value = f
  error.value = ''; status.value = ''
}

async function preflightZip() {
  if (!restoreFile.value) return
  busy.value = true; error.value = ''; status.value = ''
  try {
    const res = await preflightBackupZip(restoreFile.value)
    const c = res.manifest?.counts || {}
    status.value = `预检通过：物资 ${c.materials ?? 0} 条、库存 ${c.stocks ?? 0} 批、打包照片 ${c.packedImageFiles ?? 0} 张。${(res.warnings || []).join('；')}`
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function restoreZip() {
  if (!restoreFile.value) return
  try {
    await ElMessageBox.confirm(`确认从「${restoreFile.value.name}」覆盖恢复数据库与主机照片？`, '确认恢复', { type: 'warning', confirmButtonText: '确认恢复', cancelButtonText: '取消' })
  } catch { return }
  busy.value = true; error.value = ''; status.value = ''
  try {
    await restoreBackupZip(restoreFile.value)
    restoreFile.value = null
    status.value = '压缩包恢复完成'
    await refreshAll()
  } catch (e) {
    if (e instanceof LabosError && e.uncertain) uncertain.value = true
    error.value = message(e)
  }
  finally { busy.value = false }
}

async function submitConfig() {
  busy.value = true; error.value = ''; status.value = ''
  try {
    await saveBackupConfig({ ...cfgForm.value })
    status.value = '自动备份频率与保留个数已保存并生效'
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

function openTargetEditor(row?: BackupTargetItem) {
  targetForm.value.id = row?.id || 0
  targetForm.value.name = row?.name || ''
  targetForm.value.kind = row?.kind || 'webdav'
  targetForm.value.endpointUrl = row?.endpointUrl || ''
  targetForm.value.remoteDir = row?.remoteDir || ''
  targetForm.value.username = row?.username || ''
  targetForm.value.secret = ''
  targetForm.value.clearSecret = false
  targetForm.value.hasSecret = Boolean(row?.secretConfigured)
  targetForm.value.secretHint = row?.secretConfigured ? `已保存（${row.secretMasked}），留空保持不变` : '请输入应用密码或令牌'
  targetForm.value.autoUpload = row ? row.autoUpload : true
  targetForm.value.enabled = row ? row.enabled : true
  targetDialog.value = true
}

async function submitTarget() {
  busy.value = true; error.value = ''; status.value = ''
  try {
    await saveBackupTarget({
      id: targetForm.value.id || undefined,
      name: targetForm.value.name,
      kind: targetForm.value.kind,
      endpointUrl: targetForm.value.endpointUrl,
      remoteDir: targetForm.value.remoteDir,
      username: targetForm.value.username,
      secret: targetForm.value.secret,
      clearSecret: targetForm.value.clearSecret,
      autoUpload: targetForm.value.autoUpload,
      enabled: targetForm.value.enabled
    })
    targetDialog.value = false
    status.value = '备份目标已保存'
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function testTarget(row: BackupTargetItem) {
  busy.value = true; error.value = ''; status.value = ''
  try {
    const res = await testBackupTarget(row.id)
    if (res.ok) status.value = res.message
    else error.value = res.message
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function removeTarget(row: BackupTargetItem) {
  busy.value = true; error.value = ''; status.value = ''
  try {
    await deleteBackupTarget(row.id)
    status.value = `已删除目标「${row.name}」`
    await refreshAll()
  } catch (e) { error.value = message(e) }
  finally { busy.value = false }
}

async function loadLegacy() {
  legacyLoading.value = true; error.value = ''
  try { const result = await request<{items: Record<string, any>[]}>('/api/materials/legacy-archives'); legacyArchives.value = result.items; if (result.items.length && !legacyId.value) { legacyId.value = result.items[0].id; await loadLegacyTables() } }
  catch (caught) { error.value = message(caught) } finally { legacyLoading.value = false }
}
async function loadLegacyTables() {
  const id = legacyId.value, current = ++legacyTableTicket; ++legacyRowTicket; legacyRows.value = []; legacyTotal.value = 0; legacyTables.value = []; legacyTable.value = ''
  if (!id) return
  try { const result = await request<{items: Record<string, any>[]}>(`/api/materials/legacy-archives/${id}/tables`); if (current !== legacyTableTicket || id !== legacyId.value) return; legacyTables.value = result.items; legacyTable.value = 'material_requests'; legacyPage.value = 1; await loadLegacyRows() }
  catch (caught) { if (current === legacyTableTicket) error.value = message(caught) }
}
async function loadLegacyRows() {
  const id = legacyId.value, table = legacyTable.value, page = legacyPage.value, current = ++legacyRowTicket; legacyRows.value = []; legacyTotal.value = 0
  if (!id || !table) return
  try { const result = await request<{items: Record<string, any>[]; total: number}>(`/api/materials/legacy-archives/${id}/tables/${table}?page=${page}&pageSize=20`); if (current !== legacyRowTicket || id !== legacyId.value || table !== legacyTable.value || page !== legacyPage.value) return; legacyRows.value = result.items; legacyRowsKey.value = `${id}:${table}:${page}`; legacyTotal.value = result.total }
  catch (caught) { if (current === legacyRowTicket) error.value = message(caught) }
}
async function downloadLegacyFile(file: Record<string, any>) {
  try { const blob = await requestBlob(`/api/materials/legacy-archives/${legacyId.value}/attachments/${file.id}/download`); downloadBlob(blob, String(file.name || '历史附件')) }
  catch (caught) { error.value = message(caught) }
}
function message(caught: unknown) { return caught instanceof Error ? caught.message : '操作失败，请重试。' }
refreshAll()
onBeforeUnmount(() => { alive = false; metaTicket++ })
</script>

<style scoped>
.datahub-workspace { min-width: 0; letter-spacing: 0; }
.datahub-workspace > .el-alert { margin: 8px 0; }
.datahub-section { max-width: 100%; padding: 4px 0 12px; }
.datahub-section h2 { font-size: 17px; font-weight: 600; margin: 2px 0 8px; color: var(--labos-text); }
.datahub-section h3 { font-size: 15px; font-weight: 600; margin: 0 0 6px; color: var(--labos-text); }
.datahub-section p { line-height: 1.65; margin: 0 0 8px; color: var(--labos-text-regular); overflow-wrap: anywhere; }
.datahub-heading, .datahub-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.datahub-heading { justify-content: space-between; }
.bk-stat-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; margin: 10px 0; }
.bk-stat-card {
  border: 1px solid var(--labos-border);
  border-radius: 14px;
  padding: 12px 14px;
  background: var(--labos-surface-soft);
}
.bk-stat-label { font-size: 12px; font-weight: 500; color: var(--labos-muted); }
.bk-stat-val { font-size: 18px; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--labos-text); margin: 4px 0; }
.bk-stat-sub { font-size: 12px; color: var(--labos-hint); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.bk-note-input :deep(.el-input__wrapper) { border-radius: 9999px; background: var(--labos-surface-subtle); box-shadow: 0 0 0 1px transparent inset; padding-inline: 14px; }
.bk-note-input :deep(.el-input__wrapper.is-focus) { background: #fff; box-shadow: 0 0 0 1.5px var(--labos-primary) inset; }
.bk-push-tags { display: flex; flex-wrap: wrap; gap: 4px; }
.bk-push-tags :deep(.el-tag) { max-width: 100%; height: auto; padding: 2px 8px; line-height: 1.35; white-space: normal; }
.bk-cfg-form { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0 16px; max-width: 720px; margin-top: 8px; }
.bk-wide { grid-column: 1 / -1; }
.bk-divider { border-top: 1px solid var(--labos-border-subtle); margin: 16px 0 12px; }
.datahub-restore { padding-top: 14px; margin-top: 14px; border-top: 1px solid var(--labos-border-subtle); display: flex; align-items: flex-start; flex-direction: column; gap: 8px; }
.legacy-row { border-bottom: 1px solid var(--labos-border-subtle); padding: 10px 0; }
.legacy-row pre { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 30em; overflow: auto; }
.datahub-recovery { display: grid; gap: 12px; line-height: 1.7; }
.datahub-recovery dt { font-size: 14px; font-weight: 600; color: var(--labos-text); }
.datahub-recovery dd { margin: 3px 0 0; color: var(--labos-muted); }
@media (max-width: 767px) { .bk-cfg-form { grid-template-columns: 1fr; } }
</style>
