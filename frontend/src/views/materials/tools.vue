<template>
  <section class="labos-workspace native-material-tools" :aria-busy="loading">
    <ElTabs :model-value="mode" @tab-change="changeMode">
      <ElTabPane
        v-for="item in tabs"
        :key="item.key"
        :name="item.key"
        :label="item.label"
      />
    </ElTabs>
    <p v-if="notice" role="status">{{ notice }}</p>
    <div v-if="error" class="labos-error-state" role="alert">
      <p class="native-pre">{{ error }}</p>
    </div>
    <div v-if="uncertain" class="labos-error-state" role="alert">
      <p>操作结果待确认。当前输入已保留，请先查询最新状态，不要重新提交。</p>
      <ElButton :icon="Refresh" :disabled="busy" @click="load"
        >读取最新状态</ElButton
      >
      <ElButton
        v-if="pending?.idempotent"
        :icon="RefreshRight"
        :loading="busy"
        @click="retry"
        >原请求重试</ElButton
      >
      <ElButton v-if="checkedUnknown" :disabled="busy" @click="acknowledge"
        >确认已人工核对</ElButton
      >
    </div>
    <ElForm
      v-if="mode !== 'scan' && mode !== 'labels' && !document"
      class="native-tools-query"
      inline
      @submit.prevent="search"
    >
      <ElFormItem label="搜索"
        ><ElInput v-model="query" clearable maxlength="200"
      /></ElFormItem>
      <ElFormItem v-if="mode === 'units'" label="状态"
        ><ElSelect v-model="status" clearable
          ><ElOption label="在库" value="in_stock" /><ElOption
            label="已发放"
            value="issued" /><ElOption label="已作废" value="void" /></ElSelect
      ></ElFormItem>
      <ElButton :icon="Search" native-type="submit" :disabled="loading"
        >查询</ElButton
      >
    </ElForm>
    <div class="labos-list-toolbar">
      <span class="labos-count">{{
        document
          ? document.no + " · v" + document.version
          : "共 " + total + " 条"
      }}</span>
      <div class="labos-list-actions native-tools-actions">
        <ElButton
          v-if="canCreate"
          type="primary"
          :icon="Plus"
          :disabled="blocked"
          @click="create"
          >{{
            mode === "openings"
              ? meta?.openingClosed
                ? "新建补录单"
                : "新建期初单"
              : "新增"
          }}</ElButton
        >
        <template v-if="mode === 'catalog'">
          <ElButton
            v-if="cap('manageCatalog')"
            :icon="Upload"
            :disabled="blocked"
            @click="openImport(false)"
            >导入</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="download('/catalog/template', '物资信息模板.xlsx')"
            >模板</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="
              download(
                '/catalog/export.xlsx?' +
                  queryString({ q: query, active: 'all' }),
                '物资信息.xlsx',
              )
            "
            >导出</ElButton
          >
        </template>
        <template v-if="mode === 'openings' && !document">
          <ElButton
            v-if="cap('initialize') && !meta?.openingClosed"
            :icon="Lock"
            :disabled="blocked"
            @click="openForm('closeOpening', {}, '永久关闭期初')"
            >关闭期初</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="download('/openings/template.xlsx', '期初补录模板.xlsx')"
            >模板</ElButton
          >
          <ElButton
            :icon="Clock"
            @click="navigate('movements', { type: 'opening' })"
            >历史期初流水</ElButton
          >
        </template>
        <template v-if="mode === 'openings' && document">
          <ElButton
            :icon="ArrowLeft"
            :disabled="blocked"
            @click="navigate('openings')"
            >返回单据</ElButton
          >
          <ElButton
            v-if="documentWritable"
            :icon="Edit"
            :disabled="blocked"
            @click="openForm('openingHeader', document, '单据表头')"
            >表头</ElButton
          >
          <ElButton
            v-if="documentWritable"
            :icon="Plus"
            :disabled="blocked"
            @click="openingItem()"
            >添加明细</ElButton
          >
          <ElButton
            v-if="documentWritable && cap('viewAmount')"
            :icon="Upload"
            :disabled="blocked"
            @click="openImport(true)"
            >导入明细</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="
              download(
                '/openings/' + document.id + '/export.xlsx',
                document.no + '.xlsx',
              )
            "
            >导出</ElButton
          >
          <ElButton
            v-if="documentWritable"
            type="primary"
            :icon="Check"
            :disabled="blocked || !document.items?.length"
            @click="postDocument"
            >整单入库</ElButton
          >
          <ElButton
            v-if="document.canDelete"
            type="danger"
            plain
            :icon="Delete"
            :disabled="blocked"
            @click="openForm('openingDelete', document, '删除草稿单据')"
            >删除草稿</ElButton
          >
          <ElButton
            v-if="document.status === 'posted' && document.unitCount"
            :icon="PriceTag"
            @click="navigate('units', { openingId: document.id })"
            >单件与标签</ElButton
          >
        </template>
        <ElButton
          v-if="mode === 'units'"
          :icon="Printer"
          :disabled="!selection.length"
          @click="labels(selection)"
          >选中标签</ElButton
        >
        <ElButton
          v-if="mode === 'units'"
          :icon="Printer"
          :disabled="!total || total > 1000 || loading"
          @click="allLabels"
          >本筛选全部标签</ElButton
        >
        <ElButton v-if="mode === 'scan'" :icon="Camera" @click="scanner = true"
          >扫码</ElButton
        >
        <ElDropdown v-if="cap('export')" @command="exportReport"
          ><ElButton :icon="Download">物资报表</ElButton
          ><template #dropdown
            ><ElDropdownMenu
              ><ElDropdownItem command="stock">库存报表</ElDropdownItem
              ><ElDropdownItem command="issues">领用报表</ElDropdownItem
              ><ElDropdownItem command="requests"
                >申报与验收历史</ElDropdownItem
              ></ElDropdownMenu
            ></template
          ></ElDropdown
        >
        <ElTooltip content="刷新"
          ><ElButton
            :icon="Refresh"
            circle
            aria-label="刷新"
            :disabled="loading || busy"
            @click="load"
        /></ElTooltip>
      </div>
    </div>
    <template v-if="document">
      <h2>{{ document.title }}</h2>
      <dl class="labos-fields">
        <div>
          <dt>日期</dt>
          <dd>{{ document.date }}</dd>
        </div>
        <div>
          <dt>类型</dt>
          <dd>{{ document.kind === "opening" ? "期初" : "补录" }}</dd>
        </div>
        <div>
          <dt>状态</dt>
          <dd>{{ document.status === "posted" ? "已入库" : "草稿" }}</dd>
        </div>
        <div class="labos-field-wide">
          <dt>说明 / 原因</dt>
          <dd class="native-pre">
            {{ document.description }} {{ document.reason }}
          </dd>
        </div>
      </dl>
    </template>
    <template v-if="mode === 'scan'">
      <ElForm class="native-tools-query" inline @submit.prevent="resolve(code)"
        ><ElFormItem label="条码 / 二维码"
          ><ElInput v-model="code" maxlength="4096" /></ElFormItem
        ><ElButton :icon="Search" native-type="submit" :loading="loading"
          >查询</ElButton
        ></ElForm
      >
      <template v-if="scanResult"
        ><h2>{{ scanResult.catalog.name }}</h2>
        <dl class="labos-fields">
          <div v-for="[label, value] in scanFacts" :key="label">
            <dt>{{ label }}</dt>
            <dd>{{ value || "—" }}</dd>
          </div>
        </dl>
        <ElLink
          v-if="/^https?:\/\//i.test(scanResult.catalog.sdsUrl || '')"
          :href="scanResult.catalog.sdsUrl"
          target="_blank"
          rel="noopener noreferrer"
          >SDS 文档</ElLink
        >
        <ElAlert
          v-if="scanResult.kind === 'unit'"
          :title="
            scanResult.unit.status === 'in_stock'
              ? '此码属于已入库单件，不能再次验收；领用申请不锁定此码，发放时仍须扫描实际实物。'
              : '此单件已领用或作废，仅可追溯，不能再次验收或申请领用。'
          "
          type="info"
          :closable="false"
        />
        <div class="native-tools-actions">
          <ElButton
            @click="router.push('/materials/catalog/' + scanResult.catalog.id)"
            >物资详情</ElButton
          ><ElButton
            v-if="scanResult.batch"
            @click="navigate('units', batchIdentity(scanResult.batch))"
            >批次单件</ElButton
          ><ElButton v-if="canScanIssue" :icon="Promotion" @click="scanIssue"
            >领用申请</ElButton
          ><ElButton
            v-if="cap('receive') && scanResult.kind !== 'unit'"
            :icon="Check"
            @click="scanAcceptance"
            >待验收申报</ElButton
          ><ElButton
            v-if="scanResult.unit"
            :icon="Printer"
            @click="
              labels([
                {
                  ...scanResult.catalog,
                  ...scanResult.unit,
                  catalogCode: scanResult.catalog.code,
                },
              ])
            "
            >单件标签</ElButton
          ><ElButton
            v-if="scanResult.kind === 'stock'"
            :icon="Printer"
            @click="
              labels(
                [
                  {
                    ...scanResult.catalog,
                    ...scanResult.batch,
                    catalogCode: scanResult.catalog.code,
                    qrPayload: code,
                  },
                ],
                true,
              )
            "
            >批次标签</ElButton
          >
        </div>
      </template>
      <ElButton
        v-if="unbound && cap('manageCatalog')"
        :icon="Link"
        :disabled="blocked"
        @click="openForm('barcodeBind', { code }, '绑定物资包装码')"
        >绑定包装码</ElButton
      >
      <ArtTable
        v-if="scanCandidates.length"
        :data="scanCandidates"
        :columns="scanColumns"
        :show-table-header="false"
        :border="true"
        empty-height="auto"
        ><template #action="{ row }"
          ><ElButton
            link
            type="primary"
            @click="
              router.push({
                path: '/materials/acceptance/' + row.requestId + '/workbench',
                query: {
                  itemId: String(row.id),
                  batch: scanResult?.batch?.batch,
                  expiryDate: scanResult?.batch?.expiryDate,
                },
              })
            "
            >选择验收</ElButton
          ></template
        ></ArtTable
      >
    </template>
    <MaterialLabels v-else-if="mode === 'labels'" :rows="labelSelection" />
    <div v-else class="labos-table">
      <ArtTable
        :data="rows"
        :columns="columns"
        :loading="loading"
        :show-table-header="false"
        :border="true"
        row-key="id"
        :pagination="pagination"
        :pagination-options="paginationOptions"
        empty-height="auto"
        empty-text="暂无记录"
        @selection-change="selection = $event"
        @pagination:current-change="pageChange"
        @pagination:size-change="sizeChange"
      >
        <template #name="{ row }"
          ><ElButton link type="primary" @click="rowDetail(row)">{{
            row.name || row.title || row.snapshot?.name || row.code
          }}</ElButton
          ><small class="labos-secondary">{{
            row.no || row.catalogCode || row.snapshot?.code || row.code
          }}</small></template
        >
        <template #qtyM="{ row }">{{ formatScaled(row.qtyM) }}</template
        ><template #amountCents="{ row }">{{
          cap("viewAmount") ? formatScaled(row.amountCents, 100) : "无权限"
        }}</template>
        <template #rule="{ row }"
          >{{ row.rule?.template }} · 补零 {{ row.rule?.padding }} · v{{
            row.rule?.version
          }}</template
        >
        <template #status="{ row }">{{ stateLabel(row.status) }}</template>
        <template #action="{ row }"
          ><div class="native-tools-actions">
            <template v-if="mode === 'catalog'"
              ><ElButton
                v-if="cap('manageCatalog')"
                link
                type="primary"
                :disabled="blocked"
                @click="editCatalog(row)"
                >编辑</ElButton
              ><ElButton link @click="barcodes(row)">包装码</ElButton
              ><ElButton
                v-if="cap('manageCatalog')"
                link
                :disabled="blocked"
                @click="openForm('tracking', row, '修改管理方式')"
                >管理方式</ElButton
              ><ElButton
                v-if="cap('manageCatalog')"
                link
                :disabled="blocked"
                @click="
                  openForm('active', row, row.active ? '停用物资' : '启用物资')
                "
                >{{ row.active ? "停用" : "启用" }}</ElButton
              ><ElButton
                v-if="cap('manageCatalog') && row.canDelete"
                link
                type="danger"
                :disabled="blocked"
                @click="openForm('catalogDelete', row, '删除无引用物资')"
                >删除</ElButton
              ></template
            >
            <ElButton
              v-else-if="mode === 'categories' && cap('manageCategories')"
              link
              type="primary"
              :disabled="blocked"
              @click="openForm('profile', row, '分类字段类型')"
              >字段类型</ElButton
            >
            <template v-else-if="mode === 'places' && cap('manageLocation')"
              ><ElButton
                link
                :disabled="blocked"
                @click="openForm('place', row, '编辑库位')"
                >编辑</ElButton
              ><ElButton
                link
                type="danger"
                :disabled="blocked"
                @click="openForm('placeDelete', row, '删除库位')"
                >删除</ElButton
              ></template
            >
            <ElButton
              v-else-if="mode === 'numbering' && cap('manageCatalog')"
              link
              :disabled="blocked"
              @click="openForm('rule', row, '修改' + row.label + '编号规则')"
              >修改规则</ElButton
            >
            <template v-else-if="mode === 'openings'"
              ><ElButton
                v-if="!document"
                link
                type="primary"
                @click="navigate('openings', { id: row.id })"
                >打开</ElButton
              ><template v-else-if="documentWritable"
                ><ElButton link :disabled="blocked" @click="openingItem(row)"
                  >编辑</ElButton
                ><ElButton
                  link
                  type="danger"
                  :disabled="blocked"
                  @click="openForm('openingItemDelete', row, '删除明细')"
                  >删除</ElButton
                ></template
              ></template
            >
            <template v-else-if="mode === 'units'"
              ><ElButton link :icon="Printer" @click="labels([row])"
                >标签</ElButton
              ><ElButton
                v-if="row.status === 'in_stock' && cap('createIssue')"
                link
                :disabled="blocked"
                @click="issue(row)"
                >领用</ElButton
              ></template
            >
            <template v-else-if="mode === 'batches'"
              ><ElButton link @click="navigate('movements', batchIdentity(row))"
                >流水</ElButton
              ><ElButton
                v-if="row.trackingMode === 'unit'"
                link
                @click="navigate('units', batchIdentity(row))"
                >单件</ElButton
              ><ElButton
                v-if="cap('manageLocation')"
                link
                :disabled="blocked"
                @click="openLocation(row)"
                >位置</ElButton
              ><ElButton
                v-if="cap('adjustStock')"
                link
                :disabled="blocked"
                @click="adjust(row)"
                >调整</ElButton
              ><ElButton
                :icon="Printer"
                link
                @click="labels([{ ...row, catalogCode: row.code }], true)"
                >批次标签</ElButton
              ><ElButton
                v-if="row.qtyM > 0 && cap('createIssue')"
                link
                @click="issue(row)"
                >领用</ElButton
              ></template
            >
          </div></template
        >
      </ArtTable>
    </div>
    <ElDialog
      :model-value="!!formKind"
      :title="formTitle"
      width="min(920px, calc(100% - 24px))"
      :close-on-click-modal="false"
      :before-close="closeForm"
    >
      <ElForm label-position="top" @submit.prevent="save"
        ><div class="native-tools-form">
          <ElFormItem
            v-for="field in fields"
            :key="field.key"
            :label="field.label"
            :required="field.required"
            :class="{ wide: field.kind === 'textarea' }"
          >
            <ElSelect
              v-if="field.kind === 'select'"
              v-model="form[field.key]"
              filterable
              clearable
              :disabled="blocked"
              :aria-label="field.label"
              ><ElOption
                v-for="option in field.options"
                :key="String(option.value)"
                :label="option.label"
                :value="option.value"
            /></ElSelect>
            <ElSelect
              v-else-if="field.kind === 'location'"
              v-model="form[field.key]"
              filterable
              allow-create
              default-first-option
              clearable
              :disabled="blocked"
              :aria-label="field.label"
              ><ElOption
                v-for="place in places.filter((p) => p.effectiveActive)"
                :key="place.id"
                :label="place.path"
                :value="place.path"
            /></ElSelect>
            <ElSwitch
              v-else-if="field.kind === 'boolean'"
              v-model="form[field.key]"
              :disabled="blocked"
            />
            <ElInputNumber
              v-else-if="field.kind === 'number'"
              v-model="form[field.key]"
              :min="1"
              :max="12"
              :disabled="blocked"
            />
            <input
              v-else-if="field.kind === 'file'"
              type="file"
              accept=".xlsx"
              :disabled="blocked"
              @change="file = ($event.target as HTMLInputElement).files?.[0]"
            />
            <ElInput
              v-else
              v-model="form[field.key]"
              :type="
                field.kind === 'textarea'
                  ? 'textarea'
                  : field.kind === 'date'
                    ? 'date'
                    : 'text'
              "
              :rows="3"
              :maxlength="field.max || 2000"
              :disabled="blocked"
              :aria-label="field.label"
            />
          </ElFormItem>
        </div>
        <ElButton
          v-if="formKind === 'openingItem' && cap('manageLocation')"
          :icon="Refresh"
          :disabled="blocked"
          @click="readLocation"
          >读取该批次位置</ElButton
        >
        <ElButton
          v-if="fields.some((f) => f.key === 'unitCodes')"
          :icon="Camera"
          :disabled="blocked"
          @click="
            unitScanning = true;
            scanner = true;
          "
          >扫描实物码</ElButton
        >
        <p
          v-if="form.kind === 'supplement' || formKind === 'closeOpening'"
          class="native-pre"
        >
          {{
            formKind === "closeOpening"
              ? "关闭后不可恢复期初登记，后续须使用有原因的存量补录。"
              : form.reason
          }}
        </p>
        <p v-if="formError" class="labos-session-error native-pre" role="alert">
          {{ formError }}
        </p>
        <div v-if="uncertain" class="labos-error-state" role="alert">
          <p>提交结果待确认，输入已锁定。</p>
          <ElButton :icon="Refresh" :disabled="busy" @click="load"
            >读取最新状态</ElButton
          ><ElButton
            v-if="pending?.idempotent"
            :icon="RefreshRight"
            :loading="busy"
            @click="retry"
            >原请求重试</ElButton
          ><template v-if="checkedUnknown"
            ><ul>
              <li v-for="row in rows" :key="row.id">
                #{{ row.id }}
                {{ row.no || row.name || row.title || row.code }} ·
                {{ stateLabel(row.status) }} · v{{ row.version }}
              </li>
            </ul>
            <ElButton :disabled="busy" @click="acknowledge"
              >确认已人工核对</ElButton
            ></template
          >
        </div>
        <div class="native-tools-footer">
          <ElButton :disabled="blocked" @click="closeForm()">取消</ElButton
          ><ElButton
            type="primary"
            :icon="Check"
            native-type="submit"
            :loading="busy"
            :disabled="uncertain"
            >{{
              /Delete|closeOpening/.test(formKind) ? "确认执行" : "保存"
            }}</ElButton
          >
        </div>
      </ElForm>
    </ElDialog>
    <ElDialog
      v-model="barcodeVisible"
      title="物资包装码"
      width="min(720px, calc(100% - 24px))"
      ><div class="native-tools-actions">
        <ElButton
          v-if="cap('manageCatalog')"
          :icon="Plus"
          :disabled="blocked"
          @click="
            openForm(
              'barcodeBind',
              { catalogId: barcodeCatalog?.id },
              '绑定包装码',
            )
          "
          >绑定</ElButton
        ><ElButton
          :icon="Camera"
          :disabled="blocked"
          @click="
            unitScanning = false;
            scanner = true;
          "
          >扫描包装码</ElButton
        >
      </div>
      <ElTable :data="barcodeRows" border
        ><ElTableColumn prop="code" label="条码" /><ElTableColumn
          label="操作"
          width="90"
          ><template #default="{ row }"
            ><ElButton
              v-if="cap('manageCatalog')"
              link
              type="danger"
              :disabled="blocked"
              @click="openForm('barcodeDelete', row, '解绑包装码')"
              >解绑</ElButton
            ></template
          ></ElTableColumn
        ></ElTable
      ></ElDialog
    >
    <ElDialog
      v-model="historicalVisible"
      :title="mode === 'legacy' ? '历史台账 · 只读' : '记录详情'"
      width="min(920px, calc(100% - 24px))"
      ><dl class="labos-fields">
        <div
          v-for="entry in historicalFields"
          :key="entry[0]"
          class="labos-field-wide"
        >
          <dt>{{ entry[0] }}</dt>
          <dd class="native-pre">{{ entry[1] }}</dd>
        </div>
      </dl>
      <ElButton
        v-for="attachment in historicalFiles"
        :key="attachment.id"
        :icon="Download"
        @click="historicalDownload(attachment)"
        >{{ attachment.original_name }}</ElButton
      ></ElDialog
    >
    <ElDialog
      v-model="labelVisible"
      :before-close="closeLabels"
      title="标签与打印"
      width="min(1320px, calc(100% - 24px))"
      :close-on-click-modal="false"
      destroy-on-close
      ><MaterialLabels ref="labelEditor" :rows="labelSelection"
    /></ElDialog>
    <MaterialScanner v-model="scanner" @scanned="scanned" />
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
  ArrowLeft,
  Camera,
  Check,
  Clock,
  Delete,
  Download,
  Edit,
  Link,
  Lock,
  Plus,
  PriceTag,
  Printer,
  Promotion,
  Refresh,
  RefreshRight,
  Search,
  Upload,
} from "@element-plus/icons-vue";
import ArtTable from "@/components/core/tables/art-table/index.vue";
import MaterialScanner from "@/components/labos/MaterialScanner.vue";
import MaterialLabels from "@/components/labos/MaterialLabels.vue";
import { allRows, getMeta, queryString, type Query } from "@/api/materials";
import {
  materialApi,
  materialQuery,
  materialDownload,
  materialFile,
  writeMaterial,
  batchIdentity,
  decimalInput,
  quantityMilli,
  copyMaterial,
  type MaterialOperation,
  type Row,
} from "@/api/material-tools";
import { formatScaled, LabosError, request } from "@/api/labos-client";
import { useUnsavedChanges } from "@/composables/useUnsavedChanges";
import type { ColumnOption } from "@/types/component";
const route = useRoute(),
  router = useRouter();
