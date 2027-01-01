<template>
  <div class="storage-cfg" :aria-busy="busy">
    <p v-if="error" class="labos-error" role="alert">{{ error }}</p>
    <p v-if="notice" class="native-status" role="status">{{ notice }}</p>

    <ElTabs v-model="activeTab">
      <!-- 1. Custom Cabinet Types -->
      <ElTabPane name="cabinetTypes" label="自定义柜型">
        <div class="cfg-bar">
          <span class="labos-count">所有柜型均由实验室自定义，系统不预置固定柜型数据。</span>
          <ElButton v-if="canManage" type="primary" size="small" @click="openCabinetTypeEditor()">新建柜型</ElButton>
        </div>
        <ElTable :data="cabinetTypes" size="small" max-height="360" empty-text="暂无自定义柜型，点击右上角新建">
          <ElTableColumn prop="name" label="柜型名称" min-width="140">
            <template #default="{ row }">
              <span class="ct-dot" :style="{ background: row.color }" />
              <strong>{{ row.name }}</strong>
              <ElTag v-if="!row.active" size="small" type="info" style="margin-left: 6px">已停用</ElTag>
            </template>
          </ElTableColumn>
          <ElTableColumn label="默认物态" width="90">
            <template #default="{ row }">{{ row.defaultStateLabel || labelOf(options.physicalStates, row.defaultState) }}</template>
          </ElTableColumn>
          <ElTableColumn label="属性" min-width="140">
            <template #default="{ row }">
              <ElTag v-if="row.isRestricted" size="small" type="danger" style="margin-right: 4px">专柜/双锁</ElTag>
              <ElTag v-if="row.isQuarantine" size="small" type="warning" style="margin-right: 4px">隔离暂存</ElTag>
              <span v-if="row.tempMinC != null || row.tempMaxC != null" class="labos-count">
                {{ row.tempMinC ?? '' }}~{{ row.tempMaxC ?? '' }}℃
              </span>
            </template>
          </ElTableColumn>
          <ElTableColumn label="层模板" width="80">
            <template #default="{ row }">{{ (row.shelfTemplates || []).length }} 层</template>
          </ElTableColumn>
          <ElTableColumn label="操作" width="160">
            <template #default="{ row }">
              <ElButton v-if="canManage && row.active" link type="primary" @click="emit('use-template', row)">建柜</ElButton>
              <ElButton v-if="canManage" link type="primary" @click="openCabinetTypeEditor(row)">编辑</ElButton>
              <ElButton v-if="canManage && row.active" link type="danger" @click="disableCabinetType(row)">停用</ElButton>
            </template>
          </ElTableColumn>
        </ElTable>
      </ElTabPane>

      <!-- 2. Hazard Incompatibility Matrix -->
      <ElTabPane name="incompat" label="混放冲突规则">
        <div class="cfg-bar">
          <span class="labos-count">配置禁混标签对；推荐和手选库位时会自动校验层内实际在库试剂。</span>
        </div>
        <ElForm v-if="canManage" inline size="small" class="cfg-inline-form" @submit.prevent="saveIncompat">
          <ElFormItem label="标签A">
            <ElSelect v-model="incompatForm.hazardA" filterable style="width: 145px">
              <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="标签B">
            <ElSelect v-model="incompatForm.hazardB" filterable style="width: 145px">
              <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="级别">
            <ElSelect v-model="incompatForm.severity" style="width: 110px">
              <ElOption value="warn" label="黄色提醒" />
              <ElOption value="block" label="推荐剔除" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="原因">
            <ElInput v-model="incompatForm.reason" placeholder="例如：酸碱禁混" style="width: 180px" />
          </ElFormItem>
          <ElButton type="primary" native-type="submit" :loading="busy">添加/更新</ElButton>
        </ElForm>
        <ElTable :data="incompats" size="small" max-height="320" empty-text="暂未配置混放冲突规则">
          <ElTableColumn label="标签组合" min-width="200">
            <template #default="{ row }">{{ row.hazardALabel }} × {{ row.hazardBLabel }}</template>
          </ElTableColumn>
          <ElTableColumn label="级别" width="100">
            <template #default="{ row }">
              <ElTag size="small" :type="row.severity === 'block' ? 'danger' : 'warning'">
                {{ row.severityLabel || (row.severity === 'block' ? '推荐剔除' : '黄色提醒') }}
              </ElTag>
            </template>
          </ElTableColumn>
          <ElTableColumn prop="reason" label="说明" min-width="180" />
          <ElTableColumn v-if="canManage" label="操作" width="76">
            <template #default="{ row }">
              <ElButton link type="danger" @click="removeIncompat(row)">删除</ElButton>
            </template>
          </ElTableColumn>
        </ElTable>
      </ElTabPane>

      <!-- 3. Chemical Profile Dict -->
      <ElTabPane name="dict" label="化学属性字典">
        <div class="cfg-bar">
          <div style="display: flex; gap: 8px; flex-wrap: wrap; align-items: center">
            <ElInput v-model="dictQuery" size="small" clearable placeholder="搜索 CAS 号 / 名称 / 别名" style="width: 220px" @keyup.enter="loadDict(1)" />
            <ElButton size="small" @click="loadDict(1)">查询</ElButton>
          </div>
          <div v-if="canManage" style="display: flex; gap: 8px; flex-wrap: wrap">
            <ElButton size="small" @click="downloadTemplate">下载中文模板</ElButton>
            <ElUpload :show-file-list="false" accept=".xlsx,.xls" :http-request="uploadDict">
              <ElButton size="small">导入 Excel</ElButton>
            </ElUpload>
            <ElButton type="primary" size="small" @click="openDictEditor()">新增条目</ElButton>
          </div>
        </div>
        <ElTable :data="dictRows" size="small" max-height="320" empty-text="暂无字典条目，可下载中文模板填写导入或手动新增">
          <ElTableColumn prop="casNumber" label="CAS 号" width="108" />
          <ElTableColumn prop="canonicalName" label="名称" min-width="140" />
          <ElTableColumn label="物态" width="60">
            <template #default="{ row }">{{ row.physicalStateLabel || stateFallback(row.physicalState) }}</template>
          </ElTableColumn>
          <ElTableColumn label="危险 / 管控" min-width="175">
            <template #default="{ row }">
              <ElTag v-for="t in row.controlledTagLabels || []" :key="'c-' + t.code" size="small" type="danger" style="margin: 1px 3px 1px 0">
                {{ t.label }}
              </ElTag>
              <ElTag v-for="t in row.hazardTagLabels || []" :key="'h-' + t.code" size="small" type="warning" style="margin: 1px 3px 1px 0">
                {{ t.label }}
              </ElTag>
              <span v-if="!(row.controlledTagLabels?.length || row.hazardTagLabels?.length)" class="labos-count">—</span>
            </template>
          </ElTableColumn>
          <ElTableColumn label="存储条件" min-width="150">
            <template #default="{ row }">
              <ElTag v-for="t in row.storageFlagLabels || []" :key="'s-' + t.code" size="small" type="info" style="margin: 1px 3px 1px 0">
                {{ t.label }}
              </ElTag>
              <span v-if="!row.storageFlagLabels?.length" class="labos-count">—</span>
            </template>
          </ElTableColumn>
          <ElTableColumn label="来源" width="84">
            <template #default="{ row }">{{ row.sourceLabel || sourceFallback(row.source) }}</template>
          </ElTableColumn>
          <ElTableColumn v-if="canManage" label="操作" width="96">
            <template #default="{ row }">
              <ElButton link type="primary" @click="openDictEditor(row)">编辑</ElButton>
              <ElButton link type="danger" @click="removeDict(row)">停用</ElButton>
            </template>
          </ElTableColumn>
        </ElTable>
        <ElPagination
          v-if="dictTotal > 20"
          small
          layout="prev, pager, next"
          :total="dictTotal"
          :page-size="20"
          :current-page="dictPage"
          @current-change="loadDict"
        />
      </ElTabPane>

      <!-- 4. Dual-Mode AI Model Config (Admin only) -->
      <ElTabPane v-if="isAdmin" name="ai" label="AI 辅助模型">
        <p class="labos-count" style="margin-bottom: 10px">
          默认关闭。仅当验收员主动点击「AI 识别」时提取未知试剂结构化属性；实际柜位与混放校验始终由本地规则完成，不向模型发送房间/柜名/价格数据。
        </p>
        <ElForm label-position="top" size="small" @submit.prevent="saveAi">
          <ElFormItem label="启用 AI 辅助识别（OpenAI 兼容协议，支持局域网 Ollama/vLLM 与外网 API）">
            <ElSwitch v-model="aiForm.enabled" />
          </ElFormItem>
          <div class="cfg-grid">
            <ElFormItem label="主模型名称标签">
              <ElInput v-model="aiForm.primaryLabel" placeholder="局域网模型" />
            </ElFormItem>
            <ElFormItem label="超时时间（毫秒，启用备用建议 ≤ 7000）">
              <ElInputNumber v-model="aiForm.timeoutMs" :min="1000" :max="30000" :step="1000" style="width: 100%" />
            </ElFormItem>
            <ElFormItem label="主模型接口地址" class="cfg-wide">
              <ElInput v-model="aiForm.primaryBaseUrl" placeholder="例如：http://192.168.1.50:11434/v1 或 https://api.example.com/v1" />
            </ElFormItem>
            <ElFormItem label="主模型标识名称">
              <ElInput v-model="aiForm.primaryModel" placeholder="例如：qwen2.5:7b" />
            </ElFormItem>
            <ElFormItem label="主模型访问密钥（局域网可留空）">
              <ElInput
                v-model="aiForm.primaryApiKey"
                type="password"
                autocomplete="new-password"
                :disabled="aiForm.clearPrimaryKey"
                :placeholder="primaryKeyPlaceholder"
              />
              <ElCheckbox
                v-if="aiView?.primaryApiKeyConfigured"
                v-model="aiForm.clearPrimaryKey"
                style="margin-top: 4px"
                @change="onToggleClearKey('primary')"
              >
                保存时清空已保存的主模型密钥
              </ElCheckbox>
            </ElFormItem>
            <ElFormItem class="cfg-wide">
              <ElCheckbox v-model="aiForm.fallbackEnabled">启用备用模型（主模型超时或失败时自动回落，例如外网接口）</ElCheckbox>
            </ElFormItem>
            <div v-if="aiForm.fallbackEnabled" class="cfg-wide cfg-grid">
              <ElFormItem label="备用模型标签">
                <ElInput v-model="aiForm.fallbackLabel" placeholder="外网备用模型" />
              </ElFormItem>
              <ElFormItem label="备用模型标识名称">
                <ElInput v-model="aiForm.fallbackModel" placeholder="例如：qwen-plus / gpt-4o-mini" />
              </ElFormItem>
              <ElFormItem label="备用模型接口地址" class="cfg-wide">
                <ElInput v-model="aiForm.fallbackBaseUrl" placeholder="https://..." />
              </ElFormItem>
              <ElFormItem label="备用模型访问密钥" class="cfg-wide">
                <ElInput
                  v-model="aiForm.fallbackApiKey"
                  type="password"
                  autocomplete="new-password"
                  :disabled="aiForm.clearFallbackKey"
                  :placeholder="fallbackKeyPlaceholder"
                />
                <ElCheckbox
                  v-if="aiView?.fallbackApiKeyConfigured"
                  v-model="aiForm.clearFallbackKey"
                  style="margin-top: 4px"
                  @change="onToggleClearKey('fallback')"
                >
                  保存时清空已保存的备用模型密钥
                </ElCheckbox>
              </ElFormItem>
            </div>
          </div>
          <div style="display: flex; gap: 8px; flex-wrap: wrap; margin-top: 6px">
            <ElButton :loading="testingAi" @click="testAi('primary')">测试主模型</ElButton>
            <ElButton v-if="aiForm.fallbackEnabled" :loading="testingAi" @click="testAi('fallback')">测试备用模型</ElButton>
            <ElButton type="primary" :loading="busy" native-type="submit">保存 AI 配置</ElButton>
          </div>
        </ElForm>
      </ElTabPane>
    </ElTabs>

    <!-- Custom Cabinet Type Editor -->
    <ElDialog v-model="ctDialog" :title="ctForm.id ? '编辑自定义柜型' : '新建自定义柜型'" width="min(760px, calc(100% - 24px))" append-to-body destroy-on-close>
      <p v-if="ctError" class="labos-error" role="alert" style="margin-bottom: 8px">{{ ctError }}</p>
      <ElForm label-position="top" size="small" @submit.prevent="saveCabinetType">
        <div class="cfg-grid">
          <ElFormItem label="柜型名称" required>
            <ElInput v-model="ctForm.name" maxlength="80" placeholder="例如：常规5层液体柜 / 易制爆双锁柜" />
          </ElFormItem>
          <ElFormItem label="默认物态">
            <ElSelect v-model="ctForm.defaultState">
              <ElOption v-for="o in options.physicalStates" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="温度范围（℃，可选）">
            <div style="display: flex; gap: 6px">
              <ElInput v-model="ctForm.tempMinC" placeholder="下限" />
              <ElInput v-model="ctForm.tempMaxC" placeholder="上限" />
            </div>
          </ElFormItem>
          <ElFormItem label="标识色">
            <ElColorPicker v-model="ctForm.color" />
          </ElFormItem>
          <ElFormItem label="柜级特性" class="cfg-wide">
            <ElCheckbox v-model="ctForm.isRestricted">管控专柜 / 双人双锁</ElCheckbox>
            <ElCheckbox v-model="ctForm.isQuarantine">隔离暂存柜（未知试剂兜底）</ElCheckbox>
          </ElFormItem>
          <ElFormItem label="备注" class="cfg-wide">
            <ElInput v-model="ctForm.remark" maxlength="300" />
          </ElFormItem>
        </div>
        <div class="cfg-bar" style="margin-top: 4px">
          <strong>默认层级规则模板（{{ ctForm.shelfTemplates.length }} 层）</strong>
          <ElButton size="small" @click="addShelfTemplate">添加一层</ElButton>
        </div>
        <div v-for="(st, idx) in ctForm.shelfTemplates" :key="idx" class="shelf-tpl-row">
          <ElInput v-model="st.name" size="small" placeholder="层名" style="width: 92px" />
          <ElSelect v-model="st.physicalState" size="small" style="width: 78px">
            <ElOption v-for="o in options.physicalStates" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
          <ElSelect v-model="st.allowedHazards" size="small" multiple collapse-tags placeholder="允许标签" style="width: 145px">
            <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
          <ElSelect v-model="st.forbiddenHazards" size="small" multiple collapse-tags placeholder="禁放标签" style="width: 145px">
            <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
          <ElSelect v-model="st.specialFlags" size="small" multiple collapse-tags placeholder="存储条件" style="width: 135px">
            <ElOption v-for="o in options.storageFlags" :key="o.code" :value="o.code" :label="o.label" />
          </ElSelect>
          <ElInput v-model="st.capacityLimit" size="small" placeholder="容量" style="width: 62px" />
          <ElButton size="small" link type="danger" @click="ctForm.shelfTemplates.splice(idx, 1)">移除</ElButton>
        </div>
        <div style="display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px">
          <ElButton @click="ctDialog = false">取消</ElButton>
          <ElButton type="primary" :loading="busy" native-type="submit">保存柜型</ElButton>
        </div>
      </ElForm>
    </ElDialog>

    <!-- Chemical Dict Editor -->
    <ElDialog v-model="dictDialog" :title="dictForm.id ? '编辑化学属性条目' : '新增化学属性条目'" width="min(620px, calc(100% - 24px))" append-to-body destroy-on-close>
      <p v-if="dictError" class="labos-error" role="alert" style="margin-bottom: 8px">{{ dictError }}</p>
      <ElForm label-position="top" size="small" @submit.prevent="saveDict">
        <div class="cfg-grid">
          <ElFormItem label="试剂标准名称" required>
            <ElInput v-model="dictForm.canonicalName" maxlength="120" />
          </ElFormItem>
          <ElFormItem label="CAS 号（可选）">
            <ElInput v-model="dictForm.casNumber" maxlength="32" />
          </ElFormItem>
          <ElFormItem label="别名（逗号分隔）" class="cfg-wide">
            <ElInput v-model="dictForm.aliasesText" placeholder="例如：甘油, Glycerol" />
          </ElFormItem>
          <ElFormItem label="常温物态">
            <ElSelect v-model="dictForm.physicalState">
              <ElOption value="liquid" label="液体" />
              <ElOption value="solid" label="固体" />
              <ElOption value="gas" label="气体" />
              <ElOption value="unknown" label="未知" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="管控类别">
            <ElSelect v-model="dictForm.controlledTags" multiple clearable>
              <ElOption v-for="o in options.controlledTags" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="危险 / 用途标签" class="cfg-wide">
            <ElSelect v-model="dictForm.hazardTags" multiple clearable filterable>
              <ElOption v-for="o in options.hazardTags" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="存储条件标签" class="cfg-wide">
            <ElSelect v-model="dictForm.storageFlags" multiple clearable filterable>
              <ElOption v-for="o in options.storageFlags" :key="o.code" :value="o.code" :label="o.label" />
            </ElSelect>
          </ElFormItem>
          <ElFormItem label="备注" class="cfg-wide">
            <ElInput v-model="dictForm.remark" maxlength="300" />
          </ElFormItem>
        </div>
        <div style="display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px">
          <ElButton @click="dictDialog = false">取消</ElButton>
          <ElButton type="primary" :loading="busy" native-type="submit">保存</ElButton>
        </div>
      </ElForm>
    </ElDialog>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import type { UploadRequestOptions } from 'element-plus'
