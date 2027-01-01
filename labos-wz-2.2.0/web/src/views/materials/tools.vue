<template>
  <section class="labos-workspace native-material-tools" :aria-busy="loading">
    <div v-if="meta?.capabilities?.advancedRead && !(mode === 'scan' && route.query.action === 'return')" class="native-tools-nav-row">
      <ElTabs :model-value="activeGroup" aria-label="物资维护分组" @tab-change="changeGroup">
        <ElTabPane v-for="group in tabGroups" :key="group.key" :name="group.key" :label="group.label" />
      </ElTabs>
      <div v-if="meta?.capabilities?.manageThresholds" class="native-tools-nav-actions">
        <ElButton size="small" @click="watchOpen = true">库存预警</ElButton>
      </div>
    </div>
    <ElDialog v-model="watchOpen" title="库存预警" width="min(960px, calc(100% - 24px))" class="labos-fit-dialog" destroy-on-close append-to-body>
      <MaterialWatchPanel v-if="watchOpen" :manage="Boolean(meta?.capabilities?.manageThresholds)" @apply="row => { watchOpen = false; router.push({ path: '/materials/requests/new/workbench', query: { warning: row.id } }) }" />
    </ElDialog>
    <ElDialog v-model="storageConfigOpen" title="柜型、规则与 AI 模型设置" width="min(920px, calc(100% - 24px))" class="labos-fit-dialog" destroy-on-close append-to-body>
      <MaterialStorageConfigPanel v-if="storageConfigOpen" :can-manage="cap('manageLocation')" :is-admin="isAdminUser" @use-template="useCabinetTemplate" @changed="load()" />
    </ElDialog>
    <MaterialPlaceRuleDialog v-model="placeRuleOpen" :place-id="placeRuleTargetId" :regions="regions" @saved="load()" />
    <ElDialog v-model="templateDialogOpen" title="按自定义柜型新建试剂柜" width="min(520px, calc(100% - 24px))" class="labos-fit-dialog" destroy-on-close append-to-body>
      <ElForm label-position="top" @submit.prevent="submitTemplateCabinet">
        <p v-if="templateError" class="labos-error" role="alert">{{ templateError }}</p>
        <ElFormItem label="所在房间 / 上级库位（可留空）">
          <ElSelect v-model="templateForm.parentId" clearable filterable placeholder="留空则建在根目录" style="width: 100%">
            <ElOption v-for="p in places" :key="p.id" :value="p.id" :label="p.path" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="试剂柜名称" required>
          <ElInput v-model="templateForm.name" maxlength="60" placeholder="例如：液体柜A" />
        </ElFormItem>
        <ElFormItem label="自定义柜型" required>
          <ElSelect v-model="templateForm.cabinetTypeId" filterable placeholder="请先在「柜型与规则设置」新建柜型" style="width: 100%">
            <ElOption v-for="ct in cabinetTypeList" :key="ct.id" :value="ct.id" :label="`${ct.name}（${(ct.shelfTemplates || []).length} 层模板）`" />
          </ElSelect>
        </ElFormItem>
        <ElFormItem label="层数覆盖（可选，留空按柜型模板层数生成）">
          <ElInput v-model="templateForm.layerCount" type="number" placeholder="例如 5" />
        </ElFormItem>
        <ElFormItem label="常用就近区域（可选，不影响房间独立性）">
          <ElSelect v-model="templateForm.defaultRegionId" clearable placeholder="不绑定" style="width: 100%">
            <ElOption v-for="r in regions" :key="r.id" :value="r.id" :label="r.name" />
          </ElSelect>
        </ElFormItem>
        <div style="display: flex; justify-content: flex-end; gap: 8px">
          <ElButton @click="templateDialogOpen = false">取消</ElButton>
          <ElButton type="primary" :loading="busy" native-type="submit">创建试剂柜</ElButton>
        </div>
      </ElForm>
    </ElDialog>
    <ElButton v-if="mode === 'scan' && route.query.action === 'return'" @click="router.push({ path: '/materials/issues', query: { usage: 'returnable' } })">返回待归还</ElButton>
    <ElTabs v-if="meta?.capabilities?.advancedRead && !(mode === 'scan' && route.query.action === 'return')" :model-value="mode" class="native-tools-subtabs" aria-label="当前分组功能" @tab-change="changeMode">
      <ElTabPane v-for="item in visibleTabs" :key="item.key" :name="item.key" :label="item.label" />
    </ElTabs>
    <p v-if="notice" role="status">{{ notice }}</p>
    <div v-if="error" class="labos-error-state" role="alert">
      <p class="native-pre">{{ error }}</p>
    </div>
    <div v-if="uncertain" class="labos-error-state" role="alert">
      <p>操作结果待确认。当前输入已保留，请先查询最新状态，不要重新提交。</p>
      <ElButton :icon="Refresh" :disabled="busy" @click="load()"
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
    <div v-if="!scanReturnTarget" class="native-tools-bar">
    <ElButton v-if="cap('priceReceipt') && ['openings', 'batches', 'movements', 'adjustments'].includes(mode) && !document" :disabled="blocked" @click="router.push('/materials/prices')">入库明细</ElButton>
    <ElForm
      v-if="mode !== 'scan' && mode !== 'labels' && !document"
      class="native-tools-query"
      inline
      @submit.prevent="search"
    >
      <ElFormItem label="搜索" class="native-tools-search-item"
        ><ElInput v-model="query" clearable maxlength="200" placeholder="搜索名称、编码、规格或说明" aria-label="搜索"
      /></ElFormItem>
      <ElFormItem v-if="mode === 'units'" label="状态"
        ><ElSelect v-model="status" clearable
          ><ElOption label="在库" value="in_stock" /><ElOption
            label="已发放"
            value="issued" /><ElOption label="损坏待处理" value="damaged" /><ElOption label="丢失／报废" value="lost" /><ElOption label="已作废" value="void" /></ElSelect
      ></ElFormItem>
      <ElButton :icon="Search" type="primary" plain native-type="submit" :disabled="loading"
        >查询</ElButton
      >
    </ElForm>
    <div class="labos-list-toolbar">
      <span v-if="mode !== 'scan' && mode !== 'labels'" class="labos-count">{{
        document
          ? document.no + " · v" + document.version
          : "共 " + pagination.total + " 条"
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
            >导入 Excel</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="download('/catalog/template', '物资信息模板.xlsx')"
            >下载导入模板</ElButton
          >
          <ElButton
            v-if="cap('export')"
            :icon="Download"
            @click="
              download(
                '/catalog/export.xlsx?' +
                  queryString({ q: appliedQuery, active: 'all' }),
                '物资信息.xlsx',
              )
            "
            >导出当前档案</ElButton
          >
        </template>
        <ElButton v-if="mode === 'openings' && (meta?.openingClosed ? cap('adjustStock') : cap('initialize'))" :icon="Plus" :disabled="blocked" @click="router.push('/materials/quick-opening')">{{ meta?.openingClosed ? "快速存量补录" : "期初快速建库" }}</ElButton>
        <ElButton
          v-if="mode === 'openings' && cap('export') && (!document || documentWritable)"
          :icon="Download"
          @click="downloadOpeningTemplate"
          >下载期初盘库模板</ElButton
        >
        <template v-if="mode === 'openings' && !document">
          <ElButton
            v-if="cap('initialize') && !meta?.openingClosed"
            :icon="Lock"
            :disabled="blocked"
            @click="openForm('closeOpening', {}, '关闭期初')"
            >关闭期初</ElButton
          >
          <ElButton v-if="meta?.openingClosed && cap('reopenOpening')" :disabled="blocked" @click="openForm('reopenOpening', {}, '重新开启期初')">重新开启期初</ElButton>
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
            >导出本单明细</ElButton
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
          <ElButton
            v-if="document.status === 'posted' && document.itemCount"
            :icon="PriceTag"
            @click="navigate('batches', { openingId: document.id })"
            >批次与标签</ElButton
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
        <template v-if="mode === 'places'">
          <ElButton v-if="cap('manageLocation')" :disabled="blocked" @click="openTemplateCreate()">按柜型新建柜</ElButton>
          <ElButton v-if="cap('manageLocation') || isAdminUser" :disabled="blocked" @click="storageConfigOpen = true">柜型与规则设置</ElButton>
        </template>
        <ElDropdown v-if="cap('export') && !document && !['scan', 'labels'].includes(mode)" trigger="click" @command="exportReport"
          ><ElButton :icon="Download">业务报表<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton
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
            @click="load()"
        /></ElTooltip>
      </div>
    </div>
    </div>
    <p v-if="mode === 'openings' && (!document || documentWritable)" class="labos-count">
      {{ document ? '导入或添加实盘明细，核对后点击整单入库。新增物资会在入库时自动建档。' : '首次盘库可新建期初单，直接导入实盘清单，也可以逐条快速入库。' }}
    </p>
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
    <MaterialReturnForm v-if="scanReturnTarget" :key="route.fullPath" v-bind="scanReturnTarget"
      :warehouses="meta?.warehouses" @returned="(_, message) => notice = message" @close="closeScanReturn" />
    <template v-else-if="mode === 'scan'">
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
              : (scanResult.unit.status === 'issued' ? '此单件已出库；归还时核对原单和实物。' : '此单件不可再次发放或直接归还。')
          "
          type="info"
          :closable="false"
        />
        <ElAlert v-if="scanResult.ambiguousStock" title="旧标签对应多个厂家。归还请扫实物单件码或对应厂家明细的标签。" type="warning" :closable="false" />
        <p v-else-if="scanResult.unit?.status === 'issued' && !scanReturnOptions.length">此单件没有当前账号可办理的归还，请由物资负责人核对原出库记录。</p>
        <div class="native-tools-actions">
          <ElButton
            @click="router.push('/materials/catalog/' + scanResult.catalog.id)"
            >物资详情</ElButton
          ><ElButton
            v-if="scanResult.batch"
            @click="navigate('units', batchIdentity(scanResult.batch))"
            >批次单件</ElButton
          ><ElButton v-if="canScanIssue" :type="scanReturnOptions.length ? 'default' : 'primary'" :icon="Promotion" @click="scanIssue"
            >领用</ElButton
          ><ElButton v-if="scanReturnOptions.length" type="primary" @click="beginScanReturn">{{ scanReturnOptions[0].pending ? '核对待确认归还' : '归还' }}</ElButton><ElButton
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
        column-settings-key="material-scan-candidates"
        :show-table-header="false"
        :border="true"
        empty-height="auto"
        ><template #actions="{ row }"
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
    <div v-else class="labos-table labos-record-table" :class="{ 'labos-checklist': mode === 'units' }">
      <div v-if="mode === 'places'" class="places-level-strip">
        <template v-if="placeParentId !== null">
          <ElButton link type="primary" @click="placeParentId = null">全部库位</ElButton>
          <template v-for="crumb in placeBreadcrumbs" :key="crumb.id">
            <span>/</span>
            <ElButton link :type="crumb.id === placeParentId ? 'default' : 'primary'" @click="placeParentId = crumb.id">{{ crumb.name }}</ElButton>
          </template>
        </template>
        <template v-else>
          <ElButton
            v-for="lv in placeLevelOptions"
            :key="lv.key"
            size="small"
            :type="placeLevelFilter === lv.key ? 'primary' : 'default'"
            :plain="placeLevelFilter === lv.key"
            @click="placeLevelFilter = lv.key"
          >{{ lv.label }}（{{ lv.count }}）</ElButton>
        </template>
      </div>
      <ArtTable
        :data="displayedRows"
        :columns="columns"
        :column-settings-key="mode === 'openings' && document ? 'material-maintenance-opening-lines' : `material-maintenance-${mode}`"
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
        <template #name="{ row }">
          <ElButton link type="primary" class="labos-name" @click="rowDetail(row)">{{ row.name || row.title || row.snapshot?.name || row.code }}</ElButton>
        </template>
        <template #path="{ row }">
          <ElButton v-if="placeChildCount(row.id) > 0" link type="primary" @click="placeParentId = row.id">{{ row.path }}（{{ placeChildCount(row.id) }}）</ElButton>
          <span v-else>{{ row.path }}</span>
        </template>
        <template #qtyM="{ row }">{{ formatScaled(row.qtyM) }}</template
        ><template #amountCents="{ row }">{{
          cap("viewAmount") ? (row.amountPending ? (document?.kind === 'opening' ? '/' : '待补') : formatScaled(row.amountCents, 100)) : "无权限"
        }}</template>
        <template #rule="{ row }"
          >{{ row.rule?.template }} · 补零 {{ row.rule?.padding }} · v{{
            row.rule?.version
          }}</template
        >
        <template #status="{ row }">{{ stateLabel(row.status) }}</template>
        <template #actions="{ row }">
          <div class="labos-row-actions">
            <template v-if="mode === 'catalog'">
              <ElButton v-if="cap('manageCatalog')" link type="primary" :disabled="blocked" @click="editCatalog(row)">编辑</ElButton>
              <ElButton link @click="barcodes(row)">包装码</ElButton>
              <ElButton v-if="cap('manageThresholds')" link @click="openThresholds(row)">库存预警</ElButton>
              <LabosRowMenu>
                <ElDropdownItem :disabled="blocked" @click="showOpeningItems(row)">实物开封资料</ElDropdownItem>
                <ElDropdownItem v-if="cap('manageCatalog')" :disabled="blocked" @click="openForm('tracking', row, '修改管理方式')">管理方式</ElDropdownItem>
                <ElDropdownItem v-if="cap('manageCatalog')" :disabled="blocked" @click="openForm('active', row, row.active ? '停用物资' : '启用物资')">{{ row.active ? '停用' : '启用' }}</ElDropdownItem>
                <ElDropdownItem v-if="cap('manageCatalog') && row.canDelete" divided class="labos-danger-action" :disabled="blocked" @click="openForm('catalogDelete', row, '删除无引用物资')">删除</ElDropdownItem>
              </LabosRowMenu>
            </template>
            <template v-else-if="mode === 'categories' && cap('manageCategories')">
              <ElButton link type="primary" :disabled="blocked" @click="openForm('categoryEdit', row, '编辑分类')">编辑</ElButton>
              <ElButton link type="primary" :disabled="blocked" @click="openForm('profile', row, '分类字段类型')">字段类型</ElButton>
              <ElButton v-if="row.active" link type="danger" :disabled="blocked" @click="openForm('categoryDelete', row, '删除分类')">删除</ElButton>
            </template>
            <template v-else-if="mode === 'suppliers' && cap('manageSuppliers')">
              <ElButton link type="primary" @click="openForm('supplierEdit', row, '编辑供应商')">编辑</ElButton>
              <ElButton v-if="row.active" link type="danger" @click="openForm('supplierRetire', row, '停用供应商')">停用</ElButton>
            </template>
            <template v-else-if="mode === 'regions' && (cap('manageRegions') || cap('manageEnvironment'))">
              <ElButton v-if="cap('manageEnvironment')" link type="primary" @click="openEnvironment('regions', row)">温湿度限值</ElButton>
              <ElButton v-if="cap('manageRegions') && row.active" link type="danger" :disabled="blocked" @click="openForm('regionDelete', row, '删除区域')">删除</ElButton>
            </template>
            <template v-else-if="mode === 'places' && (cap('manageLocation') || cap('manageEnvironment'))">
              <ElButton v-if="cap('manageLocation')" link type="primary" :disabled="blocked" @click="openForm('place', row, '编辑库位')">编辑</ElButton>
              <ElButton v-if="cap('manageLocation')" link type="primary" :disabled="blocked" @click="openPlaceRule(row)">存放规则</ElButton>
              <ElButton v-if="cap('manageEnvironment')" link type="primary" :disabled="blocked" @click="openEnvironment('storage-places', row)">温湿度限值</ElButton>
              <ElButton v-if="cap('manageLocation') && row.active" link type="danger" :disabled="blocked" @click="openForm('placeDelete', row, '删除库位')">删除</ElButton>
            </template>
            <ElButton v-else-if="mode === 'numbering' && cap('manageCatalog')" link :disabled="blocked" @click="openForm('rule', row, '修改' + row.label + '编号规则')">修改规则</ElButton>
            <template v-else-if="mode === 'openings'">
              <template v-if="!document">
                <ElButton link type="primary" @click="navigate('openings', { id: row.id })">打开</ElButton>
                <ElButton v-if="row.status === 'draft' && cap('initialize')" link type="danger" :disabled="blocked" @click="openForm('openingDelete', row, '删除草稿单据')">删除</ElButton>
              </template>
              <template v-else-if="documentWritable">
                <ElButton link :disabled="blocked" @click="openingItem(row)">编辑</ElButton>
                <ElButton link type="danger" :disabled="blocked" @click="openForm('openingItemDelete', row, '删除明细')">删除</ElButton>
              </template>
              <ElButton v-else-if="row.amountPending && cap('priceReceipt')" link type="primary" :disabled="blocked" @click="router.push({ path: '/materials/prices', query: { openingItemId: row.id } })">补填金额</ElButton>
            </template>
            <template v-else-if="mode === 'units'">
              <ElButton link type="primary" :icon="Printer" @click="labels([row])">标签</ElButton>
              <ElButton v-if="row.status === 'in_stock' && cap('createIssue')" link :disabled="blocked" @click="issue(row)">领用</ElButton>
              <ElButton link aria-label="查看流水" @click="showUnitTrace(row)">流水</ElButton>
              <LabosRowMenu v-if="cap('issueStock')">
                <ElDropdownItem v-if="cap('issueStock')" :disabled="blocked" @click="openBorrowLabel(row, 'unit')">手机扫码标签</ElDropdownItem>
                <ElDropdownItem v-if="row.status === 'in_stock' && cap('issueStock') && cap('adjustStock') && cap('advancedRead')" :disabled="blocked" @click="router.push({ path: '/materials/incidents', query: { stockId: String(row.stockId), unitCode: row.code } })">报损／丢失</ElDropdownItem>
                <ElDropdownItem v-if="cap('issueStock') && row.publicScanEnabled" class="labos-danger-action" :disabled="blocked" @click="revokeBorrowLabel(row, 'unit')">停用扫码</ElDropdownItem>
              </LabosRowMenu>
            </template>
            <template v-else-if="mode === 'batches'">
              <ElButton :icon="Printer" link type="primary" @click="printBatchLabel(row)">批次标签</ElButton>
              <ElButton v-if="row.qtyM > 0 && cap('createIssue')" link @click="issue(row)">领用</ElButton>
              <ElButton link @click="navigate('movements', batchIdentity(row))">流水</ElButton>
              <LabosRowMenu v-if="row.trackingMode === 'unit' || cap('issueStock') || cap('manageLocation') || cap('adjustStock')">
                <ElDropdownItem v-if="row.trackingMode === 'unit'" @click="navigate('units', batchIdentity(row))">单件</ElDropdownItem>
                <ElDropdownItem v-if="cap('issueStock') && row.trackingMode === 'quantity'" :disabled="blocked" @click="openBorrowLabel(row, 'stock')">手机扫码标签</ElDropdownItem>
                <ElDropdownItem v-if="cap('manageLocation')" :disabled="blocked" @click="openLocation(row)">位置</ElDropdownItem>
                <ElDropdownItem v-if="cap('adjustStock')" :disabled="blocked" @click="adjust(row)">调整</ElDropdownItem>
                <ElDropdownItem v-if="row.qtyM > 0 && cap('issueStock') && cap('adjustStock') && cap('advancedRead')" :disabled="blocked" @click="router.push({ path: '/materials/incidents', query: { stockId: String(row.id) } })">报损／丢失</ElDropdownItem>
                <ElDropdownItem v-if="cap('issueStock') && row.publicScanEnabled && row.trackingMode === 'quantity'" class="labos-danger-action" :disabled="blocked" @click="revokeBorrowLabel(row, 'stock')">停用扫码</ElDropdownItem>
              </LabosRowMenu>
            </template>
          </div>
        </template>
      </ArtTable>
    </div>
    <ElDialog v-if="openingList" :model-value="true" :title="openingList.title"
      width="min(920px, calc(100% - 24px))" @close="openingList = undefined">
      <p>选择具体批次或单件。登记只更新所选实物，不改变库存数量或金额。</p>
      <div class="labos-table labos-record-table"><ArtTable :data="openingList.items" :columns="openingColumns" border max-height="440" :show-table-header="false" empty-height="auto" empty-text="该物资暂无批次或单件" column-settings-key="material-physical-openings">
        <template #identifier="{ row }">{{ row.identifier }}<small class="labos-cell-caption">{{ row.scope === 'units' ? '单件' : '批次' }} #{{ row.id }} · v{{ row.version }}</small></template>
        <template #actions="{ row }">
          <ElButton link type="primary" @click="editPhysicalOpening(row)">开封登记</ElButton>
        </template>
      </ArtTable></div>
    </ElDialog>
    <ElDialog
      :model-value="!!formKind"
      :title="formTitle"
      class="labos-fit-dialog native-tools-edit"
      align-center
      :width="formKind === 'catalog' ? 'min(1040px, calc(100% - 24px))' : formKind === 'openingItem' ? 'min(920px, calc(100% - 24px))' : 'min(560px, calc(100% - 24px))'"
      :close-on-click-modal="false"
      :before-close="closeForm"
    >
      <p v-if="optionsLoading" role="status">正在读取表单选项…</p>
      <ElAlert v-if="optionsError" type="error" :title="optionsError" :closable="false"><ElButton @click="loadFormOptions(formKind)">重试读取选项</ElButton></ElAlert>
      <ElForm label-position="top" @submit.prevent="save">
        <ElButton v-if="formKind === 'catalog' && !wideForms" class="native-tools-field-toggle" link type="primary" :aria-expanded="showCatalogDetails" @click="showCatalogDetails = !showCatalogDetails">{{ showCatalogDetails ? '收起补充资料' : '展开补充资料（CAS、纯度、证书、溯源等）' }}</ElButton>
        <div v-if="formKind === 'openingItem'" class="native-tools-actions">
          <ElRadioGroup v-model="form.materialSource" :disabled="blocked" aria-label="物资填写方式">
            <ElRadioButton value="basic" :disabled="!cap('manageCatalog')">填写物资信息</ElRadioButton>
            <ElRadioButton value="catalog">选择已有物资</ElRadioButton>
          </ElRadioGroup>
          <ElButton v-if="!wideForms" link type="primary" :aria-expanded="showOpeningDetails" @click="showOpeningDetails = !showOpeningDetails">
            {{ showOpeningDetails ? '收起补充资料' : '填写金额、批号等补充资料' }}
          </ElButton>
        </div>
        <template v-if="formKind === 'openingImport'">
          <p>仅物资名称、单位和实盘数量必填，其余 17 列（分类、管理方式、批号、有效期、金额、CAS号等）均选填，信息不全可留空或删列导入。</p>
          <ElButton v-if="cap('export')" :icon="Download" @click="downloadOpeningTemplate">下载期初盘库模板</ElButton>
        </template>
        <template v-else-if="formKind === 'catalogImport'">
          <ElButton v-if="cap('export')" :icon="Download" @click="download('/catalog/template', '物资信息模板.xlsx')">下载导入模板</ElButton>
        </template>
        <p v-if="formKind === 'adjustment' && form.adjustKind === 'inventory'" class="native-pre">
          {{ context._stockSnapshot ? `账面数量：${formatScaled(context._stockSnapshot.qtyM)}；请输入实盘数量，差异方向和数量由系统计算。` : '请从库存批次明细进入调整后再登记盘点差异。' }}
          盘点期间库存有变化时会拒绝提交，需刷新后重新核对；无差异目前不生成盘点记录。差异金额须按实际核定，金额未知时不要填零冒充。
        </p>
        <div class="native-tools-form" :class="{ 'native-tools-form-4col': formKind === 'catalog', 'native-tools-form-2col': !['catalog', 'openingItem'].includes(formKind) }">
          <ElFormItem
            v-for="field in fields"
            v-show="formKind !== 'catalog' || field.required || wideForms || showCatalogDetails"
            :key="field.key"
            :label="field.label"
            :required="field.required"
            :class="{
              wide: (field.kind === 'textarea' || field.kind === 'file') && !(formKind === 'catalog' && ['traceability', 'remark', 'reason'].includes(field.key)),
              'span-2': formKind === 'catalog' && ['traceability', 'remark', 'reason'].includes(field.key),
              'span-4': formKind === 'catalog' && field.key === 'remark' && !form.id,
            }"
          >
            <ElSelect
              v-if="field.kind === 'select'"
              v-model="form[field.key]"
              filterable
              clearable
              :remote="field.key === 'catalogId' && ['openingItem', 'adjustment', 'barcodeBind'].includes(formKind)"
              :remote-method="field.key === 'catalogId' ? searchFormCatalog : undefined"
              :loading="field.key === 'catalogId' && optionsLoading"
              :disabled="blocked || (field.key !== 'catalogId' && optionsLoading) || Boolean(optionsError)"
              :aria-label="field.label"
              ><ElOption
                v-for="option in field.options"
                :key="String(option.value)"
                :label="option.label"
                :value="option.value"
            /></ElSelect>
            <ElAutocomplete
              v-else-if="field.kind === 'location'"
              v-model="form[field.key]"
              :fetch-suggestions="suggestLocations"
              clearable
              placeholder="选择或直接输入位置（如：试剂柜 A / 第二层）"
              style="width: 100%"
              :disabled="blocked || optionsLoading || Boolean(optionsError)"
              :aria-label="field.label"
            />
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
            <LabosFilePicker
              v-else-if="field.kind === 'file'"
              label="选择 Excel .xlsx"
              accept=".xlsx"
              :file-name="file?.name"
              :disabled="blocked"
              @change="selectImportFile"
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
              :rows="2"
              :maxlength="field.max || 2000"
              :placeholder="field.placeholder"
              :disabled="blocked"
              :aria-label="field.label"
            />
          </ElFormItem>
        </div>
        <div v-if="formKind === 'catalog'" style="margin: 12px 0">
          <MaterialImagePanel
            v-if="form.id"
            :catalog-id="form.id"
            :name="form.name"
            :spec="form.spec"
            :material-type="form.materialType"
            :editable="cap('manageCatalog')"
            title="物资照片（存于部署主机，支持同品名规格通用或厂家专属）"
          />
          <p v-else class="labos-count">保存新物资后，可在编辑弹窗中上传或拍摄物资照片。</p>
        </div>
        <ElButton
          v-if="formKind === 'openingItem' && cap('manageLocation') && form.materialSource === 'catalog' && form.catalogId && openingRegionId(form)"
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
          v-if="form.kind === 'supplement' || formKind === 'closeOpening' || formKind === 'reopenOpening'"
          class="native-pre"
        >
          {{
            formKind === "closeOpening"
              ? "系统管理员、实验室主任和物资管理员可重新开启期初。关闭期间仍可按原因补录。"
              : formKind === "reopenOpening" ? "重新开启后，物资管理员可继续登记期初库存；操作及原因将记录在审计日志中。" : form.reason
          }}
        </p>
        <p v-if="formError" class="labos-session-error native-pre" role="alert">
          {{ formError }}
        </p>
        <div v-if="uncertain" class="labos-error-state" role="alert">
          <p>提交结果待确认，输入已锁定。</p>
          <ElButton :icon="Refresh" :disabled="busy" @click="load()"
            >读取最新状态</ElButton
          ><ElButton
            v-if="pending?.idempotent"
            :icon="RefreshRight"
            :loading="busy"
            @click="retry"
            >原请求重试</ElButton
          ><template v-if="checkedUnknown"
            ><p v-if="formKind === 'physicalOpening' && openingReview">
              所选实物 #{{ openingReview.id }} · 服务器版本 {{ openingReview.version }} ·
              开封日期：{{ openingReview.openedDate || '未登记' }} · 效期：{{ openingReview.openedExpiry || '未登记' }}
            </p><ul v-else>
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
            :disabled="uncertain || optionsLoading || Boolean(optionsError) || (importForm && !file)"
            >{{
              importForm ? '导入' : /Delete|closeOpening|reopenOpening/.test(formKind) ? "确认执行" : "保存"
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
      <div class="labos-table"><ArtTable :data="barcodeRows" :columns="barcodeColumns" :show-table-header="false" border empty-height="auto" column-settings-key="material-package-codes">
        <template #actions="{ row }"><ElButton v-if="cap('manageCatalog')" link type="danger" :disabled="blocked" @click="openForm('barcodeDelete', row, '解绑包装码')">解绑</ElButton></template>
      </ArtTable></div>
    </ElDialog>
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
    <ElDialog v-model="borrowLabelVisible" title="生成手机扫码标签" width="min(620px, calc(100% - 24px))" :close-on-click-modal="false">
      <p>扫码可查看物品、申请领用或办理归还。无账号领用仍需负责人确认发放，不会自动出库。</p>
      <ElAlert type="warning" :closable="false" title="手机摄像头需要可信 HTTPS。请在服务器托盘“设置”中配置证书，并填写证书对应的手机访问地址；不要暴露到公网。" />
      <ElForm label-position="top" @submit.prevent="createBorrowLabel"><ElFormItem><ElCheckbox v-model="borrowLabelAllowGuest" :disabled="Boolean(borrowLabelTarget?.row.publicBorrowEnabled)">允许无账号领用申请（仅对可归还工具启用）</ElCheckbox></ElFormItem><p v-if="borrowLabelTarget?.row.publicBorrowEnabled">该物品已开放无账号领用；如需关闭，请先停用扫码标签。</p><ElFormItem label="手机可访问的系统地址" required><ElInput v-model="borrowLabelBase" aria-label="手机可访问的系统地址" placeholder="例如 https://lab.example.com:8443" /></ElFormItem><p v-if="meta?.mobileBaseUrl">已按服务器 HTTPS 设置预填。使用公开 CA 证书时，手机不用安装证书。</p>
        <p v-if="borrowLabelError" role="alert" class="labos-error">{{ borrowLabelError }}</p>
        <ElButton native-type="submit" type="primary" :loading="borrowLabelBusy" :disabled="borrowLabelBusy">启用并打开标签</ElButton><ElButton :disabled="borrowLabelBusy" @click="useLegacyLabel">使用原系统标签</ElButton><ElButton :disabled="borrowLabelBusy" @click="borrowLabelVisible=false">取消</ElButton>
      </ElForm>
    </ElDialog>
    <ElDialog
      v-model="labelVisible"
      :before-close="closeLabels"
      title="标签与打印"
      width="min(900px, calc(100% - 24px))"
      :close-on-click-modal="false"
      destroy-on-close
      ><MaterialLabels ref="labelEditor" :rows="labelSelection" compact
    /></ElDialog>
    <ElDialog v-model="unitTraceVisible" :title="`单件 ${unitTraceCode} 流水`" width="min(900px, calc(100% - 24px))">
      <p v-if="!unitTraceRows.length">暂无流水</p><ul><li v-for="event in unitTraceRows" :key="event.id">{{ event.createdAt }} · {{ event.actorName }} · {{ event.source }} · {{ event.state }} · 流水 #{{ event.movementId }} · {{ event.locationAtMovement || '历史位置未记录' }}</li></ul><template v-if="unitIncidentRows.length"><h3>异常记录</h3><ul><li v-for="event in unitIncidentRows" :key="event.id">关联单据 #{{ event.issueId }} · 顺序 {{ event.sequence }} · {{ incidentName(event.kind) }} · {{ event.actorName }} · {{ event.reason || '—' }}</li></ul></template>
    </ElDialog>
    <ElDialog v-model="scanReturnOpen" title="选择原出库单" width="min(460px, calc(100% - 24px))" class="labos-fit-dialog">
      <ul class="scan-return-list">
        <li v-for="option in scanReturnOptions" :key="option.issueId">
          <ElButton @click="scanReturn(option)">
            <strong v-if="option.pending">核对待确认归还 #{{ option.issueId }}</strong>
            <template v-else>
              <strong>原领用单 #{{ option.issueId }}</strong>
              <span>{{ option.recipient }} · {{ String(option.processedAt || '').slice(0, 10) }}</span>
              <span>待退 {{ formatScaled(option.remainingQtyM) }} {{ scanResult?.catalog.unit }}</span>
            </template>
          </ElButton>
        </li>
      </ul>
    </ElDialog>
    <MaterialScanner v-model="scanner" @scanned="scanned" />
  </section>
</template>

<script setup lang="ts">
import { computed, inject, onBeforeUnmount, reactive, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
  ArrowDown,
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
import { defineAsyncComponent, shallowRef } from "vue";
const MaterialReturnForm = defineAsyncComponent(() => import("@/components/labos/MaterialReturnForm.vue"));
import LabosRowMenu from "@/components/labos/LabosRowMenu.vue";
import LabosFilePicker from "@/components/labos/LabosFilePicker.vue";
const MaterialLabels = defineAsyncComponent(() => import("@/components/labos/MaterialLabels.vue"));
import { allRows, getCatalog, getMeta, queryString, type Meta, type Query } from "@/api/materials";
import {
  materialApi,
  resolveMaterialLabel,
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
import { formatScaled, LabosError, request, requestBlob, secureId } from "@/api/labos-client";
const MaterialWatchPanel = defineAsyncComponent(() => import('@/components/labos/MaterialWatchPanel.vue'));
const MaterialStorageConfigPanel = defineAsyncComponent(() => import('@/components/labos/MaterialStorageConfigPanel.vue'));
const MaterialPlaceRuleDialog = defineAsyncComponent(() => import('@/components/labos/MaterialPlaceRuleDialog.vue'));
const MaterialImagePanel = defineAsyncComponent(() => import('@/components/labos/MaterialImagePanel.vue'));
import { createCabinetFromTemplate, listCabinetTypes, type CabinetType } from "@/api/storage-recommend";
import { mobileMaterialLabel, pendingReturnsForStock } from "@/api/material-workbench";
import { useUserStore } from "@/store/modules/user";
import { useMediaQuery } from "@vueuse/core";
import { useUnsavedChanges } from "@/composables/useUnsavedChanges";
import type { ColumnOption } from "@/types/component";
const route = useRoute(),
  router = useRouter();
const user = useUserStore();
const wideForms = useMediaQuery('(min-width: 1001px)');
const tabGroups = [
  { key: "archive", label: "物资档案", items: [
    { key: "catalog", label: "物资维护", description: "维护物资名称、规格和单位，用于申报选料、验收入库及库存台账。" },
    { key: "batches", label: "批次维护", description: "按批次维护有效期、存放位置和标签，供库存台账、领用和扫码查询。" },
    { key: "units", label: "单件", description: "查看逐件管理物资的单件码、状态和流转历史，用于扫码发放和归还。" },
  ] },
  { key: "stock", label: "库存操作", items: [
    { key: "openings", label: "期初 / 补录", description: "登记启用前已有库存或事后补录，过账后进入库存台账。" },
    { key: "adjustments", label: "库存调整", description: "处理盘点差异和库存调整，过账后同步台账并记录流水。" },
    { key: "movements", label: "流水", description: "追查入库、领用、归还和调整的时间、数量及来源，不在这里改库存。" },
  ] },
  { key: "settings", label: "基础设置", items: [
    { key: "categories", label: "物资分类", description: "区分试剂、耗材、办公等大类，用于建档与台账筛选。" },
    { key: "regions", label: "归属区域", description: "区分使用科室或检测室（如理化、质谱），用于申报与库存隔离。" },
    { key: "suppliers", label: "供应商", description: "维护供货厂家/供应商名单，供物资档案与到货验收选用。" },
    { key: "places", label: "存放库位", description: "维护物理存放位置（建议“房间 / 柜号 / 层位”），用于入库与调位置。" },
    { key: "numbering", label: "单号规则", description: "设置物资编码与各类单据号的自动生成格式，不改已有历史编号。" },
  ] },
  { key: "tools", label: "工具与历史", items: [
    { key: "scan", label: "扫码", description: "扫描物资或单件标签，查看位置、领用或办理归还。" },
    { key: "labels", label: "标签模板", description: "设置标签尺寸和版式，供库存及验收历史打印使用。" },
    { key: "legacy", label: "历史台账", description: "查看接续前的旧库存和业务记录，不计入当前库存。" },
  ] },
];
const tabs = tabGroups.flatMap(group => group.items);
const mode = computed(() => {
  const value = String(route.query.mode || route.query.tab || "catalog");
  return tabs.some((t) => t.key === value) ? value : "catalog";
});
const activeGroup = computed(() => tabGroups.find(group => group.items.some(item => item.key === mode.value))?.key || "archive");
const visibleTabs = computed(() => tabGroups.find(group => group.key === activeGroup.value)?.items || []);
const meta = ref<Meta>(),
  rows = shallowRef<Row[]>([]),
  placeParentId = ref<number | null>(null),
  placeLevelFilter = ref<string>("all"),
  total = ref(0),
  loading = ref(false),
  busy = ref(false),
  preparing = ref(false),
  error = ref(""),
  notice = ref(""),
  query = ref(""),
  appliedQuery = ref(""),
  status = ref(""),
  page = ref(1),
  size = ref(10);
const categories = computed(() => meta.value?.categories ?? []),
  regions = computed(() => meta.value?.regions ?? []),
  suppliers = ref<Row[]>([]),
  catalog = ref<Row[]>([]),
  places = ref<Row[]>([]),
  document = ref<Row>(),
  selection = ref<Row[]>([]);
const optionsLoading = ref(false), optionsError = ref("");
const watchOpen = ref(route.query.watch === '1');
watch(() => route.query.watch, value => { if (value === '1') watchOpen.value = true });
const showCatalogDetails = ref(false);
const showOpeningDetails = ref(false);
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
const borrowLabelVisible = ref(false), borrowLabelBusy = ref(false), borrowLabelBase = ref(''), borrowLabelError = ref(''), borrowLabelAllowGuest = ref(false), borrowLabelTarget = ref<{row: Row; kind: 'stock' | 'unit'} | null>(null);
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
const openingList = ref<{ title: string; items: Row[]; writable: boolean }>();
const openingColumns = computed<ColumnOption[]>(() => [
  { prop: 'identifier', label: '批号 / 单件号', minWidth: 157, useSlot: true, className: 'labos-name-cell' },
  { prop: 'openedDate', label: '开封日期', minWidth: 112 },
  { prop: 'openedExpiry', label: '开封后有效期（原文）', minWidth: 160 },
  ...(openingList.value?.writable ? [{ prop: 'actions', label: '操作', width: 100, useSlot: true, className: 'labos-action-cell' }] : [])
]);
const barcodeColumns: ColumnOption[] = [
  { prop: 'code', label: '条码' },
  { prop: 'actions', label: '操作', width: 90, useSlot: true, className: 'labos-action-cell' }
];
const openingReview = ref<Row>();

async function showOpeningItems(master: Row) {
  if (blocked.value) return;
  if (!Number.isSafeInteger(master.id) || master.id < 1) { error.value = "物资编号无效，请重新查询。"; return; }
  const view = ticket;
  preparing.value = true;
  error.value = "";
  try {
    const groups = await materialApi<{ batches: Row[]; units: Row[] }>(`/catalog/${master.id}/opening-items`);
    if (!alive || view !== ticket) return;
    const items = (["batches", "units"] as const).flatMap(scope => groups[scope].map(row => {
      if (row.catalogId !== master.id || !Number.isSafeInteger(row.id) || row.id < 1 || !Number.isSafeInteger(row.version) || row.version < 1)
        throw Error("实物身份或版本无效，请重新查询。");
      return { ...row, scope };
    }));
    const perms = user.info.buttons || [];
    openingList.value = { title: `${master.name}（${master.code}）· 选择实物`, items,
      writable: perms.includes("*") || perms.includes("materials.opening.write") };
  } catch (caught) {
    if (alive && view === ticket) error.value = (caught as Error).message;
  } finally { preparing.value = false; }
}
function editPhysicalOpening(row: Row) {
  if (!openingList.value?.writable || blocked.value) return;
  openingList.value = undefined;
  openingReview.value = undefined;
  openForm("physicalOpening", row, `开封登记 · ${row.scope === 'units' ? '单件' : '批次'} ${row.identifier || '无批号'} · #${row.id} · v${row.version}`);
}
function physicalOpeningPath() {
  return `/stock/${context.value.scope}/${context.value.id}/opening`;
}
const pendingScan = inject<ReturnType<typeof ref<string>>>("labos-pending-scan");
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
            "区域",
            stock.regionName ||
              regions.value.find((row) => row.id === stock.regionId)?.name,
          ],
          ["厂家", stock.manufacturer],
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
            ({ in_stock: "在库", issued: "已出库", damaged: "损坏", lost: "丢失／报废", void: "已作废" } as Row)[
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
const importForm = computed(() => ["openingImport", "catalogImport"].includes(formKind.value));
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
        suppliers: cap("manageSuppliers"),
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
  total: mode.value === "places" ? filteredPlaces.value.length : total.value,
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
    label: "物资名称",
    minWidth: 96,
    useSlot: true,
    className: 'labos-name-cell',
  };
  const qty = {
    prop: "qtyM",
    label: "数量",
    width: 52,
    useSlot: true,
    align: "right" as const,
  };
  const amount = {
    prop: "amountCents",
    label: "金额（元）",
    width: 80,
    useSlot: true,
    align: "right" as const,
  };
  const actions = {
    prop: "actions",
    label: "操作",
    width: mode.value === "places" ? 276 : 202,
    useSlot: true,
    className: 'labos-action-cell',
  };
  const spec = { prop: 'spec', label: '规格', minWidth: 110, showOverflowTooltip: true, formatter: (row: Row) => row.spec || '—' };
  const unit = { prop: 'unit', label: '单位', width: 68 };
  const code = { prop: 'code', label: '物资编码', minWidth: 92, formatter: (row: Row) => row.catalogCode || row.snapshot?.code || row.code || '—' };
  const region = { prop: 'regionName', label: '区域', minWidth: 60 };
  const place = { prop: 'location', label: '位置', minWidth: 80, showOverflowTooltip: true, formatter: (row: Row) => row.location || '—' };
  const manufacturer = { prop: 'manufacturer', label: '厂家', minWidth: 64, formatter: (row: Row) => row.manufacturer || '—' };
  const batch = { prop: 'batch', label: '批次', minWidth: 80, formatter: (row: Row) => row.batch || '—' };
  const expiry = { prop: 'expiryDate', label: '有效期', width: 90, className: 'labos-date-cell', formatter: (row: Row) => row.expiryDate || '—' };
  if (mode.value === "numbering")
    return [
      { prop: "label", label: "类型", minWidth: 150 },
      { prop: "rule", label: "规则", minWidth: 320, useSlot: true },
      { prop: "nextSequence", label: "下一序号", minWidth: 130, align: "center" as const },
      { ...actions, width: undefined, minWidth: 130 },
    ];
  if (mode.value === "places")
    return [
      { prop: "path", label: "库位路径", minWidth: 220, useSlot: true },
      {
        prop: "placeLevel",
        label: "分类",
        minWidth: 96,
        align: "center" as const,
        formatter: (row: Row) =>
          row.nodeKind && row.nodeKind !== "unspecified"
            ? row.nodeKindLabel || placeLevelLabel(placeDepth(row))
            : placeLevelLabel(placeDepth(row)),
      },
      {
        prop: "ruleSummary",
        label: "存放规则",
        minWidth: 185,
        formatter: (row: Row) => {
          const parts: string[] = []
          if (row.ruleStateLabel) parts.push(row.ruleStateLabel)
          if (row.isRestricted) parts.push('专柜')
          if (row.isQuarantine) parts.push('暂存')
          if (row.cabinetTypeName) parts.push(row.cabinetTypeName)
          return parts.join(' · ') || (row.hasRule ? '已配规则' : '未设规则')
        },
      },
      {
        prop: "environment",
        label: "温湿度要求",
        minWidth: 150,
        formatter: (row: Row) => {
          const t = row.tempMin != null || row.tempMax != null ? `${row.tempMin ?? ''}~${row.tempMax ?? ''}℃` : ''
          const h = row.humidityMin != null || row.humidityMax != null ? `${row.humidityMin ?? ''}~${row.humidityMax ?? ''}%` : ''
          return [t, h].filter(Boolean).join(' / ') || '未设限值'
        },
      },
      {
        prop: "active",
        label: "启用",
        minWidth: 78,
        align: "center" as const,
        formatter: (row: Row) => (row.active ? "是" : "否"),
      },
      { ...actions, width: undefined, minWidth: 268 },
    ];
  if (mode.value === "categories" || mode.value === "regions" || mode.value === "suppliers")
    return [
      { prop: "name", label: "名称", minWidth: mode.value === "categories" ? 210 : 240 },
      ...(mode.value === "categories"
        ? [
            {
              prop: "ledgerType",
              label: "所属台账",
              minWidth: 150,
              formatter: (row: Row) =>
                row.ledgerType === "office" ? "办公劳保台账" : "试剂耗材台账",
            },
            {
              prop: "profile",
              label: "字段类型",
              minWidth: 120,
              align: "center" as const,
              formatter: (row: Row) =>
                row.profile === "chemical" ? "化学试剂" : "通用",
            },
          ]
        : []),
      ...(mode.value === "regions"
        ? [
            {
              prop: "environment",
              label: "温湿度要求",
              minWidth: 200,
              formatter: (row: Row) => {
                const t = row.tempMin != null || row.tempMax != null ? `${row.tempMin ?? ''}~${row.tempMax ?? ''}℃` : ''
                const h = row.humidityMin != null || row.humidityMax != null ? `${row.humidityMin ?? ''}~${row.humidityMax ?? ''}%` : ''
                return [t, h].filter(Boolean).join(' / ') || '未设限值'
              },
            },
          ]
        : []),
      { ...actions, width: undefined, minWidth: mode.value === "categories" ? 190 : 170 },
    ];
  if (mode.value === "catalog")
    return [
      { ...name, minWidth: 168 },
      { ...code, minWidth: 175 },
      { ...spec, minWidth: 138 },
      { ...unit, width: undefined, minWidth: 76, align: "center" as const },
      { prop: "categoryName", label: "分类", minWidth: 112, align: "center" as const },
      {
        prop: "active",
        label: "启用",
        minWidth: 76,
        align: "center" as const,
        formatter: (row: Row) => (row.active ? "是" : "否"),
      },
      { ...actions, width: undefined, minWidth: 205 },
    ];
  if (mode.value === "openings" && !document.value)
    return [
      { ...name, label: '单据名称', minWidth: 180 },
      { prop: 'no', label: '单号', minWidth: 132 },
      { prop: "date", label: "日期", minWidth: 122 },
      {
        prop: "kind",
        label: "类型",
        minWidth: 86,
        align: "center" as const,
        formatter: (r: Row) => (r.kind === "supplement" ? "补录" : "期初"),
      },
      { prop: "status", label: "状态", minWidth: 94, align: "center" as const, useSlot: true },
      { prop: "itemCount", label: "明细数", minWidth: 88, align: "center" as const },
      { ...actions, width: undefined, minWidth: 104 },
    ];
  if (mode.value === "openings")
    return [
      name, code, spec,
      { prop: 'categoryName', label: '分类', minWidth: 72, formatter: (r: Row) => r.categoryName || '—' },
      manufacturer, { ...qty, label: '实盘量', width: 60 }, unit, region,
      { prop: 'warehouseName', label: '仓库', minWidth: 82, formatter: (r: Row) => r.warehouseName || meta.value?.warehouses?.find((w: Row) => w.code === r.warehouse)?.name || r.warehouse || '—' },
      batch, expiry, place,
      ...(cap('viewAmount') ? [amount] : []),
      { ...actions, width: 102 },
    ];
  if (mode.value === "legacy")
    return [
      name,
      code,
      { prop: "category", label: "分类", minWidth: 120 },
      { prop: "owner", label: "负责人", minWidth: 100 },
      { prop: "status", label: "状态", minWidth: 100 },
      { ...actions, width: 84 },
    ];
  if (mode.value === "units")
    return [
      { type: "selection", width: 45 },
      name, { prop: 'code', label: '单件码', minWidth: 142 }, spec, unit, manufacturer,
      { prop: "status", label: "状态", minWidth: 70, useSlot: true },
      region, batch, expiry, place,
      { ...actions, width: 182 },
    ];
  if (mode.value === 'batches')
    return [name, code, spec, qty, unit, ...(cap('viewAmount') ? [amount] : []), region, manufacturer, batch, expiry, place, { ...actions, width: 212 }];
  return [
    name, code,
    ...(mode.value === "movements" || mode.value === "adjustments"
      ? [
          {
            prop: "type",
            label: "类型",
            width: 76,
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
          { prop: "date", label: "日期", width: 104 },
        ]
      : []),
    qty, unit,
    ...(cap("viewAmount") ? [amount] : []),
    region, place,
    ...(mode.value === "movements" || mode.value === "adjustments"
      ? [{ prop: "reason", label: "原因", minWidth: 138, showOverflowTooltip: true }]
      : [actions]),
  ];
});
const scanColumns: ColumnOption[] = [
  { prop: "requestNo", label: "申报单", minWidth: 160 },
  { prop: "name", label: "物资", minWidth: 180 },
  { prop: "regionName", label: "区域", width: 120 },
  { prop: "actions", label: "操作", width: 150, useSlot: true },
];
const paths: Row = {
  catalog: "/catalog",
  categories: "/categories",
  regions: "/regions",
  suppliers: "/suppliers",
  places: "/storage-places",
  openings: "/openings",
  batches: "/stock/batches",
  units: "/stock/units",
  movements: "/stock/movements",
  adjustments: "/stock/movements",
};
function filters(): Query {
  const result: Query = {
    q: appliedQuery.value,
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
  if (mode.value === "batches") {
    result.detail = 1;
    if (typeof route.query.labelReceiptId === "string") result.receiptId = route.query.labelReceiptId;
    if (typeof route.query.manufacturer === "string") result.manufacturer = route.query.manufacturer;
  }
  if (mode.value === "units" && status.value) result.status = status.value;
  if (mode.value === "adjustments") result.type = "adjustment";
  if (mode.value === "catalog") result.active = "all";
  return result;
}
let localCacheKey = "";
let localCacheItems: Row[] = [];
let localCacheDoc: Row | undefined;
async function load(refreshMeta = true) {
  const current = ++ticket;
  openingList.value = undefined;
  const openingDetailId = mode.value === "openings" && /^[1-9]\d*$/.test(String(route.query.id || "")) ? String(route.query.id) : "";
  const isLocalMode = Boolean(openingDetailId) || ["numbering", "legacy"].includes(mode.value);
  const nextLocalKey = isLocalMode ? `${mode.value}|${openingDetailId}|${appliedQuery.value.trim().toLowerCase()}` : "";
  // Client-side pagination slices cached local datasets without refetching.
  if (!refreshMeta && isLocalMode && nextLocalKey === localCacheKey && meta.value) {
    document.value = localCacheDoc;
    rows.value = localCacheItems.slice((page.value - 1) * size.value, page.value * size.value);
    total.value = localCacheItems.length;
    selection.value = [];
    return;
  }
  loading.value = true;
  error.value = "";
  checkedUnknown.value = false;
  try {
    if (uncertain.value && formKind.value === "physicalOpening") {
      const latest = await materialApi(physicalOpeningPath());
      if (alive && current === ticket) { openingReview.value = latest; checkedUnknown.value = true; }
      return;
    }
    const m = !refreshMeta && meta.value ? meta.value : await getMeta();
    if (!alive || current !== ticket) return;
    let data: Row = { items: [], total: 0 },
      doc: Row | undefined;
    if (openingDetailId) {
      const found = await materialApi("/openings/" + openingDetailId);
      doc = found;
      data = { items: found.items, total: found.items.length };
    } else if (mode.value === "numbering") {
      const [numbers, unit] = await Promise.all([
        materialApi("/numbering-rules"),
        materialApi("/unit-label-rule"),
      ]);
      const allRules = [
        ...numbers.items,
        {
          kind: "unit",
          label: "单件",
          rule: { template: unit.template, padding: unit.padding, version: unit.version },
          nextSequence: "—",
        },
      ];
      const q = appliedQuery.value.trim().toLowerCase();
      const filtered = q
        ? allRules.filter(
            (r) =>
              String(r.label || "").toLowerCase().includes(q) ||
              String(r.rule?.template || "").toLowerCase().includes(q),
          )
        : allRules;
      data = { items: filtered, total: filtered.length };
    } else if (mode.value === "legacy") {
      const legacy = await request<Row[]>("/api/records?module=materials");
      data = { items: legacy, total: legacy.length };
    } else if (paths[mode.value])
      data = await materialQuery(paths[mode.value], filters());
    if (!alive || current !== ticket) return;
    meta.value = m;
    document.value = doc;
    if (isLocalMode) {
      localCacheKey = nextLocalKey;
      localCacheItems = data.items;
      localCacheDoc = doc;
    } else {
      localCacheKey = "";
      localCacheItems = [];
      localCacheDoc = undefined;
    }
    rows.value = isLocalMode
      ? data.items.slice((page.value - 1) * size.value, page.value * size.value)
      : data.items;
    total.value = data.total;
    selection.value = [];
    if (uncertain.value) checkedUnknown.value = true;
    if (mode.value === "catalog" && typeof route.query.id === "string" && !formKind.value && cap("manageCatalog")) {
      try {
        const row = await getCatalog(route.query.id);
        if (alive && current === ticket && !formKind.value) editCatalog(row);
      } catch (caught) {
        if (alive && current === ticket) error.value = (caught as Error).message;
      }
    }
    if (mode.value === "units" && route.query.action === "labels" && typeof route.query.receiptId === "string") {
      await allLabels();
      if (alive && current === ticket && labelVisible.value)
        await router.replace({ query: { ...route.query, action: undefined } });
    }
    if (
      mode.value === "batches" &&
      route.query.action &&
      !formKind.value &&
      rows.value.length === 1
    ) {
      if (route.query.action === "labels") {
        printBatchLabel(rows.value[0]);
        const query = { ...route.query }; delete query.action; delete query.labelReceiptId;
        await router.replace({ path: route.path, query });
      }
      if (route.query.action === "location" && cap("manageLocation"))
        await openLocation(rows.value[0]);
      if (route.query.action === "adjustment" && cap("adjustStock"))
        adjust(rows.value[0]);
      if (formKind.value) {
        const query = { ...route.query }; delete query.action;
        await router.replace({ path: route.path, query });
      }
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
function changeGroup(key: string | number) {
  const group = tabGroups.find(item => item.key === key);
  if (group && group.key !== activeGroup.value) navigate(group.items[0].key);
}
let noticeTimer: ReturnType<typeof setTimeout> | undefined;
watch(notice, (val) => {
  if (noticeTimer) clearTimeout(noticeTimer);
  if (val) {
    noticeTimer = setTimeout(() => {
      notice.value = "";
    }, 3000);
  }
});
function changeMode(key: string | number) {
  placeParentId.value = null;
  placeLevelFilter.value = "all";
  notice.value = "";
  if (key !== mode.value) navigate(String(key));
}
const placeById = computed(() => {
  const map = new Map<number, Row>();
  if (mode.value === "places") {
    for (const r of rows.value) map.set(r.id, r);
  }
  return map;
});
const childCountByParent = computed(() => {
  const counts = new Map<number, number>();
  if (mode.value === "places") {
    for (const r of rows.value) {
      if (r.parentId != null) counts.set(r.parentId, (counts.get(r.parentId) || 0) + 1);
    }
  }
  return counts;
});
function placeDepth(row: Row): number {
  let depth = 1;
  let cur = row.parentId ?? null;
  let guard = 0;
  while (cur !== null && guard++ < 16) {
    const parent = placeById.value.get(cur);
    if (!parent) break;
    depth++;
    cur = parent.parentId ?? null;
  }
  return depth;
}
function placeLevelLabel(depth: number): string {
  if (depth <= 1) return "房间";
  if (depth === 2) return "试剂柜";
  if (depth === 3) return "层位";
  return "格位";
}
const placeLevelOptions = computed(() => {
  const counts: Record<number, number> = {};
  for (const r of rows.value) {
    const d = Math.min(placeDepth(r), 4);
    counts[d] = (counts[d] || 0) + 1;
  }
  const opts = [
    { key: "all", label: "全部", count: rows.value.length },
    { key: "1", label: "房间", count: counts[1] || 0 },
    { key: "2", label: "试剂柜", count: counts[2] || 0 },
    { key: "3", label: "层位", count: counts[3] || 0 },
  ];
  if (counts[4]) opts.push({ key: "4", label: "格位", count: counts[4] });
  return opts;
});
function placeChildCount(id: number) {
  return childCountByParent.value.get(id) || 0;
}
const placeBreadcrumbs = computed(() => {
  const list: { id: number; name: string }[] = [];
  let cur = placeParentId.value;
  let guard = 0;
  while (cur !== null && guard++ < 16) {
    const found = placeById.value.get(cur);
    if (!found) break;
    list.unshift({ id: found.id, name: found.name });
    cur = found.parentId ?? null;
  }
  return list;
});
const filteredPlaces = computed(() => {
  if (mode.value !== "places") return rows.value;
  const q = appliedQuery.value.trim().toLowerCase();
  return rows.value
    .filter((r) => {
      if (placeParentId.value !== null && r.parentId !== placeParentId.value) return false;
      if (placeParentId.value === null && placeLevelFilter.value !== "all") {
        const d = Math.min(placeDepth(r), 4);
        if (String(d) !== placeLevelFilter.value) return false;
      }
      if (q && !String(r.path || r.name || "").toLowerCase().includes(q)) return false;
      return true;
    })
    .slice()
    .sort((a, b) => String(a.path || a.name || "").localeCompare(String(b.path || b.name || ""), "zh-CN"));
});
const displayedRows = computed(() => {
  if (mode.value !== "places") return rows.value;
  return filteredPlaces.value.slice((page.value - 1) * size.value, page.value * size.value);
});
watch([placeParentId, placeLevelFilter], () => {
  page.value = 1;
});
function search() {
  appliedQuery.value = query.value.trim();
  page.value = 1;
  void load(false);
}
function pageChange(value: number) {
  page.value = value;
  void load(false);
}
function sizeChange(value: number) {
  size.value = value;
  page.value = 1;
  void load(false);
}
const stateLabel = (value: string) =>
  (
    ({
      draft: "草稿",
      posted: "已入库",
      in_stock: "在库",
      issued: "已发放",
      damaged: "损坏待处理",
      lost: "丢失／报废",
      void: "已作废",
    }) as Row
  )[value] || value;
const today = () => new Date().toLocaleDateString("sv-SE");
async function download(path: string, name: string) {
  error.value = "";
  try {
    await materialDownload(path, name);
  } catch (caught) {
    error.value = (caught as Error).message;
  }
}
function downloadOpeningTemplate() {
  return download("/openings/template.xlsx", "期初盘库模板.xlsx");
}
function exportReport(type: string) {
  const names: Row = {
    stock: "库存报表.xlsx",
    issues: "领用报表.xlsx",
    requests: "申报验收历史.xlsx",
  };
  if (Object.hasOwn(names, type))
    download(
      "/export.xlsx?" + queryString({ type, q: appliedQuery.value }),
      names[type],
    );
}
function openForm(kind: string, row: Row, title: string) {
  if (blocked.value) return
  showCatalogDetails.value = false;
  showOpeningDetails.value = false;
  showCatalogDetails.value = kind === "catalog" && CATALOG_EXTRA_FIELDS.some((k) => Boolean(row[k]));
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
  optionsLoading.value = false;
  optionsError.value = "";
  if (["catalog", "openingItem", "adjustment", "barcodeBind", "place", "location"].includes(kind)) void loadFormOptions(kind);
}
let formCatalogTimer: ReturnType<typeof setTimeout> | undefined;
let formCatalogCtrl: AbortController | undefined;
function searchFormCatalog(q: string) {
  const generation = formGeneration;
  if (formCatalogTimer) clearTimeout(formCatalogTimer);
  formCatalogCtrl?.abort();
  formCatalogTimer = setTimeout(async () => {
    const ctrl = new AbortController();
    formCatalogCtrl = ctrl;
    optionsLoading.value = true;
    try {
      const data = await request<{ items: Row[] }>("/api/lab/materials/catalog?" + queryString({ q, active: "all", page: 1, pageSize: 50 }), { signal: ctrl.signal });
      if (alive && generation === formGeneration) catalog.value = data.items;
    } catch (caught) {
      if (alive && generation === formGeneration && !ctrl.signal.aborted) optionsError.value = (caught as Error).message;
    } finally {
      if (formCatalogCtrl === ctrl) formCatalogCtrl = undefined;
      if (alive && generation === formGeneration) optionsLoading.value = false;
    }
  }, q ? 250 : 0);
}
async function loadFormOptions(kind: string) {
  const generation = formGeneration;
  optionsLoading.value = true;
  optionsError.value = "";
  try {
    const [mastersData, suppliersData, storage] = await Promise.all([
      ["openingItem", "adjustment", "barcodeBind"].includes(kind)
        ? materialQuery("/catalog", { active: "all", page: 1, pageSize: 50 })
        : { items: [] as Row[] },
      kind === "catalog" ? allRows<Row>("/api/materials/suppliers", { active: "all" }) : [],
      kind === "place" || kind === "location" || kind === "openingItem" ? materialApi<{ items: Row[] }>("/storage-places") : { items: [] },
    ]);
    if (!alive || generation !== formGeneration) return;
    catalog.value = mastersData.items;
    suppliers.value = suppliersData;
    places.value = storage.items;
  } catch (caught) {
    if (alive && generation === formGeneration) optionsError.value = (caught as Error).message;
  } finally {
    if (alive && generation === formGeneration) optionsLoading.value = false;
  }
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
      { date: today(), title: meta.value?.openingClosed ? "存量补录" : "期初盘库" },
      meta.value?.openingClosed ? "新建存量补录单" : "新建期初单",
    );
  else if (key === "adjustments") adjust();
  else if (key === "places")
    openForm("place", { active: true, parentId: placeParentId.value ?? "" }, placeParentId.value ? "新建下级库位" : "新建库位");
  else
    openForm(
      key,
      key === "categories" ? { profile: "general", ledgerType: "reagent_consumable" } : {},
      "新增" + (key === "categories" ? "分类" : key === "suppliers" ? "供应商" : "区域"),
    );
}
async function openEnvironment(scope: 'regions' | 'storage-places', row: Row) {
  const current = ticket
  try { const values = await materialApi(`/${scope}/${row.id}/environment`); if (alive && current === ticket) openForm('environment', { ...values, id: row.id, scope }, `${row.name} · 温湿度限值`) }
  catch (caught) { if (alive && current === ticket) error.value = (caught as Error).message }
}
const isAdminUser = computed(() => Number(user.info?.userId) === 1 || (user.info?.roles || []).includes('admin'));
const storageConfigOpen = ref(false);
const placeRuleOpen = ref(false);
const placeRuleTargetId = ref<number | null>(null);
const templateDialogOpen = ref(false);
const templateError = ref('');
const cabinetTypeList = ref<CabinetType[]>([]);
const templateForm = reactive({
  parentId: null as number | null,
  name: '',
  cabinetTypeId: null as number | null,
  layerCount: '',
  defaultRegionId: null as number | null,
});
function openPlaceRule(row: Row) {
  placeRuleTargetId.value = Number(row.id);
  placeRuleOpen.value = true;
}
async function openTemplateCreate(preselect?: CabinetType) {
  templateError.value = '';
  templateForm.parentId = placeParentId.value;
  templateForm.name = '';
  templateForm.cabinetTypeId = preselect?.id ?? null;
  templateForm.layerCount = '';
  templateForm.defaultRegionId = null;
  try {
    const res = await listCabinetTypes('true');
    cabinetTypeList.value = res.items;
  } catch (e) {
    templateError.value = e instanceof Error ? e.message : '加载柜型失败';
  }
  templateDialogOpen.value = true;
}
function useCabinetTemplate(ct: CabinetType) {
  storageConfigOpen.value = false;
  void openTemplateCreate(ct);
}
async function submitTemplateCabinet() {
  if (!templateForm.name.trim() || !templateForm.cabinetTypeId) {
    templateError.value = '请填写试剂柜名称并选择柜型';
    return;
  }
  busy.value = true;
  templateError.value = '';
  try {
    let layerCount: number | null = null;
    if (templateForm.layerCount.trim()) {
      const n = Number(templateForm.layerCount);
      if (!Number.isInteger(n) || n < 1 || n > 20) {
        templateError.value = '层数覆盖须为 1~20 的整数';
        return;
      }
      layerCount = n;
    }
    await createCabinetFromTemplate({
      name: templateForm.name.trim(),
      parentId: templateForm.parentId || null,
      cabinetTypeId: templateForm.cabinetTypeId,
      layerCount,
      defaultRegionId: templateForm.defaultRegionId || null,
    });
    templateDialogOpen.value = false;
    notice.value = `已按柜型创建试剂柜「${templateForm.name.trim()}」`;
    await load();
  } catch (e) {
    templateError.value = e instanceof Error ? e.message : '创建失败';
  } finally {
    busy.value = false;
  }
}
async function openThresholds(row: Row) {
  const current = ticket
  try { const values = await materialApi(`/catalog/${row.id}/thresholds`); if (alive && current === ticket) openForm('thresholds', { ...values, minStock: values.minStockM == null ? '' : formatScaled(values.minStockM) }, `${row.name} · 库存预警`) }
  catch (caught) { if (alive && current === ticket) error.value = (caught as Error).message }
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
      _stockSnapshot: row.catalogId && Number.isSafeInteger(row.id) && Number.isSafeInteger(row.version) && Number.isSafeInteger(row.qtyM)
        ? { ...batchIdentity(row), manufacturer: row.manufacturer || "", id: row.id, version: row.version, qtyM: row.qtyM } : null,
      countedQuantity: "",
      direction: "increase",
      adjustKind: "adjustment",
      quantity: "",
      amount: "",
      date: today(),
      reason: "",
      unitCodes: "",
    },
    "库存调整",
  );
}
function countDifference(): bigint | null {
  if (formKind.value !== "adjustment" || form.adjustKind !== "inventory" || !context.value._stockSnapshot) return null;
  try {
    const text = decimalInput(form.countedQuantity, 3, "实盘数量", true), [whole, fraction = ""] = text.split(".");
    return BigInt(whole) * 1000n + BigInt(fraction.padEnd(3, "0")) - BigInt(context.value._stockSnapshot.qtyM);
  } catch { return null; }
}
function openingItem(row: Row = {}) {
  openForm(
    "openingItem",
    {
      ...row,
      materialSource: row.catalogId || !cap("manageCatalog") ? "catalog" : "basic",
      regionName: row.regionName || "",
      amountPending: row.amountPending ?? true,
      quantity: row.id ? formatScaled(row.qtyM) : "",
      amount:
        row.id && cap("viewAmount") && !row.amountPending ? formatScaled(row.amountCents, 100) : "",
      warehouse: row.warehouse || "MAIN",
    },
    row.id ? "编辑明细" : "添加明细",
  );
}
function openingRegionId(row: Row) {
  const name = String(row.regionName || "").trim().toLowerCase() || "默认区域";
  if (row.regionId && name === String(context.value.regionName || "").trim().toLowerCase())
    return row.regionId;
  return regions.value.find((region) => String(region.name).toLowerCase() === name)?.id;
}
function openingBatchIdentity(row: Row) {
  return batchIdentity({ ...row, regionId: openingRegionId(row) });
}
function suggestLocations(queryString: string, cb: (items: { value: string }[]) => void) {
  const q = (queryString || '').trim().toLowerCase()
  const items = places.value
    .filter((p) => p.effectiveActive && (!q || String(p.path || '').toLowerCase().includes(q)))
    .map((p) => ({ value: String(p.path) }))
  cb(items)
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
    key = openingBatchIdentity(form);
  const active = () =>
    alive &&
    current === locationTicket &&
    generation === formGeneration &&
    routePath === route.fullPath &&
    formKind.value === "openingItem" &&
    JSON.stringify(key) === JSON.stringify(openingBatchIdentity(form));
  try {
    if (!key.catalogId || !key.regionId)
      throw Error("先选择物资和区域。");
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
    formError.value = "";
    notice.value = "已读取该批次当前存放位置。";
  } catch (caught) {
    if (active()) formError.value = (caught as Error).message;
  }
}
function issue(row: Row, exactStock = false) {
  const stockId = row.status === "in_stock" ? row.stockId : exactStock ? row.id : undefined;
  router.push({
    path: "/materials/issues/new/workbench",
    query: {
      ...Object.fromEntries(
        Object.entries(batchIdentity(row)).map(([k, v]) => [k, String(v)]),
      ),
      ...(stockId ? { stockId: String(stockId) } : {}),
      ...(row.status === "in_stock" ? { unitCode: row.code } : {}),
    },
  });
}
const scanReturnOpen = ref(false);
let resolvedScan: { scanCode: string } | { labelKind: string; labelCode: string } | undefined;
const scanReturnTarget = computed(() => {
  const { action, returnIssue, returnStock, returnUnit } = route.query;
  if (mode.value !== "scan" || action !== "return" || !cap("adjustStock") ||
      typeof returnIssue !== "string" || typeof returnStock !== "string") return;
  return { issueId: returnIssue, stockId: returnStock, unitCode: typeof returnUnit === "string" ? returnUnit : undefined };
});
const scanReturnOptions = computed<Row[]>(() => {
  const result = scanResult.value;
  if (!result || !cap('adjustStock') || result.ambiguousStock) return [];
  const pending = pendingReturnsForStock(user.info.userId, result.batch?.id, result.unit?.code);
  return pending.length ? pending : result.returnOptions || [];
});
function beginScanReturn() {
  const options = scanReturnOptions.value;
  if (options?.length === 1) scanReturn(options[0]);
  else if (options?.length) scanReturnOpen.value = true;
}
function offerScanReturn() {
  if (route.query.action !== "return") return;
  if (scanReturnOptions.value.length) beginScanReturn();
  else notice.value = "该标签目前没有可办理的归还，请重新核对实物状态。";
}
function scanReturn(option: Row) {
  const result = scanResult.value;
  if (blocked.value || !result || !resolvedScan || !scanReturnOptions.value.includes(option)) return;
  scanReturnOpen.value = false;
  notice.value = "";
  // Keep the selected original and batch in the scan URL for refresh and reopen.
  void router.replace({ query: { mode: "scan", ...resolvedScan, action: "return", returnIssue: String(option.issueId),
    returnStock: String(option.stockId), returnUnit: result.unit?.code } });
}
function closeScanReturn() {
  const { scanCode, labelKind, labelCode } = route.query;
  void router.replace({ query: { mode: "scan", scanCode, labelKind, labelCode } });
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
    issue(result.unit || result.batch, Boolean(result.exactStock));
  }
}
function openImport(opening: boolean) {
  openForm(
    opening ? "openingImport" : "catalogImport",
    {},
    opening ? "追加导入明细" : "导入物资信息",
  );
}
function selectImportFile(event: Event) {
  const selected = (event.target as HTMLInputElement).files?.[0];
  file.value = undefined;
  formError.value = "";
  if (!selected) return;
  if (!/\.xlsx$/i.test(selected.name)) { formError.value = "请选择 .xlsx 文件。"; return; }
  file.value = selected;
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
function borrowBase(value: string) {
  let url: URL;try{url=new URL(value.trim())}catch{throw new Error('请填写有效的手机访问地址，例如 http://192.168.1.10:8088。')}
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash || !['', '/'].includes(url.pathname) || !url.hostname || ['localhost', '127.0.0.1', '0.0.0.0', '[::1]', '::1'].includes(url.hostname.toLowerCase())) throw new Error('请填写手机可访问的 HTTP/HTTPS 站点根地址，不能使用本机回环地址。');
  return url.origin;
}
function openBorrowLabel(row: Row, kind: 'stock' | 'unit') {
  if (blocked.value) return;
  borrowLabelTarget.value = {row,kind};borrowLabelError.value = '';borrowLabelAllowGuest.value = Boolean(row.publicBorrowEnabled);
  // A current server HTTPS setting supersedes stale browser-local addresses after a host change.
  let fallback = location.origin;try { fallback = localStorage.getItem('labos.publicBorrowBase') || fallback } catch { /* private mode */ }
  try { borrowLabelBase.value = meta.value?.mobileBaseUrl ? borrowBase(meta.value.mobileBaseUrl) : fallback } catch { borrowLabelBase.value = fallback }
  borrowLabelVisible.value = true;
}
function useLegacyLabel(){const target=borrowLabelTarget.value;if(!target||borrowLabelBusy.value)return;borrowLabelVisible.value=false;labels([target.row],target.kind==='stock')}
async function createBorrowLabel() {
  if (borrowLabelBusy.value || !borrowLabelTarget.value) return;
  borrowLabelBusy.value = true;borrowLabelError.value = '';
  try {
    const base=borrowBase(borrowLabelBase.value), target=borrowLabelTarget.value;
    const data=await request<{kind: string; code: string}>('/api/lab/materials/guest-borrows/labels/prepare',{method:'POST',body:JSON.stringify({kind:target.kind,id:target.row.id,allowGuest:borrowLabelAllowGuest.value})});
    try{localStorage.setItem('labos.publicBorrowBase',base)}catch{ /* ignore storage access errors */ }
    target.row.publicScanEnabled = true;target.row.publicBorrowEnabled = Boolean(target.row.publicBorrowEnabled || borrowLabelAllowGuest.value);borrowLabelVisible.value=false;
    labels([{...target.row, qrPayload:`${base}/#/borrow/${data.kind}/${data.code}`}],target.kind === 'stock');
  } catch(caught) { borrowLabelError.value = caught instanceof Error ? caught.message : '生成失败。'; }
  finally {borrowLabelBusy.value=false;}
}
async function revokeBorrowLabel(row: Row, kind: 'stock' | 'unit') {
  if (blocked.value || !window.confirm('停用后旧标签不能再发起申请；已提交申请和归还凭证仍可使用。确定停用？')) return;
  try { await request('/api/lab/materials/guest-borrows/labels/revoke',{method:'POST',body:JSON.stringify({kind,id:row.id})});row.publicBorrowEnabled=false;row.publicScanEnabled=false;notice.value='手机扫码标签已停用。' }
  catch(caught) { error.value=caught instanceof Error?caught.message:'停用失败。' }
}
function printBatchLabel(row: Row) {
  const qrPayload = "LABOS-STOCK:2:" + JSON.stringify({ stockId: row.id, catalogId: row.catalogId, catalogCode: row.code });
  labels([{ ...row, catalogCode: row.code, qrPayload, suggestedCopies: route.query.copies }], true);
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
    const printable = route.query.action === "labels" ? value.filter(row => row.status !== "void") : value;
    if (!printable.length) throw Error("没有可打印的单件标签。");
    if (printable.length > 1000) throw Error("每次最多打印1000件，请缩小筛选。");
    labels(printable);
  } catch (caught) {
    if (active()) error.value = (caught as Error).message;
  }
}
const unitTraceVisible = ref(false), unitTraceCode = ref(''), unitTraceRows = ref<Row[]>([]), unitIncidentRows = ref<Row[]>([])
const incidentName = (kind: string) => ({return:'归还',damage:'损坏',loss:'丢失',repair:'维修归还',writeoff:'报废',found:'找回入库'} as Row)[kind] || kind
async function showUnitTrace(row: Row) {
  const current = ticket, routePath = route.fullPath
  try { const data = await request<Row>(`/api/lab/materials/stock/units/${Number(row.id)}/movements`)
    if (!alive || current !== ticket || routePath !== route.fullPath) return
    unitTraceCode.value = data.unit.code; unitTraceRows.value = data.items; unitIncidentRows.value = data.incidents || []; unitTraceVisible.value = true
  } catch (caught) { if (alive && current === ticket) error.value = (caught as Error).message }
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
  try {
    const blob = await requestBlob("/api/files/" + row.id + "/download");
    const url = URL.createObjectURL(blob),
      a = window.document.createElement("a");
    a.href = url;
    a.download = row.original_name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : "附件下载失败。";
  }
}
async function resolve(value: string) {
  if (!value.trim()) return;
  const mobile=mobileMaterialLabel(value);
  if(mobile){await router.replace({query:{mode:'scan',labelKind:mobile.kind,labelCode:mobile.code}});return;}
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
  resolvedScan = undefined;
  scanReturnOpen.value = false;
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
    resolvedScan = { scanCode: value };
    error.value = "";
    offerScanReturn();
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
    const mobile=mobileMaterialLabel(value);
    if(mobile){
      if(mobile.kind!=="unit"){formError.value="请选择单件工具标签，批次标签不能指定单件。";return;}
      const generation=formGeneration, view=ticket;
      try{const item=await request<Row>(`/api/lab/public-borrow/items/unit/${mobile.code}`);if(!alive||generation!==formGeneration||view!==ticket||!unitScanning.value)return;value=String(item.unitCode || '');if(!value)throw new Error('单件标签不可用。');}
      catch(caught){formError.value=caught instanceof Error?caught.message:'读取单件标签失败。';return;}
    }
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
  placeholder?: string;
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
const CATALOG_EXTRA_FIELDS = ["casNumber", "purity", "storageConditions", "sdsUrl", "certificateNo", "standardValue", "standardValueUnit", "uncertainty", "traceability"];
function isCatalogExtraField(key: string) {
  return CATALOG_EXTRA_FIELDS.includes(key);
}
const reason = () => input("reason", "原因", true, "textarea");
const fields = computed<Field[]>(() => {
  const kind = formKind.value;
  if (kind === "catalog")
    return [
      input("name", "物资名称", true),
      input("spec", "规格", true),
      input("unit", "单位", true),
      select("categoryId", "物资分类", categories.value),
      { ...select("supplierId", "供应商", suppliers.value.filter(s => s.active || s.id === form.supplierId)), required: false },
      select("trackingMode", "管理方式", [
        { id: "quantity", name: "数量" },
        { id: "unit", name: "逐件" },
      ]),
      input("casNumber", "CAS号"),
      input("purity", "纯度 / 浓度"),
      input("storageConditions", "储存条件"),
      input("sdsUrl", "SDS链接"),
      { ...input("certificateNo", "证书编号"), max: 1000 },
      { ...input("standardValue", "标准值"), max: 1000 },
      { ...input("standardValueUnit", "标准值单位"), max: 100 },
      { ...input("uncertainty", "不确定度"), max: 1000 },
      { ...input("traceability", "溯源信息", false, "textarea"), max: 4000 },
      input("remark", "备注", false, "textarea"),
      ...(form.id ? [reason()] : []),
    ];
  if (kind === "categories" || kind === "categoryEdit" || kind === "regions")
    return [
      input("name", "名称", true),
      ...(kind === "categories" || kind === "categoryEdit"
        ? [
            select("ledgerType", "所属台账", [
              { id: "reagent_consumable", name: "试剂耗材台账" },
              { id: "office", name: "办公劳保台账" },
            ]),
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
  if (kind === "suppliers" || kind === "supplierEdit") return [input("name", "供应商名称", true)];
  if (kind === "environment") return [input("temperatureMin", "温度下限（℃）"), input("temperatureMax", "温度上限（℃）"), input("humidityMin", "湿度下限（%）"), input("humidityMax", "湿度上限（%）")];
  if (kind === "thresholds") return [input("minStock", "最低库存"), input("expiryWarningDays", "临期天数")];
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
      { ...input("layers", "层数（可选，自动生成第1~N层）", false, "number"), placeholder: "例如 4，留空不自动生成" },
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
  if (kind === "physicalOpening")
    return [input("openedDate", "开封日期", false, "date"), { ...input("openedExpiry", "开封后有效期（原文）"), max: 300 }];
  if (kind === "opening" || kind === "openingHeader")
    return [
      input("title", "主题", true),
      input("date", "日期", true, "date"),
      input("description", "说明", false, "textarea"),
      ...(meta.value?.openingClosed || document.value?.kind === "supplement"
        ? [reason()]
        : []),
    ];
  if (kind === "openingItem")
    return [
      ...(form.materialSource === "catalog"
        ? [select("catalogId", "已有物资", catalog.value.filter((r) => r.active || r.id === form.catalogId))]
        : [
            { ...input("name", "物资名称", true), max: 200 },
            { ...input("spec", "规格"), max: 200 },
            { ...input("unit", "单位", true), max: 20 },
          ]),
      input("quantity", "实盘数量", true),
      { ...input("manufacturer", "厂家"), max: 300 },
      { ...input("regionName", "区域"), max: 80, placeholder: "留空使用默认区域" },
      ...(cap("manageLocation") ? [
        { ...input("location", "存放位置", false, "location"), max: 200, placeholder: "选择或输入库位" },
      ] : []),
      ...(wideForms.value || showOpeningDetails.value ? [
        ...(form.materialSource === "basic" ? [
          { ...input("categoryName", "物资分类（可选）"), max: 80, placeholder: "已有分类名或新分类名" },
          { ...select("trackingMode", "管理方式（可选）", [
              { id: "quantity", name: "按数量" }, { id: "unit", name: "逐件（每件独立标签）" },
            ]), required: false },
          { ...input("casNumber", "CAS号（可选）"), max: 12 },
          { ...input("purity", "纯度 / 浓度（可选）"), max: 100 },
          { ...input("storageConditions", "储存条件（可选）"), max: 300 },
          { ...input("sdsUrl", "SDS链接（可选）"), max: 1000 },
          { ...input("catalogRemark", "物资备注（可选）", false, "textarea"), max: 1000 },
        ] : []),
        input("amountPending", "金额待补（先入库）", false, "boolean"),
        ...(form.amountPending ? [] : [input("amount", "含税总金额（元）", true), input("zeroAmountReason", "零金额原因")]),
        { ...input("batch", "批号"), max: 60 },
        input("expiryDate", "有效期", false, "date"),
        input("note", "批次备注", false, "textarea"),
      ] : []),
    ];
  if (kind === "adjustment")
    return [
      select(
        "catalogId",
        "物资",
        catalog.value.filter((r) => r.active || r.id === form.catalogId),
      ),
      select("regionId", "区域", regions.value),
      form.adjustKind === "inventory" ? input("countedQuantity", "实盘数量", true) : input("quantity", "数量", true),
      input("amount", form.adjustKind === "inventory" ? "差异含税总金额（元）" : "含税总金额（元）", true),
      input("manufacturer", "厂家"),
      input("batch", "批号"),
      input("expiryDate", "有效期", false, "date"),
            select("adjustKind", "登记类别", [
              { id: "adjustment", name: "一般调整" },
              { id: "inventory", name: "盘点" },
              { id: "abnormal", name: "在库异常" },
            ]),
            ...(form.adjustKind === "inventory" ? [] : [select("direction", "方向", [
              { id: "increase", name: "增加" },
              { id: "decrease", name: "减少" },
            ])]),
            input("date", "日期", true, "date"),
            reason(),
            ...((form.adjustKind === "inventory" ? (countDifference() ?? 0n) < 0n : form.direction === "decrease") &&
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
        "supplierId",
        "trackingMode",
        "remark",
        "casNumber",
        "purity",
        "storageConditions",
        "sdsUrl",
        ...["certificateNo", "standardValue", "standardValueUnit", "uncertainty", "traceability"].filter(k => form[k] !== undefined),
        ...(form.id ? ["version", "reason"] : []),
      ].map((k) => [k, form[k] ?? ""]),
    );
    body.supplierId = form.supplierId ? Number(form.supplierId) : null;
  }
  if (kind === "categories" || kind === "regions") path = "/" + kind;
  if (kind === "categoryEdit") {
    path = "/categories/" + form.id;
    method = "PATCH";
    body = {
      name: required("name"),
      profile: form.profile || "general",
      ledgerType: form.ledgerType || "reagent_consumable",
      version: context.value.version,
    };
  }
  if (kind === "categoryDelete" || kind === "regionDelete") {
    path = (kind === "categoryDelete" ? "/categories/" : "/regions/") + context.value.id;
    method = "DELETE";
    body = { version: context.value.version };
  }
  if (kind === "suppliers") path = "/suppliers";
  if (kind === "supplierEdit") { path = "/suppliers/" + form.id; method = "PATCH"; body = { name: required("name"), version: context.value.version }; }
  if (kind === "supplierRetire") { path = "/suppliers/" + form.id; method = "DELETE"; body = { version: context.value.version }; }
  if (kind === "environment") {
    path = `/${context.value.scope}/${context.value.id}/environment`; method = "PUT";
    const bound = (key: string) => { const raw = String(form[key] ?? "").trim(); if (!raw) return null; const n = Number(raw); if (!Number.isFinite(n) || !/^-?\d+(?:\.\d+)?$/.test(raw)) throw Error("限值须为数字或留空。"); return n; };
    body = { version: context.value.version, temperatureMin: bound("temperatureMin"), temperatureMax: bound("temperatureMax"), humidityMin: bound("humidityMin"), humidityMax: bound("humidityMax") };
  }
  if (kind === "thresholds") {
    path = `/catalog/${context.value.id}/thresholds`; method = "PUT";
    const raw = String(form.minStock ?? "").trim(), days = String(form.expiryWarningDays ?? "").trim(); let minStockM = null;
    if (raw) { const valid = decimalInput(raw,3,"最低库存",true), [whole, frac = ""] = valid.split("."); minStockM = Number(BigInt(whole) * 1000n + BigInt(frac.padEnd(3,"0"))); }
    if (days && (!/^\d+$/.test(days) || Number(days) > 2147483647)) throw Error("临期天数须为非负整数。");
    body = { version: context.value.version, minStockM, expiryWarningDays: days ? Number(days) : null };
  }
  if (kind === "profile") {
    path = "/categories/" + form.id + "/profile";
    method = "PATCH";
  }
  if (kind === "place") {
    path = "/storage-places" + (form.id ? "/" + form.id : "");
    method = form.id ? "PATCH" : "POST";
    body.parentId = body.parentId || null;
    body.layers = form.layers ? Number(form.layers) : null;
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
  if (kind === "physicalOpening") {
    const openedDate = form.openedDate || null, openedExpiry = form.openedExpiry?.trim() || null;
    if (!openedDate && openedExpiry) throw Error("登记开封后效期须先登记开封日期。");
    return { path: physicalOpeningPath(), method: "PUT", body: { version: context.value.version, openedDate, openedExpiry } };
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
    path = "/openings/" + (form.id || document.value!.id);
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
      const existing = form.materialSource === "catalog";
      const identity = openingBatchIdentity(form);
      const key = JSON.stringify(identity);
      const sameBatch = existing && Boolean(context.value.regionId) && context.value.materialSource === "catalog" &&
        JSON.stringify(openingBatchIdentity(context.value)) === key;
      const positionRead = existing && form.positionIdentity === key;
      const locationChanged = String(form.location || "") !== String(context.value.location || "");
      const sameDraft = Boolean(form.id) && form.materialSource === context.value.materialSource &&
        ["catalogId", "name", "spec", "unit", "regionName", "warehouse", "batch", "expiryDate"]
          .every((field) => form[field] === context.value[field]);
      if (cap("manageLocation") && existing && identity.regionId && locationChanged && !sameBatch && !positionRead)
        throw Error("请先读取所选批次的位置版本。");
      body = {
        version: context.value.documentVersion,
        ...(form.id ? { itemVersion: context.value.version } : {}),
        ...(existing ? { catalogId: Number(required("catalogId")) } : {
          name: required("name"), spec: form.spec || "", unit: required("unit"), trackingMode: form.trackingMode || "",
          categoryName: form.categoryName || "", casNumber: form.casNumber || "", purity: form.purity || "",
          storageConditions: form.storageConditions || "", sdsUrl: form.sdsUrl || "", catalogRemark: form.catalogRemark || "",
        }),
        ...(identity.regionId ? { regionId: identity.regionId } : { regionName: form.regionName || "" }),
        warehouse: form.warehouse || "MAIN",
        quantity: decimalInput(form.quantity, 3, "实盘数量"),
        manufacturer: form.manufacturer || "",
        batch: form.batch || "",
        expiryDate: form.expiryDate || "",
        note: form.note || "",
        ...(form.amountPending ? { amountPending: true } : {
          amount: decimalInput(form.amount, 2, "金额", true), zeroAmountReason: form.zeroAmountReason || "",
        }),
        ...(sameBatch || positionRead ? { locationVersion: form.locationVersion ?? 0 } : {}),
        ...(cap("manageLocation") && (locationChanged || sameBatch || positionRead || sameDraft) ? { location: form.location || "" } : {}),
      };
    }
  }
  if (kind === "catalogImport" || kind === "openingImport") {
    body = await materialFile(file.value, true);
    path =
      kind === "catalogImport"
        ? "/catalog/import"
        : "/openings/" + context.value.documentId + "/import";
    if (kind === "openingImport") body.version = context.value.documentVersion;
  }
  if (kind === "adjustment") {
    path = "/stock/adjustments";
    const snapshot = context.value._stockSnapshot;
    delete body._stockSnapshot;
    delete body.countedQuantity;
    if (snapshot) {
      if (JSON.stringify({ ...batchIdentity(form), manufacturer: String(form.manufacturer || "").trim() }) !== JSON.stringify({ catalogId: snapshot.catalogId, regionId: snapshot.regionId, warehouse: snapshot.warehouse, batch: snapshot.batch, expiryDate: snapshot.expiryDate, manufacturer: snapshot.manufacturer }))
        throw Error("所选批次或厂家已改变，请关闭后从目标批次重新进入。");
      body.stockId = snapshot.id;
      body.stockVersion = snapshot.version;
    }
    if (form.adjustKind === "inventory") {
      if (!snapshot) throw Error("请从库存批次明细进入调整后再登记盘点差异。");
      const difference = countDifference();
      if (difference === null) throw Error("请输入有效的实盘数量，最多三位小数。");
      if (difference === 0n) throw Error("实盘与账面一致，无需库存调整；当前版本不记录无差异盘点。");
      if (difference > 0n && catalog.value.find((r) => r.id === form.catalogId)?.trackingMode === "unit")
        throw Error("逐件盘盈请先核对领用、归还及单件码，不能直接新增单件。");
      body.direction = difference < 0n ? "decrease" : "increase";
      body.quantity = formatScaled(Number(difference < 0n ? -difference : difference));
      body.physicalCount = true;
      body.countedQuantity = decimalInput(form.countedQuantity, 3, "实盘数量", true);
    }
    body.quantity = decimalInput(form.adjustKind === "inventory" ? body.quantity : form.quantity, 3, "数量");
    body.amount = decimalInput(form.amount, 2, "金额", true);
    body.unitCodes = String(form.unitCodes || "")
      .split(/\s+/)
      .filter(Boolean);
    if (new Set(body.unitCodes).size !== body.unitCodes.length)
      throw Error("单件码重复。");
    if (body.unitCodes.length > 1000) throw Error("每次最多登记1000个单件码。");
    if (
      body.direction === "decrease" &&
      catalog.value.find((r) => r.id === form.catalogId)?.trackingMode ===
        "unit" &&
      BigInt(body.unitCodes.length) * 1000n !== quantityMilli(body.quantity)
    )
      throw Error("实物件数必须等于调整数量。");
    body.requestIdempotencyKey = secureId();
    idempotent = true;
  }
  if (kind === "closeOpening") {
    path = "/stock/opening/close";
    body = { reason: required("reason") };
  }
  if (kind === "reopenOpening") {
    path = "/stock/opening/reopen";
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
      ...(e.errors || []).map((v) => {
        if (v && typeof v === "object" && "row" in v && "message" in v)
          return `Excel 第 ${v.row} 行${"field" in v ? ` · ${v.field}` : ""}：${v.message}`;
        return typeof v === "object" ? JSON.stringify(v) : String(v);
      }),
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
  if (kind === "openingImport")
    notice.value = result.skipped ? "该文件已导入，未重复追加；库存未改变。" : `导入完成：新增${result.created}项草稿；库存未改变。`;
  if (kind === "opening") {
    navigate("openings", { id: result.id });
    return;
  }
  if (kind === "openingDelete" && document.value) {
    navigate("openings");
    return;
  }
  await load();
  if (error.value) error.value = "操作已保存，但刷新失败：" + error.value;
  if (barcodeVisible.value && barcodeCatalog.value)
    await barcodes(barcodeCatalog.value);
}
async function save() {
  if (blocked.value || optionsLoading.value || optionsError.value) return;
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
      requestIdempotencyKey: secureId(),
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
    query.value = appliedQuery.value = "";
    status.value = "";
    document.value = undefined;
    scanReturnOpen.value = false;
    scanResult.value = undefined;
    scanCandidates.value = [];
    unbound.value = false;
    resolvedScan = undefined;
    const path = route.fullPath;
    void load().then(() => { if (route.fullPath === path) return consumeRouteScan(); });
  },
  { immediate: true },
);
async function consumeRouteScan() {
  if (mode.value !== "scan" || scanReturnTarget.value) return;
  const { labelKind, labelCode, scanCode } = route.query;
  if (pendingScan?.value) { consumeScan(); return; }
  if (typeof labelKind !== "string" || typeof labelCode !== "string") {
    if (typeof scanCode === "string") await resolve(scanCode);
    return;
  }
  const current = ticket, currentScan = ++scanTicket, path = route.fullPath;
  const active = () => alive && current === ticket && currentScan === scanTicket && path === route.fullPath;
  scanResult.value = undefined;
  scanReturnOpen.value = false;
  unbound.value = false;
  loading.value = true;
  try {
    const result = await resolveMaterialLabel(labelKind, labelCode);
    if (!active()) return;
    scanResult.value = result;
    resolvedScan = { labelKind, labelCode };
    offerScanReturn();
  } catch (caught) {
    if (active()) error.value = (caught as Error).message;
  } finally {
    if (active()) loading.value = false;
  }
}
function consumeScan() {
  if (mode.value !== "scan" || !pendingScan?.value) return;
  if (scanReturnTarget.value) { pendingScan.value = ""; return; }
  if (loading.value) return;
  const value = pendingScan.value; pendingScan.value = "";
  void resolve(value);
}
if (pendingScan) watch(pendingScan, consumeScan);
onBeforeUnmount(() => {
  alive = false;
  ticket++;
});
</script>

<style scoped>
.native-material-tools {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  align-content: start;
  gap: 8px;
}
.native-tools-nav-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
  border-bottom: 1px solid var(--labos-border-subtle);
}
.native-tools-nav-row :deep(.el-tabs) { min-width: 0; }
.native-tools-nav-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; padding-bottom: 4px; }
.native-tools-nav-row :deep(.el-tabs__nav-wrap::after) { display: none; }
.native-tools-nav-row :deep(.el-tabs__item) { height: 34px; line-height: 34px; font-size: 14px; }

/* Google Material 3 Filter Chip Sub-tabs (keeps .native-tools-subtabs .el-tabs__item DOM intact) */
.native-tools-subtabs :deep(.el-tabs__header) { margin-bottom: 0; }
.native-tools-subtabs :deep(.el-tabs__nav-wrap::after),
.native-tools-subtabs :deep(.el-tabs__active-bar) { display: none; }
.native-tools-subtabs :deep(.el-tabs__nav) { display: flex; flex-wrap: nowrap; gap: 6px; padding: 2px 4px; }
.native-tools-subtabs :deep(.el-tabs__item) {
  height: 30px;
  line-height: 30px;
  padding: 0 13px !important;
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  color: var(--labos-text-regular);
  font-size: 13px;
  font-weight: 500;
  transition: background-color 0.15s ease, color 0.15s ease;
}
.native-tools-subtabs :deep(.el-tabs__item:hover) { background: #e4ebf5; color: var(--labos-text); }
.native-tools-subtabs :deep(.el-tabs__item.is-active) {
  background: var(--labos-primary-tonal);
  color: var(--labos-primary-ink);
  font-weight: 600;
}
.native-material-tools :deep(.el-tabs__nav-wrap.is-scrollable) {
  padding: 0 30px;
}
.native-material-tools :deep(.el-tabs__nav-wrap.is-scrollable .el-tabs__nav-scroll) {
  -webkit-mask-image: linear-gradient(to right, transparent 0, #000 14px, #000 calc(100% - 14px), transparent 100%);
  mask-image: linear-gradient(to right, transparent 0, #000 14px, #000 calc(100% - 14px), transparent 100%);
}
.native-material-tools :deep(.el-tabs__nav-prev),
.native-material-tools :deep(.el-tabs__nav-next) {
  top: 0;
  bottom: 0;
  height: 100%;
  width: 28px;
  line-height: 1;
  background: var(--labos-surface);
  color: var(--labos-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 2;
}
.places-level-strip {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  flex-wrap: wrap;
}
.places-level-strip .el-button { margin-left: 0; flex: none; }
@media (max-width: 767px) {
  .places-level-strip {
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
    padding-bottom: 2px;
  }
  .places-level-strip::-webkit-scrollbar { display: none; }
}

.native-tools-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
  padding: 2px 0 4px;
}
.native-tools-bar .labos-list-toolbar { flex: 1 1 auto; padding-block: 0; }
.scan-return-list { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; margin: 0; padding: 0; list-style: none; }
.scan-return-list .el-button { width: 100%; height: auto !important; min-height: 44px; justify-content: flex-start; text-align: left; white-space: normal; line-height: 1.45; }
.scan-return-list :deep(.el-button > span) { display: grid; min-width: 0; gap: 2px; overflow-wrap: anywhere; }
.native-material-tools :deep(.el-tabs__header) { margin-bottom: 0; }
.native-material-tools .labos-count { margin: 0; }
.native-material-tools h2 {
  font-size: 17px;
  font-weight: 600;
  margin: 4px 0;
}
.native-tools-query {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
.native-tools-query .el-form-item {
  margin: 0;
}
.native-tools-search-item :deep(.el-form-item__label) {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
.native-tools-search-item :deep(.el-input) { width: 240px; }
.native-tools-search-item :deep(.el-input__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-subtle);
  box-shadow: 0 0 0 1px transparent inset;
  padding-inline: 14px;
}
.native-tools-search-item :deep(.el-input__wrapper:hover) { background: #e9eef6; }
.native-tools-search-item :deep(.el-input__wrapper.is-focus) {
  background: #fff;
  box-shadow: 0 0 0 1.5px var(--labos-primary) inset, 0 1px 4px rgba(60, 64, 67, 0.14);
}
.native-tools-query .el-select {
  width: 148px;
}
.native-tools-query :deep(.el-select__wrapper) {
  border-radius: 9999px;
  background: var(--labos-surface-soft);
}
.native-tools-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.native-tools-form {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0 12px;
}
.native-tools-form-4col {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.native-tools-form-2col {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.native-tools-help { margin: 0 0 8px; color: var(--labos-muted); font-size: 13px; }
.native-tools-form :deep(.el-form-item) { margin-bottom: 8px; }
.native-tools-form :deep(.el-form-item__label) { margin-bottom: 2px; line-height: 18px; font-size: 12px; }
.native-tools-field-toggle { margin-bottom: 6px; }
.native-tools-form .wide {
  grid-column: 1/-1;
}
.native-tools-form .span-2 {
  grid-column: span 2;
}
.native-tools-form .span-4 {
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
  margin-top: 12px;
}
.native-pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
@media (max-width: 1000px) {
  .native-tools-form,
  .native-tools-form-4col {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .native-tools-form .span-2 {
    grid-column: 1/-1;
  }
}
@media (max-width: 767px) {
  .native-tools-nav-row :deep(.el-tabs__item) { height: 40px; line-height: 40px; }
  .native-tools-subtabs :deep(.el-tabs__item) { height: 34px; line-height: 34px; }
}
@media (max-width: 600px) {
  .native-tools-bar .native-tools-query { width: 100%; }
  .native-tools-search-item :deep(.el-input) { width: 100%; }
  .native-tools-form {
    grid-template-columns: minmax(0, 1fr);
  }
  .native-tools-actions {
    width: 100%;
  }
  .native-tools-query {
    align-items: flex-end;
  }
  .native-tools-query .el-form-item:first-child {
    flex: 1 1 150px;
    min-width: 0;
  }
  .native-tools-query .el-select {
    width: 100%;
  }
  .native-tools-query .el-form-item {
    margin: 0;
  }
}
</style>