const tabs = [
  { key: "catalog", label: "物资维护" },
  { key: "batches", label: "批次维护" },
  { key: "openings", label: "期初 / 补录" },
  { key: "adjustments", label: "库存调整" },
  { key: "units", label: "单件" },
  { key: "movements", label: "流水" },
  { key: "scan", label: "扫码" },
  { key: "labels", label: "标签模板" },
  { key: "categories", label: "分类" },
  { key: "regions", label: "区域" },
  { key: "places", label: "库位" },
  { key: "numbering", label: "编号规则" },
  { key: "legacy", label: "历史台账" },
];
const mode = computed(() => {
  const value = String(route.query.mode || route.query.tab || "catalog");
  return tabs.some((t) => t.key === value) ? value : "catalog";
});
const meta = ref<Row>(),
  rows = ref<Row[]>([]),
  total = ref(0),
  loading = ref(false),
  busy = ref(false),
  preparing = ref(false),
  error = ref(""),
  notice = ref(""),
  query = ref(""),
  status = ref(""),
  page = ref(1),
  size = ref(10);
const categories = ref<Row[]>([]),
  regions = ref<Row[]>([]),
  catalog = ref<Row[]>([]),
  places = ref<Row[]>([]),
  document = ref<Row>(),
  selection = ref<Row[]>([]);