import {
  createCabinetType,
  createChemicalDict,
  deleteCabinetType,
  deleteChemicalDict,
  deleteIncompatibility,
  downloadChemicalDictTemplate,
  getAiConfig,
  getStorageOptions,
  importChemicalDictFile,
  listCabinetTypes,
  listChemicalDict,
  listIncompatibilities,
  saveAiConfig,
  testAiConfig,
  updateCabinetType,
  updateChemicalDict,
  upsertIncompatibility,
  type AiConfigView,
  type CabinetType,
  type ChemicalDictEntry,
  type CodeLabel,
  type IncompatibilityRule,
  type ShelfTemplate,
  type StorageOptions
} from '@/api/storage-recommend'

const props = defineProps<{
  canManage: boolean
  isAdmin: boolean
}>()

const emit = defineEmits<{
  'use-template': [cabinetType: CabinetType]
  changed: []
}>()

const activeTab = ref('cabinetTypes')
const busy = ref(false)
const testingAi = ref(false)
const error = ref('')
const ctError = ref('')
const dictError = ref('')
const notice = ref('')

function parseOptionalNum(raw: string, label: string, integer = false): number | null {
  const t = raw.trim()
  if (!t) return null
  const n = Number(t)
  if (!Number.isFinite(n) || (integer && !Number.isInteger(n))) {
    throw new Error(`${label}须为有效的${integer ? '整数' : '数字'}`)
  }
  return n
}

const options = ref<StorageOptions>({
  physicalStates: [],
  nodeKinds: [],
  hazardTags: [],
  controlledTags: [],
  storageFlags: []
})
const cabinetTypes = ref<CabinetType[]>([])
const incompats = ref<IncompatibilityRule[]>([])
const dictRows = ref<ChemicalDictEntry[]>([])
const dictTotal = ref(0)
const dictPage = ref(1)
const dictQuery = ref('')

const aiView = ref<AiConfigView | null>(null)
const primaryKeyPlaceholder = computed(() =>
  aiView.value?.primaryApiKeyConfigured ? `已配置（${aiView.value.primaryApiKeyMasked}），留空保持不变` : '可留空'
)
const fallbackKeyPlaceholder = computed(() =>
  aiView.value?.fallbackApiKeyConfigured ? `已配置（${aiView.value.fallbackApiKeyMasked}），留空保持不变` : '请输入访问密钥'
)
const aiForm = ref({
  enabled: false,
  primaryLabel: '局域网模型',
  primaryBaseUrl: '',
  primaryModel: '',
  primaryApiKey: '',
  clearPrimaryKey: false,
  fallbackEnabled: false,
  fallbackLabel: '外网备用模型',
  fallbackBaseUrl: '',
  fallbackModel: '',
  fallbackApiKey: '',
  clearFallbackKey: false,
  timeoutMs: 8000
})