const formKind = ref(""),
  formTitle = ref(""),
  form = reactive<Row>({}),
  formError = ref(""),
  file = ref<File>(),
  baseline = ref(""),
  context = ref<Row>({});
const uncertain = ref(false),
  pending = ref<MaterialOperation>(),
  checkedUnknown = ref(false),
  barcodeVisible = ref(false),
  barcodeRows = ref<Row[]>([]),
  barcodeCatalog = ref<Row>();
const scanner = ref(false),
  unitScanning = ref(false),
  code = ref(""),
  scanResult = ref<Row>(),
  unbound = ref(false),
  scanCandidates = ref<Row[]>([]);
const labelVisible = ref(false),
  labelSelection = ref<Row[]>([]),
  historicalVisible = ref(false),
  historicalFields = ref<string[][]>([]),
  historicalFiles = ref<Row[]>([]);
const labelEditor = ref<InstanceType<typeof MaterialLabels>>();
let alive = true,
  ticket = 0,
  formGeneration = 0,
  locationTicket = 0,
  barcodeTicket = 0,
  labelTicket = 0,
  scanTicket = 0;
const cap = (key: string) => !!meta.value?.capabilities?.[key];
const canScanIssue = computed(() => {
  const result = scanResult.value;
  return (
    cap("createIssue") &&
    !!result &&
    (result.kind === "catalog" ||
      (result.kind === "unit"
        ? result.unit.status === "in_stock"
        : result.batch?.qtyM > 0))
  );
});
const scanFacts = computed(() => {
  const result = scanResult.value;
  if (!result) return [];
  const catalog = result.catalog,
    stock = result.unit || result.batch;
  return [
    ["编码", catalog.code],
    ["规格", catalog.spec],
    ["单位", catalog.unit],
    ...(stock
      ? [
          [
            "仓库",
            meta.value?.warehouses?.find(
              (row: Row) => row.code === stock.warehouse,
            )?.name || stock.warehouse,
          ],
          [
            "区域",
            stock.regionName ||
              regions.value.find((row) => row.id === stock.regionId)?.name,
          ],
          ["批次", stock.batch],
          ["有效期", stock.expiryDate],
          ["存放位置", stock.location],
        ]
      : []),
    ...(result.unit
      ? [
          ["单件编号", result.unit.code],
          [
            "状态",
            ({ in_stock: "在库", issued: "已领用", void: "已作废" } as Row)[
              result.unit.status
            ] || result.unit.status,
          ],
        ]
      : []),
    ...[
      ["CAS", catalog.casNumber],
      ["纯度 / 浓度", catalog.purity],
      ["储存条件", catalog.storageConditions],
    ].filter(([, value]) => value),
  ];
});
const writing = computed(() => busy.value || preparing.value);
const blocked = computed(() => writing.value || uncertain.value);
const dirty = computed(
  () =>
    !!formKind.value &&
    (JSON.stringify(form) !== baseline.value || !!file.value),
);
useUnsavedChanges({
  dirty,
  busy: writing,
  uncertain,
  onBlocked: (message) => {
    error.value = message;
  },
});
const documentWritable = computed(
  () =>
    document.value?.status === "draft" &&
    (document.value.kind === "supplement"
      ? cap("adjustStock")
      : cap("initialize") && !meta.value?.openingClosed),
);
const canCreate = computed(
  () =>
    !document.value &&
    (
      {
        catalog: cap("manageCatalog"),
        categories: cap("manageCategories"),
        regions: cap("manageRegions"),
        places: cap("manageLocation"),
        openings: meta.value?.openingClosed
          ? cap("adjustStock")
          : cap("initialize"),
        adjustments: cap("adjustStock"),
      } as Row
    )[mode.value],
);
const pagination = computed(() => ({
  current: page.value,
  size: size.value,
  total: total.value,
}));
const paginationOptions = {
  align: "right" as const,
  layout: "total, prev, pager, next, sizes",
  pageSizes: [10, 20, 50],
  pagerCount: 5,
};
const columns = computed<ColumnOption[]>(() => {
  const name = {
    prop: "name",
    label: document.value ? "物资 / 编码" : "名称 / 编码",
    minWidth: 210,
    useSlot: true,
  };
  const qty = {
    prop: "qtyM",
    label: "数量",
    width: 100,
    useSlot: true,
    align: "right" as const,
  };
  const amount = {
    prop: "amountCents",
    label: "金额（元）",
    width: 125,
    useSlot: true,
    align: "right" as const,
  };
  const actions = {
    prop: "action",
    label: "操作",
    minWidth: 200,
    useSlot: true,
  };
  if (mode.value === "numbering")
    return [
      { prop: "label", label: "类型", width: 120 },
      { prop: "rule", label: "规则", minWidth: 260, useSlot: true },
      { prop: "nextSequence", label: "下一序号", width: 100 },
      actions,
    ];
  if (mode.value === "places")
    return [
      { prop: "path", label: "库位路径", minWidth: 240 },
      {
        prop: "active",
        label: "启用",
        width: 90,
        formatter: (row: Row) => (row.active ? "是" : "否"),
      },
      actions,
    ];
  if (mode.value === "categories" || mode.value === "regions")
    return [
      { prop: "name", label: "名称", minWidth: 200 },
      ...(mode.value === "categories"
        ? [
            {
              prop: "profile",
              label: "字段类型",
              minWidth: 140,
              formatter: (row: Row) =>
                row.profile === "chemical" ? "化学试剂" : "通用",
            },
          ]
        : []),
      actions,
    ];
  if (mode.value === "catalog")
    return [
      name,
      { prop: "spec", label: "规格", minWidth: 140 },
      { prop: "unit", label: "单位", width: 70 },
      { prop: "categoryName", label: "分类", width: 110 },
      {
        prop: "active",
        label: "启用",
        width: 70,
        formatter: (row: Row) => (row.active ? "是" : "否"),
      },
      actions,
    ];
  if (mode.value === "openings" && !document.value)
    return [
      name,
      { prop: "date", label: "日期", width: 125 },
      {
        prop: "kind",
        label: "类型",
        width: 80,
        formatter: (r: Row) => (r.kind === "supplement" ? "补录" : "期初"),
      },
      { prop: "status", label: "状态", width: 90, useSlot: true },
      { prop: "itemCount", label: "明细数", width: 80 },
      actions,
    ];
  if (mode.value === "legacy")
    return [
      name,
      { prop: "category", label: "分类", minWidth: 120 },
      { prop: "owner", label: "负责人", minWidth: 100 },
      { prop: "status", label: "状态", minWidth: 100 },
      actions,
    ];
  if (mode.value === "units")
    return [
      { type: "selection", width: 45 },
      { prop: "code", label: "单件码", minWidth: 210 },
      name,
      { prop: "status", label: "状态", width: 100, useSlot: true },
      { prop: "manufacturer", label: "厂家", minWidth: 130 },
      { prop: "batch", label: "批次", minWidth: 100 },
      { prop: "expiryDate", label: "有效期", width: 125 },
      { prop: "location", label: "位置", minWidth: 130 },
      actions,
    ];
  return [
    name,
    ...(mode.value === "movements" || mode.value === "adjustments"
      ? [
          {
            prop: "type",
            label: "类型",
            minWidth: 100,
            formatter: (r: Row) =>
              (
                ({
                  opening: "期初",
                  receipt: "验收",
                  issue: "领用",
                  reversal: "冲正",
                  adjustment: "调整",
                }) as Row
              )[r.type] || r.type,
          },
          { prop: "date", label: "日期", width: 125 },
        ]
      : []),
    qty,
    ...(cap("viewAmount") ? [amount] : []),
    { prop: "regionName", label: "区域", minWidth: 100 },
    { prop: "warehouse", label: "仓库", width: 100 },
    { prop: "batch", label: "批次", minWidth: 100 },
    { prop: "expiryDate", label: "有效期", width: 125 },
    { prop: "location", label: "位置", minWidth: 130 },
    ...(mode.value === "movements" || mode.value === "adjustments"
      ? [{ prop: "reason", label: "原因", minWidth: 180 }]
      : [actions]),
  ];
});
const scanColumns: ColumnOption[] = [
  { prop: "requestNo", label: "申报单", minWidth: 160 },
  { prop: "name", label: "物资", minWidth: 180 },
  { prop: "regionName", label: "区域", width: 120 },
  { prop: "action", label: "操作", width: 150, useSlot: true },
];
const paths: Row = {
  catalog: "/catalog",
  categories: "/categories",
  regions: "/regions",
  places: "/storage-places",
  openings: "/openings",
  batches: "/stock/batches",
  units: "/stock/units",
  movements: "/stock/movements",
  adjustments: "/stock/movements",
};
function filters(): Query {
  const result: Query = {
    q: query.value,
    page: page.value,
    pageSize: size.value,
  };
  for (const key of [
    "catalogId",
    "regionId",
    "warehouse",
    "batch",
    "expiryDate",
    "receiptId",
    "openingId",
    "issueId",
    "type",
  ])
    if (typeof route.query[key] === "string")
      result[key] = route.query[key] as string;
  if (mode.value === "units" && status.value) result.status = status.value;
  if (mode.value === "adjustments") result.type = "adjustment";
  if (mode.value === "catalog") result.active = "all";
  return result;
}
async function load() {
  const current = ++ticket;
  loading.value = true;
  error.value = "";
  checkedUnknown.value = false;
  try {
    const [m, c, r, masters, p] = await Promise.all([
      getMeta(),
      allRows<Row>("/api/materials/categories"),
      allRows<Row>("/api/materials/regions"),
      allRows<Row>("/api/materials/catalog", { active: "all" }),
      materialApi("/storage-places"),
    ]);
    let data: Row = { items: [], total: 0 },
      doc: Row | undefined;
    if (
      mode.value === "openings" &&
      /^[1-9]\d*$/.test(String(route.query.id || ""))
    ) {
      const found = await materialApi("/openings/" + route.query.id);
      doc = found;
      data = { items: found.items, total: found.items.length };
    } else if (mode.value === "numbering") {
      const [numbers, unit] = await Promise.all([
        materialApi("/numbering-rules"),
        materialApi("/unit-label-rule"),
      ]);
      data = {
        items: [...numbers.items, { ...unit, kind: "unit", label: "单件" }],
        total: numbers.items.length + 1,
      };
    } else if (mode.value === "legacy") {
      const legacy = await request<Row[]>("/api/records?module=materials");
      data = { items: legacy, total: legacy.length };
    } else if (paths[mode.value])
      data = await materialQuery(paths[mode.value], filters());
    if (!alive || current !== ticket) return;
    meta.value = m;
    categories.value = c;
    regions.value = r;
    catalog.value = masters;
    places.value = p.items;
    document.value = doc;
    const local =
      !!doc || ["numbering", "places", "legacy"].includes(mode.value);
    rows.value = local
      ? data.items.slice((page.value - 1) * size.value, page.value * size.value)
      : data.items;
    total.value = data.total;
    selection.value = [];
    if (uncertain.value) checkedUnknown.value = true;
    if (mode.value === "catalog" && route.query.id && !formKind.value) {
      const row = masters.find((item) => String(item.id) === route.query.id);
      if (row && cap("manageCatalog")) editCatalog(row);
    }
    if (
      mode.value === "batches" &&
      route.query.action &&
      !formKind.value &&
      rows.value.length === 1
    ) {
      if (route.query.action === "location" && cap("manageLocation"))
        await openLocation(rows.value[0]);
      if (route.query.action === "adjustment" && cap("adjustStock"))
        adjust(rows.value[0]);
    }
  } catch (caught) {
    if (alive && current === ticket) {
      error.value = (caught as Error).message;
      rows.value = [];
      total.value = 0;
    }
  } finally {
    if (alive && current === ticket) loading.value = false;
  }
}
function navigate(key: string, params: Row = {}) {
  router.push({
    path: "/materials/tools",
    query: {
      mode: key,
      ...Object.fromEntries(
        Object.entries(params).map(([k, v]) => [k, String(v)]),
      ),
    },
  });
}
function changeMode(key: string | number) {
  if (key !== mode.value) navigate(String(key));
}
function search() {
  page.value = 1;
  load();
}
function pageChange(value: number) {
  page.value = value;
  load();
}
function sizeChange(value: number) {
  size.value = value;
  page.value = 1;
  load();
}
const stateLabel = (value: string) =>
  (
    ({
      draft: "草稿",
      posted: "已入库",
      in_stock: "在库",
      issued: "已发放",
      void: "已作废",
    }) as Row
  )[value] || value;