const incompatForm = reactive({
  hazardA: 'corrosive_acid',
  hazardB: 'corrosive_base',
  severity: 'warn' as 'warn' | 'block',
  reason: ''
})

const ctDialog = ref(false)
const ctForm = ref({
  id: 0,
  name: '',
  defaultState: 'any',
  isRestricted: false,
  isQuarantine: false,
  tempMinC: '',
  tempMaxC: '',
  color: '#409EFF',
  remark: '',
  shelfTemplates: [] as (Omit<ShelfTemplate, 'capacityLimit'> & { capacityLimit: string })[]
})

const dictDialog = ref(false)
const dictForm = ref({
  id: 0,
  canonicalName: '',
  casNumber: '',
  aliasesText: '',
  physicalState: 'unknown',
  hazardTags: [] as string[],
  controlledTags: [] as string[],
  storageFlags: [] as string[],
  remark: ''
})

const STATE_LABELS: Record<string, string> = { liquid: '液体', solid: '固体', gas: '气体', any: '不限', unknown: '未知' }
const SOURCE_LABELS: Record<string, string> = {
  manual: '手动录入',
  import: 'Excel导入',
  dict: '本地字典',
  chemical_dict: '本地字典',
  ai_confirmed: 'AI确认',
  ai_assisted: 'AI辅助'
}

function stateFallback(code: string) {
  return STATE_LABELS[code] || code
}

function sourceFallback(code: string) {
  return SOURCE_LABELS[code] || code
}

function labelOf(list: CodeLabel[], code: string) {
  return list.find(x => x.code === code)?.label || STATE_LABELS[code] || code
}

async function loadAll() {
  busy.value = true
  error.value = ''
  try {
    const [opts, cts, inc] = await Promise.all([
      getStorageOptions(),
      listCabinetTypes('all'),
      listIncompatibilities()
    ])
    options.value = opts
    cabinetTypes.value = cts.items
    incompats.value = inc.items
    await loadDict(1)
    if (props.isAdmin) {
      const cfg = await getAiConfig()
      aiView.value = cfg
      aiForm.value.enabled = cfg.enabled
      aiForm.value.primaryLabel = cfg.primaryLabel || '局域网模型'
      aiForm.value.primaryBaseUrl = cfg.primaryBaseUrl || ''
      aiForm.value.primaryModel = cfg.primaryModel || ''
      aiForm.value.primaryApiKey = ''
      aiForm.value.clearPrimaryKey = false
      aiForm.value.fallbackEnabled = cfg.fallbackEnabled
      aiForm.value.fallbackLabel = cfg.fallbackLabel || '外网备用模型'
      aiForm.value.fallbackBaseUrl = cfg.fallbackBaseUrl || ''
      aiForm.value.fallbackModel = cfg.fallbackModel || ''
      aiForm.value.fallbackApiKey = ''
      aiForm.value.clearFallbackKey = false
      aiForm.value.timeoutMs = cfg.timeoutMs || 8000
    }
  } catch (e) {
    error.value = e instanceof Error ? e.message : '加载配置失败'
  } finally {
    busy.value = false
  }
}