const today = () => new Date().toLocaleDateString("sv-SE");
async function download(path: string, name: string) {
  try {
    await materialDownload(path, name);
  } catch (caught) {
    error.value = (caught as Error).message;
  }
}
function exportReport(type: string) {
  const names: Row = {
    stock: "库存报表.xlsx",
    issues: "领用报表.xlsx",
    requests: "申报验收历史.xlsx",
  };
  if (Object.hasOwn(names, type))
    download(
      "/export.xlsx?" + queryString({ type, q: query.value }),
      names[type],
    );
}
function openForm(kind: string, row: Row, title: string) {
  if (blocked.value) return;
  formGeneration++;
  Object.keys(form).forEach((k) => delete form[k]);
  Object.assign(form, copyMaterial(row));
  context.value = {
    ...copyMaterial(row),
    documentVersion: document.value?.version,
    documentId: document.value?.id,
  };
  formKind.value = kind;
  formTitle.value = title;
  file.value = undefined;
  formError.value = "";
  baseline.value = JSON.stringify(form);
}
function closeForm(done?: () => void) {
  if (blocked.value) return;
  if (dirty.value && !window.confirm("放弃尚未保存的输入？")) return;
  formGeneration++;
  formKind.value = "";
  file.value = undefined;
  done?.();
}
function create() {
  const key = mode.value;
  if (key === "catalog")
    openForm(
      "catalog",
      { trackingMode: "quantity", categoryId: categories.value[0]?.id },
      "新增物资",
    );
  else if (key === "openings")
    openForm(
      "opening",
      { date: today() },
      meta.value?.openingClosed ? "新建存量补录单" : "新建期初单",
    );
  else if (key === "adjustments") adjust();
  else if (key === "places")
    openForm("place", { active: true, parentId: "" }, "新建库位");
  else
    openForm(
      key,
      key === "categories" ? { profile: "general" } : {},
      "新增" + (key === "categories" ? "分类" : "区域"),
    );
}
function editCatalog(row: Row) {
  openForm("catalog", row, "编辑物资资料");
}
function adjust(row: Row = {}) {
  openForm(
    "adjustment",
    {
      ...row,
      ...(row.catalogId ? batchIdentity(row) : {}),
      direction: "increase",
      quantity: "",
      amount: "",
      date: today(),
      reason: "",
      unitCodes: "",
    },
    "库存调整",
  );
}
function openingItem(row: Row = {}) {
  openForm(
    "openingItem",
    {
      ...row,
      quantity: row.id ? formatScaled(row.qtyM) : "",
      amount:
        row.id && cap("viewAmount") ? formatScaled(row.amountCents, 100) : "",
      warehouse: row.warehouse || meta.value?.warehouses?.[0]?.code,
    },
    row.id ? "编辑明细" : "添加明细",
  );
}
async function openLocation(row: Row) {
  const current = ticket,
    generation = formGeneration;
  try {
    const batches = await materialQuery("/stock/batches", batchIdentity(row));
    if (!alive || current !== ticket || generation !== formGeneration) return;
    const fresh = batches.items.find(
      (b: Row) =>
        b.batch === (row.batch || "") &&
        b.expiryDate === (row.expiryDate || ""),
    );
    if (!fresh) {
      error.value = "该批次不存在，请刷新。";
      return;
    }
    openForm("location", fresh, "批次存放位置");
  } catch (caught) {
    if (alive && current === ticket) error.value = (caught as Error).message;
  }
}
async function readLocation() {
  const current = ++locationTicket,
    generation = formGeneration,
    routePath = route.fullPath,
    key = batchIdentity(form);
  const active = () =>
    alive &&
    current === locationTicket &&
    generation === formGeneration &&
    routePath === route.fullPath &&
    formKind.value === "openingItem" &&
    JSON.stringify(key) === JSON.stringify(batchIdentity(form));
  try {
    if (!key.catalogId || !key.regionId || !key.warehouse)
      throw Error("先选择物资、区域和仓库。");
    const data = await materialQuery("/stock/batches", key);
    if (!active()) return;
    const found = data.items.find(
      (r: Row) => r.batch === key.batch && r.expiryDate === key.expiryDate,
    );
    Object.assign(form, {
      location: found?.location || "",
      locationVersion: found?.locationVersion || 0,
      positionIdentity: JSON.stringify(key),
    });
    notice.value = "已读取该批次当前存放位置。";
  } catch (caught) {
    if (active()) formError.value = (caught as Error).message;
  }
}
function issue(row: Row) {
  router.push({
    path: "/materials/issues/new/workbench",
    query: {
      ...Object.fromEntries(
        Object.entries(batchIdentity(row)).map(([k, v]) => [k, String(v)]),
      ),
      ...(row.status === "in_stock" ? { unitCode: row.code } : {}),
    },
  });
}
function scanIssue() {
  if (!canScanIssue.value) return;
  const result = scanResult.value!;
  if (result.kind === "catalog") {
    router.push({
      path: "/materials/issues/new/workbench",
      query: { catalogId: String(result.catalog.id) },
    });
  } else {
    issue(result.unit || result.batch);
  }
}
function openImport(opening: boolean) {
  openForm(
    opening ? "openingImport" : "catalogImport",
    {},
    opening ? "追加导入明细" : "导入物资信息",
  );
}
async function barcodes(row: Row) {
  const current = ++barcodeTicket,
    view = ticket,
    routePath = route.fullPath;
  const active = () =>
    alive &&
    current === barcodeTicket &&
    view === ticket &&
    routePath === route.fullPath;
  try {
    const value = await allRows<Row>(
      "/api/materials/catalog/" + row.id + "/barcodes",
    );
    if (!active()) return;
    barcodeCatalog.value = row;
    barcodeRows.value = value;
    barcodeVisible.value = true;
  } catch (caught) {
    if (active()) error.value = (caught as Error).message;
  }
}
function labels(value: Row[], batch = false) {
  labelSelection.value = value.map((row) => ({
    ...row,
    catalogCode: row.catalogCode || (!batch ? row.catalog?.code : row.code),
    warehouseName: meta.value?.warehouses?.find(
      (w: Row) => w.code === row.warehouse,
    )?.name,
  }));
  labelVisible.value = true;
}
function closeLabels(done: () => void) {
  if (!labelEditor.value || labelEditor.value.confirmClose()) done();
}
async function allLabels() {
  const current = ++labelTicket,
    view = ticket,
    key = filters(),
    routePath = route.fullPath;
  const active = () =>
    alive &&
    current === labelTicket &&
    view === ticket &&
    routePath === route.fullPath &&
    JSON.stringify(key) === JSON.stringify(filters());
  try {
    const value = await allRows<Row>("/api/materials/stock/units", key);
    if (!active()) return;
    if (value.length > 1000) throw Error("每次最多打印1000件，请缩小筛选。");
    labels(value);
  } catch (caught) {
    if (active()) error.value = (caught as Error).message;
  }
}
async function rowDetail(row: Row) {
  if (mode.value === "catalog") {
    router.push("/materials/catalog/" + row.id);
    return;
  }
  if (mode.value === "openings" && !document.value) {
    navigate("openings", { id: row.id });
    return;
  }
  const labels: Row = {
    id: "记录ID",
    title: "名称",
    name: "物资名称",
    code: "编码",
    catalogCode: "物资编码",
    category: "分类",
    categoryName: "物资分类",
    status: "状态",
    owner: "负责人",
    quantity: "原数量",
    amount: "原金额",
    spec: "规格",
    unit: "单位",
    regionName: "区域",
    warehouse: "仓库",
    batch: "批号",
    expiryDate: "有效期",
    location: "存放位置",
    manufacturer: "厂家",
    note: "备注",
    reason: "原因",
    date: "业务日期",
    actorName: "操作人",
    createdAt: "登记时间",
    sourceId: "来源验收ID",
    issueId: "领用申请ID",
    sourceReceiptId: "来源验收ID",
    sourceMovementId: "入库流水ID",
    exitMovementId: "出库流水ID",
    qtyM: "数量",
    amountCents: "金额（元）",
    material_type: "物资类型",
    flow: "业务环节",
    warning: "预警库存",
    storage_condition: "储存条件",
    supplier: "供应商",
    acceptance: "验收结论",
    certificate_no: "证书编号",
    standard_value: "标准值",
    uncertainty: "不确定度",
    traceability: "溯源信息",
    opened_date: "开封日期",
    opened_expiry: "开封后有效期",
    sample_project: "关联项目或样品",
    purpose: "用途",
    operator: "操作人",
    reviewer: "复核人",
    adjust_reason: "差异原因",
    environment: "仓储环境",
  };
  const value =
    mode.value === "legacy"
      ? {
          ...Object.fromEntries(
            [
              "title",
              "code",
              "category",
              "status",
              "owner",
              "quantity",
              ...(cap("viewAmount") ? ["amount"] : []),
            ].map((k) => [k, row[k]]),
          ),
          ...row.data,
        }
      : { ...row.snapshot, ...row };
  historicalFields.value = Object.entries(value)
    .filter(
      ([key]) =>
        (mode.value === "legacy" || labels[key]) &&
        (cap("viewAmount") || !["amount", "amountCents"].includes(key)),
    )
    .map(([key, value]) => [
      labels[key] || key,
      key === "qtyM"
        ? formatScaled(value)
        : key === "amountCents"
          ? formatScaled(value, 100)
          : key === "status"
            ? stateLabel(String(value))
            : typeof value === "object"
              ? JSON.stringify(value)
              : String(value ?? ""),
    ]);
  historicalFiles.value = [];
  historicalVisible.value = true;
  if (mode.value === "legacy" && cap("viewAmount"))
    try {
      historicalFiles.value = await request<Row[]>(
        "/api/files?record_id=" + row.id,
      );
    } catch (caught) {
      error.value = (caught as Error).message;
    }
}
async function historicalDownload(row: Row) {
  const response = await fetch("/api/files/" + row.id + "/download", {
    credentials: "same-origin",
  });
  if (!response.ok) {
    error.value = "附件下载失败。";
    return;
  }
  const url = URL.createObjectURL(await response.blob()),
    a = window.document.createElement("a");
  a.href = url;
  a.download = row.original_name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
async function resolve(value: string) {
  if (!value.trim()) return;
  const current = ++scanTicket,
    view = ticket,
    routePath = route.fullPath;
  const active = () =>
    alive &&
    current === scanTicket &&
    view === ticket &&
    routePath === route.fullPath &&
    code.value === value;
  code.value = value;
  scanResult.value = undefined;
  unbound.value = false;
  scanCandidates.value = [];
  loading.value = true;
  try {
    const result = await materialApi("/scan/resolve", {
      method: "POST",
      body: JSON.stringify({ code: value }),
    });
    if (!active()) return;
    scanResult.value = result;
    error.value = "";
  } catch (caught) {
    if (!active()) return;
    error.value = (caught as Error).message;
    unbound.value = caught instanceof LabosError && caught.status === 404;
  } finally {
    if (active()) loading.value = false;
  }
}
async function scanned(value: string) {
  if (unitScanning.value) {
    if (
      blocked.value ||
      !fields.value.some((field) => field.key === "unitCodes")
    )
      return;
    const list = String(form.unitCodes || "")
      .split(/\s+/)
      .filter(Boolean);
    if (!list.includes(value)) {
      if (list.length >= 1000) {
        formError.value = "每次最多登记1000个单件码。";
        return;
      }
      list.push(value);
    }
    form.unitCodes = list.join("\n");
    unitScanning.value = false;
    return;
  }
  if (barcodeVisible.value && cap("manageCatalog")) {
    openForm(
      "barcodeBind",
      { catalogId: barcodeCatalog.value?.id, code: value },
      "绑定包装码",
    );
    return;
  }
  await resolve(value);
}
async function scanAcceptance() {
  if (!scanResult.value) return;
  if (!cap("receive") || scanResult.value.kind === "unit") {
    error.value =
      "该码属于已入库单件，不能再次验收入库；新到物资请扫描包装码或选择待验收申报行。";
    return;
  }
  const current = scanTicket,
    result = scanResult.value,
    routePath = route.fullPath;
  const active = () =>
    alive &&
    current === scanTicket &&
    routePath === route.fullPath &&
    scanResult.value === result;
  try {
    const value = await allRows<Row>("/api/materials/acceptance", {
      catalogId: scanResult.value.catalog.id,
      ...(scanResult.value.kind === "stock"
        ? {
            regionId: scanResult.value.batch.regionId,
            warehouse: scanResult.value.batch.warehouse,
          }
        : {}),
      status: "open",
    });
    if (active()) scanCandidates.value = value;
  } catch (caught) {
    if (active()) error.value = (caught as Error).message;
  }
}
interface Field {
  key: string;
  label: string;
  kind?: string;
  required?: boolean;
  options?: { value: any; label: string }[];
  max?: number;
}
const input = (
  key: string,
  label: string,
  required = false,
  kind = "text",
): Field => ({ key, label, required, kind });
const select = (
  key: string,
  label: string,
  values: Row[],
  valueKey = "id",
  labelKey = "name",
): Field => ({
  key,
  label,
  kind: "select",
  required: true,
  options: values.map((row) => ({
    value: row[valueKey],
    label: row[labelKey],
  })),
});
const reason = () => input("reason", "原因", true, "textarea");
const fields = computed<Field[]>(() => {
  const kind = formKind.value;
  if (kind === "catalog")
    return [
      input("name", "物资名称", true),
      input("spec", "规格", true),
      input("unit", "单位", true),
      select("categoryId", "分类", categories.value),
      select("trackingMode", "管理方式", [
        { id: "quantity", name: "数量" },
        { id: "unit", name: "逐件" },
      ]),
      input("casNumber", "CAS号"),
      input("purity", "纯度 / 浓度"),
      input("storageConditions", "储存条件"),
      input("sdsUrl", "SDS链接"),
      input("remark", "备注", false, "textarea"),
      ...(form.id ? [reason()] : []),
    ];
  if (kind === "categories" || kind === "regions")
    return [
      input("name", "名称", true),
      ...(kind === "categories"
        ? [
            select("profile", "字段类型", [
              { id: "general", name: "通用" },
              { id: "chemical", name: "化学试剂" },
            ]),
          ]
        : []),
    ];
  if (kind === "profile")
    return [
      select("profile", "字段类型", [
        { id: "general", name: "通用" },
        { id: "chemical", name: "化学试剂" },
      ]),
      reason(),
    ];
  if (kind === "place")
    return [
      input("name", "库位名称", true),
      {
        ...select(
          "parentId",
          "父级库位",
          [
            { id: "", path: "根目录" },
            ...places.value.filter((p) => p.id !== form.id),
          ],
          "id",
          "path",
        ),
        required: false,
      },
      input("active", "启用", false, "boolean"),
      ...(form.id ? [reason()] : []),
    ];
  if (kind === "rule")
    return [
      input("template", "编号模板", true),
      input("padding", "补零位数", true, "number"),
      reason(),
    ];
  if (kind === "tracking")
    return [
      select("trackingMode", "管理方式", [
        { id: "quantity", name: "数量" },
        { id: "unit", name: "逐件" },
      ]),
      reason(),
    ];
  if (kind === "location")
    return [input("location", "批次存放位置", false, "location"), reason()];
  if (kind === "opening" || kind === "openingHeader")
    return [
      input("title", "主题", true),
      input("date", "日期", true, "date"),
      input("description", "说明", false, "textarea"),
      ...(meta.value?.openingClosed || document.value?.kind === "supplement"
        ? [reason()]
        : []),
    ];
  if (kind === "openingItem" || kind === "adjustment")
    return [
      select(
        "catalogId",
        "物资",
        catalog.value.filter((r) => r.active || r.id === form.catalogId),
      ),
      select("regionId", "区域", regions.value),
      select("warehouse", "仓库", meta.value?.warehouses || [], "code"),
      input("quantity", "数量", true),
      input("amount", "含税总金额（元）", true),
      input("manufacturer", "厂家"),
      input("batch", "批号"),
      input("expiryDate", "有效期", false, "date"),
      ...(kind === "openingItem"
        ? [
            ...(cap("manageLocation")
              ? [input("location", "存放位置", false, "location")]
              : []),
            input("zeroAmountReason", "零金额原因"),
          ]
        : [
            select("direction", "方向", [
              { id: "increase", name: "增加" },
              { id: "decrease", name: "减少" },
            ]),
            input("date", "日期", true, "date"),
            reason(),
            ...(form.direction === "decrease" &&
            catalog.value.find((r) => r.id === form.catalogId)?.trackingMode ===
              "unit"
              ? [
                  {
                    ...input(
                      "unitCodes",
                      "实物单件码（每行一个）",
                      true,
                      "textarea",
                    ),
                    max: 128999,
                  },
                ]
              : []),
          ]),
      input("note", "批次备注", false, "textarea"),
    ];
  if (kind === "barcodeBind")
    return [
      select(
        "catalogId",
        "物资",
        catalog.value.filter((r) => r.active),
      ),
      input("code", "包装码", true),
      reason(),
    ];
  if (kind === "catalogImport" || kind === "openingImport")
    return [input("file", "Excel文件", true, "file")];
  return [reason()];
});
watch(
  () => formKind.value,
  (kind) => {
    if (kind === "rule") {
      Object.assign(form, form.rule);
      baseline.value = JSON.stringify(form);
    }
  },
);
function required(key: string) {
  const value = String(form[key] ?? "").trim();
  if (!value)
    throw Error(
      (fields.value.find((f) => f.key === key)?.label || key) + "不能为空。",
    );
  return value;
}
async function operation(): Promise<MaterialOperation> {
  const kind = formKind.value;
  for (const f of fields.value)
    if (f.required && f.kind !== "file") required(f.key);
  let body: Row = { ...form },
    path = "",
    method = "POST",
    idempotent = false;
  delete body.positionIdentity;
  if (kind === "catalog") {
    path = "/catalog" + (form.id ? "/" + form.id : "");
    method = form.id ? "PATCH" : "POST";
    body = Object.fromEntries(
      [
        "name",
        "spec",
        "unit",
        "categoryId",
        "trackingMode",
        "remark",
        "casNumber",
        "purity",
        "storageConditions",
        "sdsUrl",
        ...(form.id ? ["version", "reason"] : []),
      ].map((k) => [k, form[k] ?? ""]),
    );
  }
  if (kind === "categories" || kind === "regions") path = "/" + kind;
  if (kind === "profile") {
    path = "/categories/" + form.id + "/profile";
    method = "PATCH";
  }
  if (kind === "place") {
    path = "/storage-places" + (form.id ? "/" + form.id : "");
    method = form.id ? "PATCH" : "POST";
    body.parentId = body.parentId || null;
  }
  if (kind === "placeDelete") {
    path = "/storage-places/" + form.id;
    method = "DELETE";
  }
  if (kind === "rule") {
    path =
      context.value.kind === "unit"
        ? "/unit-label-rule"
        : "/numbering-rules/" + context.value.kind;
    method = "PUT";
    body = {
      template: required("template"),
      padding: form.padding,
      version: context.value.rule.version,
      reason: required("reason"),
    };
  }
  if (kind === "tracking") {
    path = "/catalog/" + form.id + "/tracking-mode";
    method = "PUT";
  }
  if (kind === "active" || kind === "catalogDelete") {
    path = "/catalog/" + form.id;
    method = kind === "active" ? "PATCH" : "DELETE";
    body = {
      version: form.version,
      reason: required("reason"),
      ...(kind === "active" ? { active: !context.value.active } : {}),
    };
  }
  if (kind === "barcodeBind") {
    path = "/catalog/" + form.catalogId + "/barcodes";
    body = { code: required("code"), reason: required("reason") };
    idempotent = true;
  }
  if (kind === "barcodeDelete") {
    path = "/barcodes/" + form.id;
    method = "DELETE";
    body = { reason: required("reason") };
  }
  if (kind === "location") {
    path = "/stock/location";
    method = "PUT";
    body = {
      ...batchIdentity(form),
      version: context.value.locationVersion,
      location: form.location || "",
      reason: required("reason"),
    };
  }
  if (kind === "opening" || kind === "openingHeader") {
    path =
      "/openings" +
      (kind === "openingHeader" ? "/" + context.value.documentId : "");
    method = kind === "openingHeader" ? "PATCH" : "POST";
    body = {
      title: required("title"),
      date: required("date"),
      description: form.description || "",
      reason: form.reason || "",
      ...(kind === "openingHeader"
        ? { version: context.value.documentVersion }
        : {}),
    };
  }
  if (kind === "openingDelete") {
    path = "/openings/" + document.value!.id;
    method = "DELETE";
    body = { version: context.value.version, reason: required("reason") };
  }
  if (kind === "openingItem" || kind === "openingItemDelete") {
    path =
      "/openings/" +
      context.value.documentId +
      "/items" +
      (form.id ? "/" + form.id : "");
    method = kind === "openingItemDelete" ? "DELETE" : form.id ? "PUT" : "POST";
    body = {
      ...body,
      version: context.value.documentVersion,
      ...(form.id ? { itemVersion: context.value.version } : {}),
    };
    if (kind === "openingItem") {
      body.quantity = decimalInput(form.quantity, 3, "数量");
      body.amount = decimalInput(form.amount, 2, "金额", true);
      if (cap("manageLocation")) {
        if (
          form.positionIdentity !== JSON.stringify(batchIdentity(form)) &&
          (!form.id ||
            JSON.stringify(batchIdentity(context.value)) !==
              JSON.stringify(batchIdentity(form)))
        )
          throw Error("请先读取所选批次的位置版本。");
        body.locationVersion =
          form.locationVersion ?? context.value.locationVersion ?? 0;
      } else delete body.location;
    }
  }
  if (kind === "catalogImport" || kind === "openingImport") {
    body = await materialFile(file.value, true);
    path =
      kind === "catalogImport"
        ? "/catalog/import"
        : "/openings/" + context.value.documentId + "/import";
    if (kind === "openingImport") {
      body.version = context.value.documentVersion;
      if (
        !window.confirm("导入将追加明细，不自动去重。确认本次文件未重复导入？")
      )
        throw Error("已取消导入。");
    }
  }
  if (kind === "adjustment") {
    path = "/stock/adjustments";
    body.quantity = decimalInput(form.quantity, 3, "数量");
    body.amount = decimalInput(form.amount, 2, "金额", true);
    body.unitCodes = String(form.unitCodes || "")
      .split(/\s+/)
      .filter(Boolean);
    if (new Set(body.unitCodes).size !== body.unitCodes.length)
      throw Error("单件码重复。");
    if (body.unitCodes.length > 1000) throw Error("每次最多登记1000个单件码。");
    if (
      form.direction === "decrease" &&
      catalog.value.find((r) => r.id === form.catalogId)?.trackingMode ===
        "unit" &&
      BigInt(body.unitCodes.length) * 1000n !== quantityMilli(body.quantity)
    )
      throw Error("实物件数必须等于调整数量。");
    body.requestIdempotencyKey = crypto.randomUUID();
    idempotent = true;
  }
  if (kind === "closeOpening") {
    path = "/stock/opening/close";
    body = { reason: required("reason") };
  }
  if (!path) throw Error("未知操作。");
  return { path, method, body, idempotent };
}
async function execute(op: MaterialOperation) {
  if (busy.value) return;
  busy.value = true;
  formError.value = "";
  let result: Row;
  try {
    result = await writeMaterial(op);
  } catch (caught) {
    const e = caught as LabosError;
    formError.value = [
      e.message,
      ...(e.errors || []).map((v) =>
        typeof v === "object" ? JSON.stringify(v) : String(v),
      ),
    ].join("\n");
    error.value = formError.value;
    if (e.uncertain || e.status >= 500) {
      uncertain.value = true;
      pending.value = copyMaterial(op);
      checkedUnknown.value = false;
    }
    return;
  } finally {
    busy.value = false;
  }
  const kind = formKind.value;
  formKind.value = "";
  baseline.value = "";
  file.value = undefined;
  uncertain.value = false;
  pending.value = undefined;
  notice.value = "操作已保存。";
  if (kind === "catalogImport")
    notice.value = `导入完成：新增${result.created}项，复用${result.skipped}项；库存未改变。`;
  if (kind === "opening") {
    navigate("openings", { id: result.id });
    return;
  }
  if (kind === "openingDelete") {
    navigate("openings");
    return;
  }
  await load();
  if (error.value) error.value = "操作已保存，但刷新失败：" + error.value;
  if (barcodeVisible.value && barcodeCatalog.value)
    await barcodes(barcodeCatalog.value);
}
async function save() {
  if (blocked.value) return;
  preparing.value = true;
  const kind = formKind.value;
  let op: MaterialOperation;
  try {
    op = await operation();
  } catch (caught) {
    formError.value = (caught as Error).message;
    return;
  } finally {
    preparing.value = false;
  }
  if (alive && formKind.value === kind) await execute(op);
}
async function retry() {
  if (uncertain.value && pending.value?.idempotent && !busy.value)
    await execute(copyMaterial(pending.value));
}
async function postDocument() {
  if (blocked.value || !document.value) return;
  if (!window.confirm("确认将当前已核对的整单明细入库？入库后不能编辑。"))
    return;
  await execute({
    path: "/openings/" + document.value.id + "/post",
    method: "POST",
    body: {
      version: document.value.version,
      requestIdempotencyKey: crypto.randomUUID(),
    },
    idempotent: true,
  });
}
function acknowledge() {
  if (!checkedUnknown.value || busy.value) return;
  if (
    !window.confirm(
      "确认已通过最新单据、流水或审计核实结果？解除后不会自动重发原操作。",
    )
  )
    return;
  uncertain.value = false;
  pending.value = undefined;
  formKind.value = "";
  baseline.value = "";
  file.value = undefined;
  notice.value = "已按人工核对关闭待确认操作；未重新提交。";
}
watch(
  () => route.fullPath,
  () => {
    page.value = 1;
    query.value = "";
    status.value = "";
    document.value = undefined;
    load();
  },
  { immediate: true },
);
onBeforeUnmount(() => {
  alive = false;
  ticket++;
});
</script>

<style scoped>
.native-material-tools {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
}
.native-material-tools h2 {
  font-size: 18px;
  margin: 4px 0;
}
.native-tools-query {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: flex-start;
}
.native-tools-query .el-form-item {
  margin: 0;
}
.native-tools-query .el-select {
  width: 160px;
}
.native-tools-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.native-tools-form {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0 16px;
}
.native-tools-form .wide {
  grid-column: 1/-1;
}
.native-tools-form .el-select,
.native-tools-form .el-input-number {
  width: 100%;
}
.native-tools-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 20px;
}
.native-pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
@media (max-width: 1000px) {
  .native-tools-form {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@media (max-width: 600px) {
  .native-tools-form {
    grid-template-columns: minmax(0, 1fr);
  }
  .native-tools-actions {
    width: 100%;
  }
  .native-tools-query {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .native-tools-query .el-select {
    width: 100%;
  }
  .native-tools-query .el-form-item {
    margin: 0;
  }
}
</style>