async function loadDict(page = 1) {
  dictPage.value = page
  const res = await listChemicalDict(dictQuery.value.trim(), page, 20)
  dictRows.value = res.items
  dictTotal.value = res.total
}

function openCabinetTypeEditor(row?: CabinetType) {
  ctError.value = ''
  ctForm.value.id = row?.id || 0
  ctForm.value.name = row?.name || ''
  ctForm.value.defaultState = row?.defaultState || 'any'
  ctForm.value.isRestricted = Boolean(row?.isRestricted)
  ctForm.value.isQuarantine = Boolean(row?.isQuarantine)
  ctForm.value.tempMinC = row?.tempMinC == null ? '' : String(row.tempMinC)
  ctForm.value.tempMaxC = row?.tempMaxC == null ? '' : String(row.tempMaxC)
  ctForm.value.color = row?.color || '#409EFF'
  ctForm.value.remark = row?.remark || ''
  ctForm.value.shelfTemplates = (row?.shelfTemplates || []).map(st => ({
    ...st,
    allowedHazards: [...(st.allowedHazards || [])],
    forbiddenHazards: [...(st.forbiddenHazards || [])],
    specialFlags: [...(st.specialFlags || [])],
    capacityLimit: st.capacityLimit == null ? '' : String(st.capacityLimit)
  }))
  ctDialog.value = true
}

function addShelfTemplate() {
  ctForm.value.shelfTemplates.push({
    name: `第${ctForm.value.shelfTemplates.length + 1}层`,
    physicalState: ctForm.value.defaultState,
    allowedHazards: [],
    forbiddenHazards: [],
    specialFlags: [],
    minWeightG: null,
    maxWeightG: null,
    capacityLimit: '',
    isRestricted: ctForm.value.isRestricted,
    isQuarantine: ctForm.value.isQuarantine,
    priority: 100,
    note: ''
  })
}

async function saveCabinetType() {
  busy.value = true
  ctError.value = ''
  error.value = ''
  try {
    const tempMinC = parseOptionalNum(ctForm.value.tempMinC, '温度下限')
    const tempMaxC = parseOptionalNum(ctForm.value.tempMaxC, '温度上限')
    const shelfTemplates = ctForm.value.shelfTemplates.map((st, idx) => {
      const cap = parseOptionalNum(st.capacityLimit, `第 ${idx + 1} 层容量`, true)
      if (cap != null && (cap < 1 || cap > 10000)) throw new Error(`第 ${idx + 1} 层容量须在 1~10000 之间`)
      return { ...st, capacityLimit: cap }
    })
    const payload = {
      name: ctForm.value.name,
      defaultState: ctForm.value.defaultState,
      isRestricted: ctForm.value.isRestricted,
      isQuarantine: ctForm.value.isQuarantine,
      tempMinC,
      tempMaxC,
      color: ctForm.value.color,
      remark: ctForm.value.remark,
      shelfTemplates
    }
    if (ctForm.value.id) await updateCabinetType(ctForm.value.id, payload)
    else await createCabinetType(payload)
    ctDialog.value = false
    notice.value = '自定义柜型已保存'
    const res = await listCabinetTypes('all')
    cabinetTypes.value = res.items
    emit('changed')
  } catch (e) {
    ctError.value = e instanceof Error ? e.message : '保存柜型失败'
  } finally {
    busy.value = false
  }
}

async function disableCabinetType(row: CabinetType) {
  busy.value = true
  error.value = ''
  try {
    await deleteCabinetType(row.id)
    const res = await listCabinetTypes('all')
    cabinetTypes.value = res.items
    notice.value = `已停用柜型「${row.name}」`
    emit('changed')
  } catch (e) {
    error.value = e instanceof Error ? e.message : '停用失败'
  } finally {
    busy.value = false
  }
}

async function saveIncompat() {
  busy.value = true
  error.value = ''
  try {
    await upsertIncompatibility({ ...incompatForm })
    incompatForm.reason = ''
    incompats.value = (await listIncompatibilities()).items
    notice.value = '混放冲突规则已更新'
  } catch (e) {
    error.value = e instanceof Error ? e.message : '保存失败'
  } finally {
    busy.value = false
  }
}

async function removeIncompat(row: IncompatibilityRule) {
  busy.value = true
  error.value = ''
  try {
    await deleteIncompatibility(row.id)
    incompats.value = (await listIncompatibilities()).items
  } catch (e) {
    error.value = e instanceof Error ? e.message : '删除失败'
  } finally {
    busy.value = false
  }
}

function openDictEditor(row?: ChemicalDictEntry) {
  dictError.value = ''
  dictForm.value.id = row?.id || 0
  dictForm.value.canonicalName = row?.canonicalName || ''
  dictForm.value.casNumber = row?.casNumber || ''
  dictForm.value.aliasesText = (row?.aliases || []).join(', ')
  dictForm.value.physicalState = row?.physicalState || 'unknown'
  dictForm.value.hazardTags = [...(row?.hazardTags || [])]
  dictForm.value.controlledTags = [...(row?.controlledTags || [])]
  dictForm.value.storageFlags = [...(row?.storageFlags || [])]
  dictForm.value.remark = row?.remark || ''
  dictDialog.value = true
}

async function saveDict() {
  busy.value = true
  dictError.value = ''
  error.value = ''
  try {
    const payload = {
      canonicalName: dictForm.value.canonicalName,
      casNumber: dictForm.value.casNumber,
      aliases: dictForm.value.aliasesText
        .split(/[,，;；]/)
        .map(s => s.trim())
        .filter(Boolean),
      physicalState: dictForm.value.physicalState,
      hazardTags: dictForm.value.hazardTags,
      controlledTags: dictForm.value.controlledTags,
      storageFlags: dictForm.value.storageFlags,
      remark: dictForm.value.remark
    }
    if (dictForm.value.id) await updateChemicalDict(dictForm.value.id, payload)
    else await createChemicalDict(payload)
    dictDialog.value = false
    await loadDict(dictPage.value)
    notice.value = '化学属性条目已保存'
  } catch (e) {
    dictError.value = e instanceof Error ? e.message : '保存失败'
  } finally {
    busy.value = false
  }
}

async function removeDict(row: ChemicalDictEntry) {
  busy.value = true
  error.value = ''
  try {
    await deleteChemicalDict(row.id)
    await loadDict(dictPage.value)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '停用失败'
  } finally {
    busy.value = false
  }
}

async function downloadTemplate() {
  error.value = ''
  try {
    await downloadChemicalDictTemplate()
  } catch (e) {
    error.value = e instanceof Error ? e.message : '模板下载失败'
  }
}

async function uploadDict(opts: UploadRequestOptions) {
  busy.value = true
  error.value = ''
  try {
    const res = await importChemicalDictFile(opts.file)
    notice.value = `导入完成：成功 ${res.imported} 条，跳过 ${res.skipped} 条`
    await loadDict(1)
  } catch (e) {
    error.value = e instanceof Error ? e.message : '导入失败'
  } finally {
    busy.value = false
  }
}

function onToggleClearKey(target: 'primary' | 'fallback') {
  if (target === 'primary' && aiForm.value.clearPrimaryKey) aiForm.value.primaryApiKey = ''
  if (target === 'fallback' && aiForm.value.clearFallbackKey) aiForm.value.fallbackApiKey = ''
}

async function saveAi() {
  busy.value = true
  error.value = ''
  notice.value = ''
  try {
    const view = await saveAiConfig({ ...aiForm.value })
    aiView.value = view
    aiForm.value.primaryApiKey = ''
    aiForm.value.clearPrimaryKey = false
    aiForm.value.fallbackApiKey = ''
    aiForm.value.clearFallbackKey = false
    notice.value = 'AI 辅助识别配置已保存并生效'
    emit('changed')
  } catch (e) {
    error.value = e instanceof Error ? e.message : '保存 AI 配置失败'
  } finally {
    busy.value = false
  }
}

async function testAi(target: 'primary' | 'fallback') {
  testingAi.value = true
  error.value = ''
  notice.value = ''
  try {
    const res = await testAiConfig({
      target,
      baseUrl: target === 'fallback' ? aiForm.value.fallbackBaseUrl : aiForm.value.primaryBaseUrl,
      model: target === 'fallback' ? aiForm.value.fallbackModel : aiForm.value.primaryModel,
      apiKey: target === 'fallback' ? aiForm.value.fallbackApiKey : aiForm.value.primaryApiKey,
      timeoutMs: aiForm.value.timeoutMs
    })
    if (res.reachable) notice.value = res.message
    else error.value = res.message
  } catch (e) {
    error.value = e instanceof Error ? e.message : '测试失败'
  } finally {
    testingAi.value = false
  }
}

onMounted(() => void loadAll())
</script>

<style scoped>
.cfg-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  flex-wrap: wrap;
}
.cfg-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 14px;
}
.cfg-wide {
  grid-column: 1 / -1;
}
.cfg-inline-form {
  margin-bottom: 8px;
}
.ct-dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  margin-right: 6px;
}
.shelf-tpl-row {
  display: flex;
  gap: 6px;
  align-items: center;
  flex-wrap: wrap;
  margin-bottom: 6px;
}
</style>
