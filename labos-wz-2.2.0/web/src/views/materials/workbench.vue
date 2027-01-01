<template>
  <section class="labos-workspace native-workbench" :aria-busy="busy" :data-workbench="mode">
    <header class="workbench-heading">
      <div class="workbench-title"><ElButton :icon="ArrowLeft" link aria-label="返回列表" :disabled="locked" @click="back">返回列表</ElButton>
        <div v-if="!isNew"><h1>{{ record?.title || legacy?.order.title || legacyIssue?.issue.snapshot.name || record?.snapshot?.name }}</h1>
          <p v-if="record || legacy?.order.no">{{ record?.no || legacy?.order.no }}<template v-if="record?.revision"> · 申报 r{{ record.revision }}</template>
            <template v-if="record"> · {{ record.creatorName }}</template></p></div>
      </div>
      <div class="workbench-actions">
        <ElTag v-if="record && (issueMode || acceptanceMode)">{{ stateName(record.status) }}</ElTag>
        <ElTooltip content="重新读取"><ElButton :icon="Refresh" circle aria-label="重新读取" :disabled="locked" @click="refresh" /></ElTooltip>
        <ElDropdown v-if="!issueMode && !acceptanceMode && record && cap('export')" trigger="click" :disabled="locked" @command="downloadReport">
          <ElButton :icon="Download" :disabled="locked">导出报表<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton>
          <template #dropdown><ElDropdownMenu><ElDropdownItem command="current">当前完整报表</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="original">原提交完整报表</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="snapshot">当前修订原单 Excel</ElDropdownItem></ElDropdownMenu></template>
        </ElDropdown>
      </div>
    </header>
    <MaterialRequestActionDialog v-if="!issueMode && !acceptanceMode" v-model="requestAction" @applied="requestActionApplied" @reload="refresh" />
    <ElAlert v-if="error" type="error" :closable="false" show-icon class="workbench-notice"><template #title>{{ error }}</template>
      <ul v-if="fieldErrors.length"><li v-for="(entry, index) in fieldErrors" :key="index"><ElButton link @click="focusError(entry)">{{ entry.message }}</ElButton></li></ul>
    </ElAlert>
    <ElAlert v-if="uncertain" type="warning" :closable="false" show-icon title="提交结果待确认，原输入与提交正文已保留。">
      <div class="workbench-actions"><ElButton v-if="pendingOperation?.idempotent" type="primary" :disabled="busy" @click="retry">按原内容重试</ElButton>
        <span v-else>此操作没有幂等合同，不能再次提交。请在另一窗口核对最新记录后再处理。</span></div>
    </ElAlert>
    <ElAlert v-if="message" type="success" :closable="false">
      <template #title>
        <span>{{ message }}</span>
        <ElButton v-if="latestArrivalReceipts.length" type="primary" size="small" style="margin-left:12px;" @click="printReceiptLabels(latestArrivalReceipts[0])">立即打印本次到货标签（{{ latestArrivalReceipts.length }} 份）</ElButton>
      </template>
    </ElAlert>
    <ElAlert v-if="refreshError" type="warning" :closable="false" :title="refreshError" />
    <ElAlert v-if="conflict && !uncertain" type="warning" :closable="false" title="版本或库存状态已变化，原输入保留。">
      <ElButton :disabled="busy" @click="readLatest">读取最新状态</ElButton>
      <ElButton :disabled="busy || !latestRead" @click="adoptLatest">已核对，采用显示的最新版本</ElButton>
    </ElAlert>

    <ElAlert v-if="record?.legacySource" type="info" :closable="false" :title="issueMode ? '此新领用由旧待办承接；旧发放和库存历史仍保留在归档。' : '此新单由旧申报剩余需求承接；旧验收、库存与附件仍保留在历史归档。'"><ElButton link type="primary" @click="router.push({ path: `/materials/${issueMode ? 'issues' : 'requests'}/${issueMode ? record.legacySource.issueId : record.legacySource.requestId}/workbench`, query: { archiveId: String(record.legacySource.archiveId) } })">{{ issueMode ? '查看旧领用' : '查看旧申报与附件' }}</ElButton></ElAlert>
    <template v-if="!loading && !issueMode && record">
      <MaterialRequestStage v-if="!acceptanceMode" :row="record" />
      <ElAlert v-if="!acceptanceMode && isDepartmentRequest(record)" :type="departmentFillState(record) === '已截止' ? 'warning' : 'info'" :closable="false" show-icon
        :title="`部门协作 · ${record.collaborativeDepartmentName || '归属待核对'}${record.collaborativeDepartmentId ? ` · ${departmentFillState(record)}` : ''}`">
        <div v-if="record.collaborativeDeadline">填报截止：{{ new Date(record.collaborativeDeadline).toLocaleString('zh-CN', { dateStyle: 'short', timeStyle: 'short', hour12: false }) }}</div>
        <div v-if="record.status === 'draft' && !record.reviewRequestedAt && record.collaborativeDepartmentId">同部门人员填写各自的明细。截止只限制继续填报，不影响送审或正式提交。</div>
      </ElAlert>
      <nav v-if="record.revision" class="workbench-actions workbench-tabs" aria-label="打印与导出单据">
        <span class="labos-secondary">打印／导出</span>
        <ElButton v-for="paper in (acceptanceMode ? paperKinds.filter(option => option.value === 'acceptance') : paperKinds)" :key="paper.value" :icon="Printer" :disabled="locked" @click="openPaper(paper.value)">{{ paper.label }}</ElButton>
      </nav>
      <div v-if="tab === 'items' && !acceptanceMode" class="workbench-actions workbench-commandbar">
        <ElButton v-if="record.canAddItem" :icon="Plus" type="primary" :disabled="locked" @click="openEditor('item')">添加申报物资</ElButton>
        <ElButton v-if="record.canApproveReview" type="primary" :disabled="locked" @click="openRequestAction('approve')">审核通过</ElButton>
        <ElButton v-if="record.canReturnReview" :disabled="locked" @click="openRequestAction('return')">退回修改</ElButton>
        <ElButton v-if="record.canRequestReview" :disabled="locked" @click="openRequestAction('send')">送主任审核</ElButton>
        <ElButton v-if="record.canWithdrawReview" :disabled="locked" @click="openRequestAction('withdraw')">撤回送审</ElButton>
        <ElButton v-if="record.canSubmit" :type="record.canAddItem ? 'default' : 'primary'" :disabled="locked" @click="openRequestAction('submit')">正式提交申报</ElButton>
        <ElButton v-if="receivable && record.progress?.pendingItems > 0" type="primary" :disabled="locked" @click="router.push({ path: `/materials/acceptance/${record.id}/workbench` })">办理验收</ElButton>
        <ElButton v-if="record.canEditHeader" :disabled="locked" @click="openEditor('header')">{{ record.status === 'submitted' ? '修订标题／说明' : '编辑标题／说明' }}</ElButton>
        <ElButton v-if="record.canReopenShared" :disabled="locked" @click="openEditor('reopen-shared')">{{ record.collaborativeDeadline ? '调整填报截止' : '设置填报截止' }}</ElButton>
        <ElButton v-if="isDepartmentRequest(record) && cap('export')" :disabled="locked" :icon="Download" @click="downloadDepartmentSummary">导出当前汇总</ElButton>
        <ElButton v-if="record.canCancel" type="danger" plain :disabled="locked" @click="openRequestAction('cancel')">作废</ElButton>
        <ElButton v-if="record.canDelete" type="danger" plain :disabled="locked" @click="openRequestAction('delete')">删除草稿</ElButton>
      </div>
      <nav class="workbench-actions workbench-tabs" aria-label="申报单内分区">
        <ElButton :type="tab === 'items' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('items')">{{ acceptanceMode ? '本次到货' : '申报明细' }}</ElButton>
        <ElButton v-if="acceptanceMode || record.revision" :type="tab === 'events' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('events')">验收历史</ElButton>
        <ElDropdown v-if="acceptanceMode" trigger="click" :disabled="locked" @command="openReceiptSection">
          <ElButton :type="['items', 'events'].includes(tab) ? 'default' : 'primary'" :disabled="locked">{{ receiptSections[tab] || '更多' }}<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton>
          <template #dropdown><ElDropdownMenu>
            <ElDropdownItem v-if="cap('viewAmount') || cap('reviewReceipt') || cap('receive')" command="arrivals">到货复核与资料</ElDropdownItem>
            <ElDropdownItem command="attachments">申报附件</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="revisions">原提交版／修订</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="original" divided>查看原单</ElDropdownItem>
            <ElDropdownItem v-if="cap('export')" command="export:current" divided>导出当前完整报表</ElDropdownItem>
            <ElDropdownItem v-if="cap('export') && record.revision" command="export:original">导出原提交完整报表</ElDropdownItem>
            <ElDropdownItem v-if="cap('export') && record.revision" command="export:snapshot">导出当前修订原单 Excel</ElDropdownItem>
          </ElDropdownMenu></template>
        </ElDropdown>
        <template v-else>
          <ElButton v-if="record.revision && (cap('viewAmount') || cap('reviewReceipt') || cap('receive'))" :type="tab === 'arrivals' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('arrivals')">到货复核与资料</ElButton>
          <ElButton :type="tab === 'attachments' ? 'primary' : 'default'" :disabled="locked" @click="openAttachments('request', record.id)">申报附件</ElButton>
          <ElButton v-if="record.revision" :type="tab === 'revisions' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('revisions')">原提交版／修订</ElButton>
        </template>
      </nav>
      <details v-if="acceptanceMode && (record.description || record.submittedName)" class="receipt-order-details">
        <summary>申报说明与提交人</summary>
        <p v-if="record.description" class="workbench-description">{{ record.description }}</p>
        <p v-if="record.submittedName" class="labos-secondary"><template v-if="record.reviewApprovedAt">审核人 {{ record.reviewApprovedName }} · {{ record.reviewApprovedAt }}&#12288;</template>提交人 {{ record.submittedName }}</p>
      </details>
      <p v-else-if="record.description" class="workbench-description">{{ record.description }}</p>
      <div v-if="tab === 'items' && !acceptanceMode && record.canAddItem" class="workbench-actions workbench-defaults">
        <label>本单新增默认区域<ElSelect v-model="defaults.regionId" clearable :disabled="locked"><ElOption v-for="region in regions" :key="region.id" :value="region.id" :label="region.name" /></ElSelect></label>
        <ElButton :disabled="locked" @click="warningPicker = true">从库存预警添加</ElButton>
      </div>
      <ElDialog v-model="warningPicker" title="添加到本单" width="min(900px, calc(100% - 24px))" class="labos-fit-dialog" destroy-on-close append-to-body>
        <MaterialWatchPanel v-if="warningPicker" @apply="addWarningToDraft" />
      </ElDialog>
      <div v-if="tab === 'items' && acceptanceMode" class="workbench-actions workbench-commandbar receipt-commandbar">
        <ElCheckbox :model-value="allSelected" :indeterminate="someSelected && !allSelected" :disabled="locked || !receivable" @change="selectAll(Boolean($event))">选择全部待验项</ElCheckbox>
        <label class="workbench-date">本次默认日期<ElInput v-model="arrivalDate" type="date" :disabled="locked || !receivable" @change="applyDate" /></label>
      </div>

      <section v-if="editor" class="workbench-editor" :aria-label="editorTitle">
        <div class="workbench-section-heading"><h2>{{ editorTitle }}</h2><ElButton :icon="Close" circle aria-label="关闭录入" :disabled="locked" @click="closeEditor" /></div>
        <p v-if="editor.mode === 'delete-item'">此物资明细删除后无法恢复。</p>
        <p v-if="editor.mode === 'close'">拒收不会减少剩余需求。结案将把当前剩余需求 {{ formatScaled(editor.item.remainingQtyM) }} {{ editor.item.unit }} 明确终止。</p>
        <p v-if="editor.mode === 'reverse'">整笔冲正原合格验收，精确回退原数量与金额；已出库的单件不能冲正。</p>
        <p v-if="editor.mode === 'reopen-shared'" class="labos-secondary">截止只限制部门成员填报，不影响送审或正式提交。留空并保存即取消截止。</p>
        <ElForm label-position="top" :disabled="locked" class="workbench-form" @submit.prevent="saveEditor(false)">
          <template v-for="field in editorFields" :key="field.key">
            <ElFormItem :label="field.label" :required="field.required" :class="{ 'field-wide': field.wide }">
              <ElSelect v-if="field.options" v-model="editor.data[field.key]" filterable clearable :remote="field.key === 'catalogId'" :remote-method="searchCatalog" :disabled="field.disabled" @change="editorChanged(field.key)">
                <ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" />
              </ElSelect>
              <ElInput v-else v-model="editor.data[field.key]" :type="field.type || 'text'" :rows="field.type === 'textarea' ? 3 : undefined"
                :disabled="field.disabled || (Boolean(editor.data.purchaseCode) && ['name','unit'].includes(field.key)) || (editor.data.purchaseSpecLocked && field.key === 'spec')" :maxlength="field.max || 2000" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" />
              <ElButton v-if="field.key === 'collaborativeDeadline' && editor.data.collaborativeDeadline" link type="primary" @click="editor.data.collaborativeDeadline = ''; dirty = true">清除截止时间</ElButton>
            </ElFormItem>
            <ElFormItem v-if="field.key === 'catalogId' && !field.disabled" :label="purchaseLabel(editor.data)" class="field-wide">
              <PurchaseCatalogPicker :code="editor.data.purchaseCode || ''" @select="selectPurchase(editor.data, $event)" />
            </ElFormItem>
          </template>
          <div v-if="editor.mode === 'new-request'" class="field-wide" style="display:flex;gap:16px;flex-wrap:wrap;align-items:center;">
            <ElCheckbox v-model="editor.data.collaborativeOpen" @change="dirty = true">开放全员协同填报（所有成员可见并填报）</ElCheckbox>
            <ElCheckbox v-model="editor.data.sendNotice" :disabled="!editor.data.collaborativeOpen" @change="dirty = true">发送填报通知（站内信 + 钉钉群）</ElCheckbox>
          </div>
          <p v-if="editor.mode === 'item' && editor.data.catalogId" class="labos-secondary field-wide">{{ liveReference(editor.data) }}</p>
          <div v-if="editor.mode === 'attachment'" class="field-wide"><LabosFilePicker label="选择附件" :file-name="attachmentFile?.name" :disabled="locked" @change="chooseAttachment" /></div>
          <div class="workbench-actions field-wide">
            <ElButton type="primary" native-type="submit" :loading="busy" :disabled="uncertain || conflict || (editor.mode === 'attachment' && !attachmentFile)">{{ editor.mode === 'item' ? '保存本行' : '确认保存' }}</ElButton>
            <ElButton v-if="editor.mode === 'item' && !editor.item" :disabled="locked || conflict" @click="saveEditor(true)">保存并继续添加</ElButton>
            <ElButton :disabled="locked" @click="closeEditor">取消</ElButton>
            <span v-if="editor.requestVersion">基于单据 v{{ editor.requestVersion }}<template v-if="editor.itemVersion"> · 明细 v{{ editor.itemVersion }}</template></span>
          </div>
        </ElForm>
      </section>

      <div v-if="tab === 'items'" class="labos-table labos-record-table" :class="{ 'labos-checklist': acceptanceMode }">
        <ArtTable :data="record.items" :columns="acceptanceMode ? acceptanceColumns : requestColumns" :show-table-header="false" :border="true"
          :column-settings-key="acceptanceMode ? 'material-receipt-items' : 'material-request-items'"
          empty-height="auto" empty-text="暂无明细" row-key="id" :row-class-name="acceptanceMode ? receiptRowClass : undefined">
          <template #selected="{ row }"><ElCheckbox v-model="drafts[row.id].selected" :disabled="locked || !receivable || row.remainingQtyM <= 0" :aria-label="`本次到货选择${row.name}`" @change="chooseReceipt(row)" /></template>
          <template #name="{ row }"><strong>{{ row.name }}</strong><small v-if="acceptanceMode" class="labos-cell-caption receipt-card-spec">{{ row.spec }} · {{ row.unit }}</small></template>
          <template #number="{ value }">{{ formatScaled(value ?? 0) }}</template>
          <template #quantity="{ row }"><ElInput v-model="drafts[row.id].quantity" :disabled="locked || !receivable || row.remainingQtyM <= 0" inputmode="decimal" :aria-label="`${row.name}本次合格数量`" @input="dirty = true" /></template>
          <template #location="{ row }"><MaterialReceiptLocation v-if="row.remainingQtyM > 0" :name="row.name" :warehouse="drafts[row.id].warehouse"
            :location="drafts[row.id].location || drafts[row.id].position?.location || ''" :warehouses="meta?.warehouses || []" :places="places"
            :editable="cap('manageLocation')" :disabled="locked || !receivable"
            :recommendation="storageRecs[row.id]" :conflict="storageConflicts[row.id]"
            :override-reason="drafts[row.id]._overrideReason || ''"
            :ai-enabled="storageAiEnabled" :ai-loading="Boolean(aiLoadingMap[row.id])"
            @warehouse="changeReceiptWarehouse(row, $event)"
            @location="onReceiptLocationChange(row, $event)"
            @apply-rec="applyRecommendation(row, $event)"
            @request-ai="requestAiForLine(row)"
            @override-reason="drafts[row.id]._overrideReason = $event; dirty = true" /><span v-else>—</span></template>
          <template #suggestedLocation="{ row }">
            <template v-if="storageRecs[row.id]?.recommendations?.length">
              <ElPopover placement="top" :width="340" trigger="hover">
                <template #reference>
                  <div class="req-rec-cell">
                    <span class="req-rec-path">{{ storageRecs[row.id].recommendations[0].path }}</span>
                    <ElTag v-if="storageRecs[row.id].recommendations[0].crossRoomHint" size="small" type="warning" effect="plain">跨区域</ElTag>
                    <ElTag v-else-if="storageRecs[row.id].recommendations[0].isRestricted" size="small" type="danger" effect="plain">专柜</ElTag>
                    <ElTag v-else-if="storageRecs[row.id].recommendations[0].isQuarantine" size="small" type="info" effect="plain">隔离</ElTag>
                  </div>
                </template>
                <div class="req-rec-pop">
                  <div v-if="storageRecs[row.id].physicalStateLabel || storageRecs[row.id].hazardTagLabels?.length" class="req-rec-tags">
                    <ElTag v-if="storageRecs[row.id].physicalStateLabel" size="small" effect="plain">{{ storageRecs[row.id].physicalStateLabel }}</ElTag>
                    <ElTag v-for="t in (storageRecs[row.id].controlledTagLabels || [])" :key="'c-' + (typeof t === 'string' ? t : t.code || t.label)" size="small" type="danger" effect="plain">{{ typeof t === 'string' ? t : t.label }}</ElTag>
                    <ElTag v-for="t in (storageRecs[row.id].hazardTagLabels || [])" :key="'h-' + (typeof t === 'string' ? t : t.code || t.label)" size="small" type="warning" effect="plain">{{ typeof t === 'string' ? t : t.label }}</ElTag>
                  </div>
                  <ol class="req-rec-list">
                    <li v-for="cand in storageRecs[row.id].recommendations" :key="cand.placeId">
                      <strong>{{ cand.path }}</strong>
                      <div v-if="cand.reasons?.length" class="req-rec-meta">{{ cand.reasons.join(' · ') }}</div>
                      <div v-for="w in (cand.warnings || [])" :key="w" class="req-rec-warn">{{ w }}</div>
                    </li>
                  </ol>
                </div>
              </ElPopover>
            </template>
            <span v-else-if="storageRecs[row.id]?.warnings?.length" class="req-rec-warn">{{ storageRecs[row.id].warnings[0] }}</span>
            <span v-else-if="rulesConfigured && storageRecs[row.id]" class="labos-secondary">暂无合规库位</span>
            <span v-else>—</span>
          </template>
          <template #actions="{ row }"><div class="labos-row-actions">
            <template v-if="acceptanceMode">
              <ElButton v-if="row.remainingQtyM > 0" link type="primary" :disabled="locked" :data-receipt-toggle="row.id" :aria-expanded="drafts[row.id].expanded" @click="toggleReceiptDetails(row.id)">{{ drafts[row.id].expanded ? '收起详情' : '批次／差异' }}</ElButton>
              <LabosRowMenu v-if="record?.status === 'submitted' && row.remainingQtyM > 0 && cap('closeReceipt')" :disabled="locked">
              <ElDropdownItem @click="openEditor('close', row)">结案</ElDropdownItem>
            </LabosRowMenu></template>
            <template v-else><ElButton v-if="row.canEdit" link type="primary" :disabled="locked" @click="openEditor('item', row)">{{ record.status === 'submitted' ? '受控修订' : '编辑' }}</ElButton>
              <ElButton v-if="canBuildCatalog(row)" link type="primary" :disabled="locked" @click="openEditor('catalog', row)">建档并关联</ElButton>
              <LabosRowMenu v-if="row.canDelete" :disabled="locked">
                <ElDropdownItem v-if="row.canDelete" class="labos-danger-action" @click="openEditor('delete-item', row)">删除</ElDropdownItem>
              </LabosRowMenu></template>
          </div></template>
        </ArtTable>
      </div>
      <template v-if="tab === 'items' && acceptanceMode">
        <section v-for="item in record.items.filter((entry: MaterialRecord) => drafts[entry.id]?.expanded && entry.remainingQtyM > 0)" :key="item.id" class="workbench-receipt-detail" :data-receipt-item="item.id" tabindex="-1">
          <div class="workbench-section-heading"><h2>{{ item.name }} · 批次与差异</h2><ElButton :icon="Close" circle :aria-label="`收起${item.name}批次与差异`" :disabled="locked" @click="closeReceiptDetails(item.id)" /></div>
          <p class="labos-secondary">{{ item.spec }} · 申报 {{ formatScaled(item.qtyM) }} {{ item.unit }} · 已验 {{ formatScaled(item.acceptedQtyM || 0) }} · 申报厂家 {{ item.manufacturer || '未指定' }}</p>
          <ElForm label-position="top" :disabled="locked || !receivable" class="workbench-form">
            <template v-if="!item.catalogId"><ElFormItem label="匹配已有物资／建档" required class="field-wide"><ElSelect v-model="drafts[item.id].catalogId" filterable remote :remote-method="searchCatalog" @change="invalidatePosition(item)">
              <ElOption label="建立新物资资料" value="new" /><ElOption v-for="master in catalogs" :key="master.id" :value="master.id" :label="`${master.name} · ${master.spec} · ${master.unit}`" /></ElSelect></ElFormItem>
              <template v-if="drafts[item.id].catalogId === 'new'"><ElFormItem v-for="field in newCatalogFields" :key="field.key" :label="field.label" :required="field.required" :class="{ 'field-wide': field.key === 'newRemark' }">
                <ElSelect v-if="field.options" v-model="drafts[item.id][field.key]"><ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect>
                <ElInput v-else v-model="drafts[item.id][field.key]" @input="dirty = true" /></ElFormItem></template>
            </template>
            <ElFormItem label="生产批号／批次"><ElInput v-model="drafts[item.id].batch" @input="invalidatePosition(item)" /></ElFormItem>
            <ElFormItem label="有效期"><ElInput v-model="drafts[item.id].expiryDate" type="date" @input="invalidatePosition(item)" /></ElFormItem>
            <ElFormItem label="验收日期"><ElInput v-model="drafts[item.id].date" type="date" @input="drafts[item.id].dateOverride = true; dirty = true" /></ElFormItem>
            <ElFormItem label="本次拒收数量"><ElInput v-model="drafts[item.id].rejectedQuantity" inputmode="decimal" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="拒收原因"><ElInput v-model="drafts[item.id].rejectedReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="申报品牌"><ElInput :model-value="item.manufacturer || '未指定'" disabled /></ElFormItem>
            <ElFormItem label="实到品牌"><ElInput v-model="drafts[item.id].manufacturer" :disabled="drafts[item.id].manufacturerStatus === 'unknown'" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="厂家状态"><ElCheckbox :model-value="drafts[item.id].manufacturerStatus === 'unknown'" @change="drafts[item.id].manufacturerStatus = $event ? 'unknown' : 'known'; dirty = true">厂家未标明</ElCheckbox></ElFormItem>
            <ElFormItem v-if="drafts[item.id].manufacturerStatus === 'unknown'" label="厂家未标明原因"><ElInput v-model="drafts[item.id].manufacturerReason" @input="dirty = true" /></ElFormItem>
            <template v-else-if="item.manufacturer && drafts[item.id].manufacturer.trim() && drafts[item.id].manufacturer.trim() !== item.manufacturer">
              <ElAlert type="warning" :closable="false" show-icon class="field-wide" title="品牌与申报不一致，确认接收将按实到品牌建库" />
              <ElFormItem label="差异说明"><ElInput v-model="drafts[item.id].differenceReason" @input="dirty = true" /></ElFormItem>
            </template>
            <ElFormItem label="本次备注" class="field-wide"><ElInput v-model="drafts[item.id].note" type="textarea" @input="dirty = true" /></ElFormItem>
            <div class="workbench-actions field-wide"><ElButton :disabled="locked || !receivable || !drafts[item.id].warehouse" @click="readPosition(item, true).catch(report)">读取本批当前位置</ElButton>
              <span>拒收不减少剩余需求。</span></div>
          </ElForm>
        </section>
        <p v-if="receivable" class="labos-secondary">请选择实际存放库位。金额入库后再到「物资维护 → 入库明细」补填，本页无需录价。</p>
        <div v-if="receiptBlockers.length" class="receipt-blockers" role="status" aria-live="polite">
          <strong>提交前请处理：</strong><ul><li v-for="(reason, index) in receiptBlockers" :key="index">{{ reason }}</li></ul>
        </div>
        <div v-if="error || fieldErrors.length" class="receipt-blockers" role="alert">
          <strong>{{ error || '本次未提交，请处理以下问题。' }}</strong><ul v-if="fieldErrors.length"><li v-for="(entry, index) in fieldErrors" :key="index"><ElButton link @click="focusError(entry)">{{ entry.message }}</ElButton></li></ul>
        </div>
        <footer v-if="receivable" class="workbench-submitbar" :class="{ 'receipt-submit-sticky': someSelected }"><span role="status">本次已选 {{ selectedItems.length }} 项</span>
          <ElButton type="primary" :icon="Check" :loading="busy" :disabled="locked || conflict || !someSelected" @click="receiveSelected">{{ cap('confirmReceipt') ? '确认验收入库' : '提交到货复核' }}</ElButton></footer>
      </template>

      <section v-if="tab === 'events'" class="labos-table labos-record-table">
        <ArtTable :data="events" :columns="eventColumns" :border="true" :show-table-header="false" empty-height="auto" empty-text="暂无验收事件" column-settings-key="material-order-receipt-events">
          <template #eventMaterial="{ row }"><strong>{{ row.snapshot?.name }}</strong><small class="labos-cell-caption">{{ row.snapshot?.spec }}</small></template>
          <template #eventType="{ row }">{{ stateName(row.type) }}<small class="labos-cell-caption">{{ row.date }}<template v-if="row.reversed"> · 已撤销／冲正</template></small></template>
          <template #eventQuantity="{ row }">{{ formatScaled(row.qtyM || row.rejectedQtyM || row.closedQtyM || 0) }} {{ row.snapshot?.unit }}<small v-if="cap('viewAmount') && row.type === 'acceptance'" class="labos-cell-caption">{{ money(row.amountCents, row.amountPending) }}</small></template>
          <template #eventLocation="{ row }"><template v-if="row.type === 'acceptance'">{{ warehouseName(row.snapshot?.warehouse) || '未记录' }}<small class="labos-cell-caption">{{ row.location || '未记录库位' }}</small></template><span v-else>—</span></template>
          <template #label="{ row }"><ElButton v-if="canPrintReceipt(row)" link type="primary" :icon="Printer" :disabled="locked" @click="printReceiptLabels(row)">打印标签</ElButton><span v-else>—</span></template>
          <template #actions="{ row }"><div class="labos-row-actions">
            <ElButton link :disabled="locked" @click="eventDetail = row">查看详情</ElButton>
            <LabosRowMenu :disabled="locked">
              <ElDropdownItem v-if="['acceptance', 'rejection'].includes(row.type)" @click="openPaper('acceptance', row.arrivalId ? `arrival-${row.arrivalId}` : `receipt-${row.id}`)">打印本次验收单</ElDropdownItem>
              <ElDropdownItem v-if="row.unitCount" @click="units({ receiptId: row.id })">查看单件</ElDropdownItem>
              <ElDropdownItem v-if="cap('viewAmount')" @click="openAttachments('receipt', row.id)">附件</ElDropdownItem>
              <ElDropdownItem v-if="row.type === 'acceptance' && !row.reversed && cap('reverseReceipt')" class="labos-danger-action" @click="openEditor('reverse', record.items.find((entry: MaterialRecord) => entry.id === row.itemId), row)">整笔冲正</ElDropdownItem>
              <ElDropdownItem v-if="row.type === 'acceptance' && !row.reversed && cap('withdrawReceipt')" @click="openEditor('withdraw', record.items.find((entry: MaterialRecord) => entry.id === row.itemId), row)">撤销验收</ElDropdownItem>
            </LabosRowMenu></div></template>
        </ArtTable><ElPagination :current-page="eventPage" :page-size="20" :total="eventTotal" layout="total, prev, next" @current-change="eventPage = $event; readEvents().catch(report)" />
      </section>
      <section v-if="tab === 'arrivals'" aria-label="到货复核记录">
        <details v-for="a in arrivals" :key="a.id" class="workbench-document-version" :open="a.status === 'pending'"><summary>到货 #{{ a.id }} · {{ ({pending:'待复核', approved:'已入账', rejected:'已驳回'} as Record<string,string>)[a.status] }} · {{ a.actorName }} · {{ a.createdAt }}</summary>
          <p>办理：{{ a.actorName }}&#12288;实际收领：{{ a.recipientName }}&#12288;复核：{{ a.reviewerName || '未办理' }} {{ a.reason }}</p>
          <ul><li v-for="i in a.items" :key="i.itemId">{{ record?.items?.find((x: MaterialRecord) => x.id === i.itemId)?.name || ('明细 #' + i.itemId) }}：合格 {{ i.quantity }}、拒收 {{ i.rejectedQuantity || '0' }}，厂家 {{ i.manufacturer || i.manufacturerReason }}，批号 {{ i.batch || '未填' }}，效期 {{ i.expiryDate || '未填' }}<template v-if="i.amountPending">，金额待补</template><template v-else-if="i.amount !== undefined">，实付 {{ i.amount }} 元</template>。{{ i.differenceReason || i.zeroAmountReason || i.rejectedReason }}</li></ul>
          <p v-if="a.canReview && (Number(a.operatorId) === Number(user.info.userId) || Number(a.recipientId) === Number(user.info.userId))" class="labos-secondary">本次由您办理或收领；您可以以物资管理员身份自行复核入账。</p>
          <div v-if="a.canReview" class="workbench-actions"><ElInput v-model="reviewReason[a.id]" aria-label="复核意见" placeholder="驳回必须填写原因" :disabled="locked" /><ElButton type="primary" :disabled="locked" @click="reviewArrival(a,'approve')">复核通过并入账</ElButton><ElButton :disabled="locked" @click="reviewArrival(a,'reject')">复核驳回</ElButton></div>
          <p v-else-if="a.status === 'pending'" class="labos-secondary" role="status">{{ !cap('reviewReceipt') ? '当前账号没有到货复核权限，请联系管理员检查角色权限并重新登录。' : '该到货由当前账号办理或收领，须由另一名有复核权限的人员处理。' }}</p>
          <div class="workbench-actions"><ElButton v-if="a.status === 'approved'" link type="primary" :disabled="locked" @click="openPaper('acceptance', `arrival-${a.id}`)">批次验收存档</ElButton><ElButton v-if="a.status === 'approved' && cap('viewAmount')" link :disabled="locked" @click="openArrival(a.id).catch(report)">查看／补传资料</ElButton></div>
        </details>
      </section>
      <ElPagination v-if="tab === 'arrivals' && arrivalTotal > 20" :current-page="arrivalPage" :page-size="20" :total="arrivalTotal" layout="total, prev, next" @current-change="arrivalPage = $event; readArrivals().catch(report)" />
      <section v-if="arrivalData && ['items', 'arrivals'].includes(tab)" class="workbench-editor" :data-arrival="arrivalData.arrival.id">
        <div class="workbench-section-heading"><h2>到货 #{{ arrivalData.arrival.id }} · 资料 {{ arrivalData.version ? `v${arrivalData.version}` : '待补' }}</h2>
          <ElButton :icon="Close" circle aria-label="收起到货资料" :disabled="locked" @click="closeArrival" /></div>
        <p>本次验收已成功登记。上传资料不改变库存。</p>
        <section v-for="version in arrivalData.versions" :key="version.version" class="workbench-document-version"><strong>v{{ version.version }} · {{ version.actorName }} · {{ version.createdAt }}</strong><p>{{ version.reason || '首次上传' }}</p>
          <a v-for="file in version.files" :key="file.id" :href="attachmentUrl(file.id)" @click.prevent="downloadAttachment(file)">{{ file.name }}</a></section>
        <ElForm v-if="cap('receive') && cap('viewAmount')" label-position="top" :disabled="locked">
          <ElFormItem label="到货清单">
            <div class="native-actions">
              <LabosFilePicker label="选择图片或 PDF" accept="image/jpeg,image/png,application/pdf,.jpg,.jpeg,.png,.pdf" multiple :disabled="locked" hide-file-name @change="chooseArrivalFiles" />
              <ElButton :icon="Camera" :disabled="locked" @click="openArrivalCamera">拍摄清单</ElButton>
            </div>
          </ElFormItem>
          <ul><li v-for="(file, index) in arrivalFiles" :key="index">{{ file.name }} · {{ Math.ceil(file.size / 1024) }} KiB <ElButton link :disabled="locked" @click="arrivalFiles.splice(index, 1)">移除</ElButton></li></ul>
          <ElFormItem v-if="arrivalData.version" label="替换本次资料的原因" required><ElInput v-model="arrivalReason" maxlength="1000" /></ElFormItem>
          <ElButton type="primary" :disabled="locked || arrivalConflict || !arrivalFiles.length" :loading="busy" @click="saveArrival">{{ arrivalData.version ? '保存新版本' : '确认上传本次资料' }}</ElButton>
          <ElButton v-if="arrivalConflict" :disabled="locked" @click="reloadArrival().catch(report)">读取最新资料版本</ElButton>
        </ElForm>
      </section>
      <section v-if="tab === 'attachments'" class="workbench-attachments"><div class="workbench-actions"><h2>{{ attachmentKind === 'request' ? '申报附件' : `验收事件 #${attachmentOwner} 附件` }}</h2>
        <ElButton v-if="canUploadAttachment" :icon="Plus" :disabled="locked" @click="openEditor('attachment')">上传附件</ElButton></div>
        <ul><li v-for="file in attachments" :key="file.id"><a :href="attachmentUrl(file.id)" @click.prevent="downloadAttachment(file)">{{ file.name }}</a> · {{ file.createdAt }}
          <ElButton v-if="attachmentKind === 'request' && record.canEditHeader" link type="danger" :disabled="locked" @click="openEditor('remove-attachment', undefined, file)">移除</ElButton></li></ul>
        <p v-if="!attachments.length">暂无附件</p>
      </section>
      <section v-if="tab === 'revisions'" class="workbench-revisions"><ElButton :disabled="locked" @click="original(1)">原提交版 r1</ElButton>
        <section v-for="revision in revisions" :key="revision.id"><h2>r{{ revision.revision }} · {{ revision.actorName }}</h2><p>{{ revision.createdAt }} · {{ revision.reason }}</p>
          <ElButton :disabled="locked" @click="original(revision.revision)">查看此版原单</ElButton><ElButton :disabled="locked" @click="revisionDetail = revision">查看修订前后值</ElButton></section>
      </section>
    </template>

    <template v-if="!loading && issueMode && !legacyIssue">
      <MaterialReturnForm v-if="returnTarget && record" :issue-id="record.id" :initial-issue="record" v-bind="returnTarget"
        :warehouses="meta?.warehouses" @latest="record = $event" @returned="applyReturn" @close="returnTarget = null" />
      <section v-else-if="editor" :class="editor.mode === 'issue-create' ? 'workbench-issue-create' : 'workbench-editor'"><h2 v-if="editor.mode !== 'issue-create'">{{ editorTitle }}</h2><p v-if="editor.mode === 'issue' && record?.trackingMode === 'unit'">已登记 {{ dispatchCodes.length }} / {{ record.qtyM / 1000 }} 件。扫码只登记，确认发放后扣库。</p><p v-else-if="editor.mode === 'issue'">核对厂家、批次和实物。选用开封余量时，申请数量须等于所选瓶的余量。</p>
        <ElForm label-position="top" :disabled="locked" class="workbench-form" @submit.prevent="editor.mode !== 'issue' && saveEditor(false)">
          <ElFormItem v-if="editor.mode === 'issue-create'" label="库存批次" required class="field-wide">
            <ElSelect v-model="selectedBatchKey" filterable remote fit-input-width popper-class="labos-batch-options" :remote-method="searchBatches" aria-label="库存批次" placeholder="搜索物资名称、编码或规格" @change="chooseBatch">
              <ElOption v-for="batch in batches" :key="issueBatchKey(batch)" :value="issueBatchKey(batch)" :label="`${batch.name} · ${batch.spec}`">
                <strong>{{ batch.name }} · {{ batch.spec }}</strong>
                <span>{{ issueBatchDates(batch) }} · 可用 {{ formatScaled(batch.qtyM) }} {{ batch.unit }}</span>
                <small>{{ issueBatchLocation(batch) }}</small>
              </ElOption>
            </ElSelect>
            <div v-if="selectedBatch" class="issue-stock-summary">
              <strong>{{ issueBatchDates(selectedBatch) }}</strong>
              <span>可用 {{ formatScaled(selectedBatch.qtyM) }} {{ selectedBatch.unit }} · {{ issueBatchLocation(selectedBatch) }}</span>
            </div>
          </ElFormItem>
          <ElFormItem v-for="field in editorFields" :key="field.key" :label="field.label" :required="field.required" :class="{ 'field-wide': editor.mode !== 'issue-create' || field.key === 'purpose' }"><ElSelect v-if="field.options" v-model="editor.data[field.key]" filterable :aria-label="field.label" @change="dirty = true"><ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect><ElInput v-else v-model="editor.data[field.key]" :aria-label="field.label" :type="field.type || 'text'" :rows="field.type === 'textarea' ? (editor.mode === 'issue-create' ? 2 : 3) : undefined" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" /></ElFormItem>
          <div class="workbench-actions field-wide"><ElButton v-if="editor.mode === 'issue' && record?.trackingMode === 'unit'" :icon="Camera" :disabled="locked || conflict" @click="openIssueScanner">扫描单件码</ElButton><ElButton v-if="editor.mode === 'issue'" type="primary" native-type="button" :disabled="locked || conflict || scannerVisible || !dispatchReady" :loading="busy" @click="saveEditor(false)">确认发放</ElButton><ElButton v-else type="primary" native-type="submit" :disabled="locked || conflict || (editor.mode === 'issue-create' && !selectedBatch)" :loading="busy">{{ editor.mode === 'issue-create' ? '提交领用申请' : '确认办理' }}</ElButton><ElButton v-if="record" :disabled="locked" @click="closeEditor">取消</ElButton></div></ElForm>
      </section>
      <template v-if="record">
        <div v-if="!editor && !returnTarget" class="workbench-actions"><ElButton v-if="record.canIssue && cap('issueStock')" type="primary" :disabled="locked" @click="openEditor('issue')">批准并发放</ElButton>
          <ElButton v-if="record.canReject && cap('issueStock')" type="danger" plain :disabled="locked" @click="openEditor('reject')">驳回申请</ElButton>
          <ElButton v-if="record.canReview && cap('reviewIssue')" type="primary" :disabled="locked" @click="openEditor('approve')">复核通过并发放</ElButton>
          <ElButton v-if="record.canReview && cap('reviewIssue')" type="danger" plain :disabled="locked" @click="openEditor('review-reject')">复核驳回</ElButton>
          <ElButton v-if="record.returnLots?.length" type="primary" plain :disabled="locked" @click="beginReturn()">确认归还</ElButton>
          <ElButton v-if="record.borrow && record.status === 'issued' && cap('issueStock') && cap('adjustStock') && cap('advancedRead')" :disabled="locked" @click="router.push({ path: '/materials/incidents', query: { issueId: String(record.id) } })">异常处理</ElButton>
          <ElButton v-if="record.canCancel" :disabled="locked" @click="openEditor('cancel')">取消申请</ElButton>
          <ElButton v-if="record.status === 'issued' && record.trackingMode === 'unit'" :disabled="locked" @click="units({ issueId: record.id })">已发放单件／标签</ElButton></div>
        <dl class="workbench-summary"><div v-for="[label, value] in issueFields" :key="label"><dt>{{ label }}</dt><dd>{{ value || '—' }}</dd></div></dl>
        <details v-if="record.returnHistory?.length" class="receipt-order-details">
          <summary>归还记录（{{ record.returnHistory.length }} 笔）</summary>
          <ul><li v-for="entry in record.returnHistory" :key="entry.id">{{ entry.date }} · {{ formatScaled(entry.qtyM) }} {{ record.snapshot?.unit }} · {{ warehouseName(entry.warehouse) }}<template v-if="entry.batch"> / {{ entry.batch }}</template> · {{ entry.actorName }}</li></ul>
        </details>
      </template>
    </template>
    <section v-if="!loading && !issueMode && !record && editor" class="workbench-editor workbench-create" aria-label="填写申报单"><ElForm label-position="top" :disabled="locked" @submit.prevent="saveEditor(false)">
      <p class="labos-secondary"><strong>部门协作申报</strong> · 同部门人员在同一张单上填写各自的物资需求。</p>
      <ElFormItem label="申报主题" required><ElInput v-model="editor.data.title" maxlength="200" @input="dirty = true" /></ElFormItem>
      <ElFormItem label="本次申报范围">
        <ElSelect v-model="editor.data.scope" placeholder="全部范围（不限分类）" @change="dirty = true; void searchCatalog('')">
          <ElOption value="" label="全部范围" />
          <ElOption value="reagent" label="试剂耗材" />
          <ElOption value="consumable" label="实验室耗材" />
          <ElOption value="office" label="办公劳保" />
        </ElSelect>
        <small>选择申报范围后，下方“查询已有物资”将自动匹配对应类型的物资。</small>
      </ElFormItem>
      <ElFormItem label="说明"><ElInput v-model="editor.data.description" type="textarea" :rows="3" maxlength="5000" @input="dirty = true" /></ElFormItem>
      <ElFormItem v-if="cap('submitRequest')" label="填报截止时间（选填，本地时间）"><ElInput v-model="editor.data.collaborativeDeadline" type="datetime-local" aria-label="填报截止时间" @input="dirty = true" /><small>留空不限时；不必等到截止才送审或正式提交。</small></ElFormItem>
      <div class="workbench-section-heading"><h3>申报物资</h3><ElButton :icon="Plus" :disabled="locked || newRequestLines.length >= 50" @click="addRequestLine">添加物资</ElButton></div>
      <p v-if="!newRequestLines.length" class="labos-count">可先添加物资一起保存，也可以先创建空草稿再填报。</p>
      <section v-for="(line, index) in newRequestLines" :key="line.localKey" class="workbench-new-line" :aria-label="`第${index + 1}项物资`">
        <div class="workbench-section-heading"><strong>第 {{ index + 1 }} 项</strong><ElButton link type="danger" :disabled="locked" @click="removeRequestLine(index)">移除此项</ElButton></div>
        <div class="workbench-form">
          <ElFormItem label="先查询已有物资" class="field-wide"><ElSelect v-model="line.catalogId" filterable clearable remote :remote-method="searchCatalog" :aria-label="`第${index + 1}项已有物资`" @change="newLineCatalogChanged(line)"><ElOption v-for="option in catalogOptions" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect></ElFormItem>
          <ElFormItem :label="purchaseLabel(line)" class="field-wide">
            <PurchaseCatalogPicker :code="line.purchaseCode || ''" @select="selectPurchase(line, $event)" />
          </ElFormItem>
          <p v-if="line.catalogId" class="labos-count field-wide">已选：{{ line.name }} · {{ line.spec }} · {{ line.unit }}</p>
          <p v-if="line.catalogId" class="labos-secondary field-wide">{{ liveReference(line) }}<template v-if="line.warningId"> · 来自库存预警</template></p>
          <ElFormItem v-if="!line.catalogId" label="物资名称" required><ElInput v-model="line.name" :disabled="Boolean(line.purchaseCode)" :aria-label="`第${index + 1}项物资名称`" maxlength="200" @input="dirty = true; scheduleNewLineRecommend(line)" /></ElFormItem>
          <ElFormItem v-if="!line.catalogId" label="规格" required><ElInput v-model="line.spec" :disabled="line.purchaseSpecLocked" :aria-label="`第${index + 1}项规格`" maxlength="200" @input="dirty = true" /></ElFormItem>
          <ElFormItem v-if="!line.catalogId" label="单位" required><ElInput v-model="line.unit" :disabled="Boolean(line.purchaseCode)" :aria-label="`第${index + 1}项单位`" maxlength="30" @input="dirty = true" /></ElFormItem>
          <ElFormItem label="分类" required><ElSelect v-model="line.categoryId" :aria-label="`第${index + 1}项分类`" @change="dirty = true"><ElOption v-for="option in options(categories)" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect></ElFormItem>
          <ElFormItem label="归属区域" required><ElSelect v-model="line.regionId" :aria-label="`第${index + 1}项归属区域`" @change="dirty = true; scheduleNewLineRecommend(line)"><ElOption v-for="option in options(regions)" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect></ElFormItem>
          <ElFormItem label="申报数量" required><ElInput v-model="line.quantity" inputmode="decimal" :aria-label="`第${index + 1}项申报数量`" @input="dirty = true" /></ElFormItem>
          <p v-if="newLineRecs[line.localKey]" class="field-wide req-rec-inline" role="status">
            <template v-if="newLineRecs[line.localKey].recommendations?.length">
              建议存放层位：<strong>{{ newLineRecs[line.localKey].recommendations[0].path }}</strong>
              <span v-if="newLineRecs[line.localKey].recommendations[0].reasons?.length" class="labos-secondary">（{{ newLineRecs[line.localKey].recommendations[0].reasons.join('、') }}）</span>
              <ElTag v-if="newLineRecs[line.localKey].recommendations[0].crossRoomHint" size="small" type="warning" effect="plain">跨区域</ElTag>
            </template>
            <span v-else-if="newLineRecs[line.localKey].warnings?.length" class="req-rec-warn">建议存放：{{ newLineRecs[line.localKey].warnings[0] }}</span>
          </p>
          <details class="field-wide workbench-line-details"><summary>补充厂家或用途（选填）</summary><div class="workbench-form">
            <ElFormItem label="申报厂家"><ElInput v-model="line.manufacturer" :aria-label="`第${index + 1}项申报厂家`" maxlength="300" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="用途"><ElInput v-model="line.purpose" :aria-label="`第${index + 1}项用途`" maxlength="1000" @input="dirty = true" /></ElFormItem>
          </div></details>
        </div>
      </section>
      <div class="workbench-actions"><ElButton type="primary" native-type="submit" :disabled="locked" :loading="busy">{{ newRequestLines.length ? `保存协作草稿（${newRequestLines.length}项）` : '创建协作草稿' }}</ElButton><ElButton v-if="newRequestLines.length && cap('submitRequest')" :disabled="locked" :loading="busy" @click="saveEditor(false, true)">送主任审核</ElButton></div></ElForm></section>
    <section v-if="legacy && !loading" class="legacy-workbench" aria-label="旧申报只读工作台">
      <ElAlert type="warning" :closable="false" title="旧申报只读历史：不能在此修改或验收，旧数量未自动计入新库存。" />
      <p>{{ legacy.order.description || '无申报说明' }} · 原状态：{{ stateName(legacy.order.status) }} · 创建：{{ legacy.order.created_at }}</p>
      <h2>申报明细</h2><div class="labos-table"><ArtTable :data="legacy.items" :columns="legacyItemColumns" row-key="id" border :show-table-header="false" empty-height="auto" column-settings-key="material-legacy-request-items" /></div>
      <h2>验收历史</h2><p v-if="!legacy.events.length">无历史验收事件。</p><ul><li v-for="event in legacy.events" :key="event.id">{{ event.date }} · {{ stateName(event.type) }} · 明细 #{{ event.item_id }} · 数量 {{ formatScaled(event.qty_m) }}<template v-if="event.amount_cents !== undefined"> · 金额 {{ formatScaled(event.amount_cents, 100) }} 元</template><template v-if="event.reason"> · {{ event.reason }}</template></li></ul>
      <h2>固定原单与修订</h2><p v-if="!legacy.order.revision">草稿没有固定原单。</p><div v-else class="workbench-actions"><ElButton v-for="revision in legacyRevisions" :key="revision" @click="legacyOriginal(revision)">查看 r{{ revision }}</ElButton></div><ul><li v-for="revision in legacy.revisions" :key="revision.revision">r{{ revision.revision }} · {{ revision.created_at }} · {{ revision.reason }}</li></ul>
      <h2>历史附件</h2><p v-if="!legacy.files.length">无可读取附件。</p><ul><li v-for="file in legacy.files" :key="file.id"><ElButton link type="primary" @click="downloadLegacy(file)">{{ file.name }}</ElButton> · {{ file.size }} 字节</li></ul>
      <h2>承接未完成需求</h2>
      <p>由旧申报人本人逐项核对并映射到当前分类、区域和仓库。只创建新草稿，旧验收数量、旧库存和历史附件均不自动复制或记账；新单须重新提交和复核。旧归档仍可查询。</p>
      <p v-if="legacy.carryError" role="alert">{{ legacy.carryError }}</p>
      <p v-else-if="legacy.carry.exists">此旧单已承接。<ElButton v-if="legacy.carry.targetId" link type="primary" @click="router.push(`/materials/requests/${legacy.carry.targetId}/workbench`)">打开新申报 #{{ legacy.carry.targetId }}</ElButton><span v-else>新草稿已删除，不可重复承接。</span></p>
      <p v-else-if="!legacy.carryLines.length">没有需要承接的剩余需求。</p>
      <p v-else-if="!legacy.canCarry">只有具备申报权限的旧申报人本人可以承接。</p>
      <template v-else><div v-for="line in legacy.carryLines" :key="line.id" class="workbench-editor"><h3>{{ line.name }} · {{ line.spec }} · 剩余 {{ formatScaled(line.remaining_m) }} {{ line.unit }}</h3><p>旧分类 #{{ line.category_id }} · 旧区域 #{{ line.region_id }} · 旧仓库 {{ line.warehouse }} · {{ line.tracking_mode === 'unit' ? '逐件管理' : '数量管理' }}</p>
        <div class="workbench-form"><ElFormItem label="当前分类" required><ElSelect v-model="carryChoices[line.id].categoryId" filterable :disabled="locked" @change="dirty = true"><ElOption v-for="row in categories" :key="row.id" :value="row.id" :label="row.name" /></ElSelect></ElFormItem>
          <ElFormItem label="当前区域" required><ElSelect v-model="carryChoices[line.id].regionId" filterable :disabled="locked" @change="dirty = true"><ElOption v-for="row in regions" :key="row.id" :value="row.id" :label="row.name" /></ElSelect></ElFormItem>
          <ElFormItem label="当前仓库" required><ElSelect v-model="carryChoices[line.id].warehouse" :disabled="locked" @change="dirty = true"><ElOption v-for="row in meta?.warehouses" :key="row.code" :value="row.code" :label="row.name" /></ElSelect></ElFormItem>
          <ElFormItem :label="line.tracking_mode === 'unit' ? '匹配当前物资（必选）' : '匹配当前物资（选填）'" :required="line.tracking_mode === 'unit'" class="field-wide"><ElSelect v-model="carryChoices[line.id].catalogId" filterable remote :remote-method="searchCatalog" clearable :disabled="locked" @change="dirty = true"><ElOption v-for="row in matchingCarryCatalog(line)" :key="row.id" :value="row.id" :label="`${row.name} · ${row.spec} · ${row.unit}`" /></ElSelect></ElFormItem></div>
      </div><ElButton type="primary" :disabled="locked || conflict" @click="carryLegacy">确认承接为新草稿</ElButton></template>
    </section>
    <section v-if="legacyIssue && !loading" class="legacy-workbench" aria-label="旧领用只读工作台">
      <ElAlert type="warning" :closable="false" title="旧领用只读历史；旧库存未自动计入当前库存。" />
      <h2>{{ legacyIssue.issue.snapshot.name }} · {{ legacyIssue.issue.snapshot.spec }}</h2>
      <p>旧领用 #{{ legacyIssue.issue.id }} · {{ stateName(legacyIssue.issue.status) }} · {{ formatScaled(legacyIssue.issue.qty_m) }} {{ legacyIssue.issue.snapshot.unit }}</p>
      <p>批次：{{ legacyIssue.issue.batch || '无批次' }} · 有效期：{{ legacyIssue.issue.expiry_date || '无有效期' }} · 原仓库：{{ legacyIssue.issue.warehouse }} · 用途：{{ legacyIssue.issue.purpose }}</p>
      <p v-if="legacyIssue.issue.amount_cents !== undefined">历史金额：{{ formatScaled(legacyIssue.issue.amount_cents, 100) }} 元</p>
      <h2>承接旧待发放申请</h2><p>由原申请人选择已在当前库存中建立的同物资、同批次和有效期，创建新的待发放申请；此操作不预占或扣减库存。后续须重新办理发放和独立复核。</p>
      <p v-if="legacyIssue.carry.exists">此旧申请已承接。<ElButton v-if="legacyIssue.carry.targetId" link type="primary" @click="router.push(`/materials/issues/${legacyIssue.carry.targetId}/workbench`)">打开新领用 #{{ legacyIssue.carry.targetId }}</ElButton><span v-else>新领用已删除，不可重复承接。</span></p>
      <p v-else-if="!legacyIssue.canCarry">只有具备申请权限的旧申请人可承接待发放申请。</p>
      <template v-else><ElForm label-position="top"><ElFormItem label="选择同物资、批次及有效期的当前库存" required><ElSelect v-model="selectedBatchKey" filterable remote :remote-method="searchBatches" :disabled="locked" @change="dirty = true"><ElOption v-for="batch in matchingLegacyIssueBatches" :key="issueBatchKey(batch)" :value="issueBatchKey(batch)" :label="`${batch.name} · ${batch.spec} · ${batch.manufacturer || '厂家未填'} · ${batch.regionName} · ${batch.warehouse} · ${batch.batch || '无批号'} · ${batch.expiryDate || '无有效期'} · 可用${formatScaled(batch.qtyM)}${batch.unit}`" /></ElSelect></ElFormItem></ElForm><p v-if="!matchingLegacyIssueBatches.length">当前未找到匹配批次；请先按实际盘点及期初流程建立对应库存。</p><ElButton type="primary" :disabled="locked || conflict || !selectedBatch" @click="carryLegacyIssue">确认承接旧领用</ElButton></template>
    </section>
    <p v-if="loading" role="status">正在读取当前任务…</p>
    <MaterialScanner v-model="scannerVisible" :batch-scan="scanIssueUnit" :batch-error="error" :batch-count="dispatchCodes.length" :batch-total="Number(record?.qtyM || 0) / 1000" />
    <CameraCaptureSheet v-if="arrivalCameraLoaded" v-model="arrivalCameraOpen" title="拍摄到货清单" hint="对准送货单或验收清单，点击快门拍照" file-prefix="arrival-sheet" @captured="onArrivalCameraCaptured" />
    <MaterialReceiptEventDialog v-model="eventDetail" :warehouse-name="warehouseName" :view-amount="cap('viewAmount')" :locked="locked" @print="printReceiptLabels">
      <template #actions>
        <ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && cap('reverseReceipt')" type="danger" plain :disabled="locked" @click="reverseSelectedEvent()">整笔冲正</ElButton>
        <ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && cap('withdrawReceipt')" :disabled="locked" @click="reverseSelectedEvent('withdraw')">撤销验收</ElButton>
      </template>
    </MaterialReceiptEventDialog>
    <MaterialReceiptLabels v-if="labelReceipt" :receipt="labelReceipt" :meta="meta || null" @close="labelReceipt = null" />
    <ElDialog :model-value="Boolean(revisionDetail)" title="修订记录" width="min(920px, calc(100% - 24px))" append-to-body @close="revisionDetail = null">
      <template v-if="revisionDetail"><p>修订原因：{{ revisionDetail.reason || '—' }}</p><div v-if="revisionChanges.length" class="revision-changes"><div v-for="change in revisionChanges" :key="change.path" class="revision-change"><strong>{{ change.path }}</strong><span>原值：{{ change.before }}</span><span>新值：{{ change.after }}</span></div></div><p v-else>没有字段变化。</p></template>
      <template #footer><ElButton @click="revisionDetail = null">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import PurchaseCatalogPicker from '@/components/labos/PurchaseCatalogPicker.vue'
import type { PurchaseItem } from '@/api/purchase-catalog' 
import { computed, defineAsyncComponent, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUserStore } from '@/store/modules/user'
import { ElMessageBox } from 'element-plus'
import { ArrowDown, ArrowLeft, Refresh, Plus, Close, Check, Printer, Download, Camera } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
const MaterialScanner = defineAsyncComponent(() => import('@/components/labos/MaterialScanner.vue'))
const CameraCaptureSheet = defineAsyncComponent(() => import('@/components/labos/CameraCaptureSheet.vue'))
const MaterialReturnForm = defineAsyncComponent(() => import('@/components/labos/MaterialReturnForm.vue'))
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import MaterialRequestActionDialog from '@/components/labos/MaterialRequestActionDialog.vue'
import MaterialRequestStage from '@/components/labos/MaterialRequestStage.vue'
import MaterialReceiptEventDialog from '@/components/labos/MaterialReceiptEventDialog.vue'
const MaterialReceiptLabels = defineAsyncComponent(() => import('@/components/labos/MaterialReceiptLabels.vue'))
import MaterialReceiptLocation from '@/components/labos/MaterialReceiptLocation.vue'
import {
  checkLocationConflict,
  recommendStorage,
  type ConflictCheckResult,
  type StorageRecommendationCandidate,
  type StorageRecommendationItem
} from '@/api/storage-recommend'
import { request, formatScaled, LabosError, secureId } from '@/api/labos-client'
const MaterialWatchPanel = defineAsyncComponent(() => import('@/components/labos/MaterialWatchPanel.vue'))
import { getMeta, allRows, queryString, type Meta } from '@/api/materials'
import { confirmLeave, useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { materialId, localDate, requiredText, scaledDecimal, workOperation, sendWorkOperation, stockIdentity,
  stockIdentityKey, resolveUnitScan, receiptDraft, receiptDraftChanged, receiptBody, receiptCatalog, issueUnitCodes, materialFile, validateArrivalFiles, readPendingReturn,
  originalPath, paperKinds, materialReportPath, materialDownload, canPrintReceipt, type MaterialRecord, type WorkOperation, type PaperKind } from '@/api/material-workbench'
import { departmentFillState, isDepartmentRequest, requestActionDetails, type RequestAction, type RequestActionTarget } from '@/api/material-request'
import type { ColumnOption } from '@/types/component'

const user = useUserStore()
const route = useRoute(), router = useRouter(), mode = computed(() => route.path.includes('/acceptance/') ? 'acceptance' : route.path.includes('/issues/') ? 'issues' : 'requests')
const issueMode = computed(() => mode.value === 'issues'), acceptanceMode = computed(() => mode.value === 'acceptance')
const isNew = computed(() => route.path.includes('/new/')), record = ref<MaterialRecord | null>(null), meta = ref<Meta | null>(null)
const legacyIssue = ref<MaterialRecord | null>(null)
const legacy = ref<MaterialRecord | null>(null), carryChoices = reactive<Record<string, MaterialRecord>>({})
const legacyRevisions = computed(() => legacy.value?.order.revision ? [1, ...legacy.value.revisions.map((r: MaterialRecord) => r.revision)] : [])
const loading = ref(false), preparing = ref(false), dirty = ref(false), error = ref(''), message = ref(''), refreshError = ref('')
const conflict = ref(false), latestRead = ref(false), fieldErrors = ref<MaterialRecord[]>([]), pendingOperation = ref<WorkOperation | null>(null)
const requestAction = ref<RequestActionTarget | null>(null)
const busy = computed(() => loading.value || preparing.value || Boolean(pendingOperation.value?.busy))
const uncertain = computed(() => Boolean(pendingOperation.value?.uncertain)), locked = computed(() => busy.value || uncertain.value)
const editor = ref<MaterialRecord | null>(null), tab = ref('items'), arrivalDate = ref(localDate()), defaults = reactive({ regionId: '' }), places = ref<string[]>([])
const returnTarget = ref<{ stockId?: string; unitCode?: string } | null>(null)
const categories = shallowRef<MaterialRecord[]>([]), regions = shallowRef<MaterialRecord[]>([]), catalogs = shallowRef<MaterialRecord[]>([]), drafts = reactive<Record<string, MaterialRecord>>({})
const catalogById = computed(() => {
  const map = new Map<string, MaterialRecord>()
  for (const row of catalogs.value) map.set(String(row.id), row)
  return map
})
const newRequestLines = ref<MaterialRecord[]>([])
const referencePrices = reactive<Record<string, MaterialRecord>>({})
const warningPicker = ref(false)
const warningPath = '/api/lab/materials/watch'
async function getReference(catalog: unknown) {
  if (!catalog || catalog === 'new') return
  const id = materialId(catalog)
  try { referencePrices[id] = await request(`${warningPath}/reference-price/${id}`) }
  catch { referencePrices[id] = { state: 'error' } }
}
function budget(price: string, quantity: string) {
  try {
    const priceParts = price.split('.')
    const priceUnits = BigInt(priceParts[0]) * 10000n + BigInt((priceParts[1] || '').padEnd(4, '0'))
    const cents = (priceUnits * BigInt(scaledDecimal(quantity, 3, '申报数量')) + 50000n) / 100000n
    return `${cents / 100n}.${String(cents % 100n).padStart(2, '0')}`
  } catch { return '' }
}
function referenceText(state: string, price?: string, quantity = '', unit = '') {
  if (state === 'pending') return '成本不完整（待补价）'
  if (state === 'error') return '暂无法读取库存均价'
  if (state === 'unavailable' || !price) return '暂无库存均价'
  const estimate = budget(price, quantity)
  return `${price} 元${unit ? '/' + unit : ''}${estimate ? ` · 预计 ${estimate} 元` : ''}`
}
function liveReference(line: MaterialRecord) {
  const data = referencePrices[String(line.catalogId)]
  if (!data) return '正在读取库存参考均价…'
  return `${data.qtyM === undefined ? '' : `当前可用库存 ${formatScaled(Number(data.qtyM))} ${line.unit || ''} · `}${referenceText(data.state, data.price, line.quantity, line.unit)}`
}
async function warningLine(key: string) {
  const row = await request<MaterialRecord>(`${warningPath}/${encodeURIComponent(key)}`)
  if (row.requested) throw new Error('该预警已关联申报，请刷新预警单。')
  if (!catalogs.value.some(item => item.id === row.catalogId)) catalogs.value.unshift({ ...row, id: row.catalogId })
  void getReference(row.catalogId)
  return { localKey: secureId(), warningId: key, catalogId: row.catalogId, name: row.name, spec: row.spec, unit: row.unit, categoryId: row.categoryId || '', regionId: row.regionId || '', quantity: '', purpose: '', manufacturer: '' }
}
async function addWarningToDraft(row: MaterialRecord) {
  try {
    const line = await warningLine(row.id)
    if (!alive || !record.value?.canAddItem) return
    const context = openEditor('item')
    if (context) { Object.assign(context.data, line); warningPicker.value = false; dirty.value = true }
  } catch (caught) { report(caught) }
}
const events = ref<MaterialRecord[]>([]), eventPage = ref(1), eventTotal = ref(0), arrivals = ref<MaterialRecord[]>([]), arrivalPage = ref(1), arrivalTotal = ref(0)
const revisions = ref<MaterialRecord[]>([]), attachments = ref<MaterialRecord[]>([]), attachmentKind = ref<'request' | 'receipt'>('request'), attachmentOwner = ref(0)
const arrivalData = ref<MaterialRecord | null>(null), arrivalFiles = ref<File[]>([]), arrivalReason = ref(''), arrivalConflict = ref(false), arrivalCameraOpen = ref(false), arrivalCameraLoaded = ref(false)
const attachmentFile = ref<File | null>(null), eventDetail = ref<MaterialRecord | null>(null), revisionDetail = ref<MaterialRecord | null>(null)
const revisionChanges = computed(() => {
  const names: Record<string, string> = { title: '申报主题', description: '说明', items: '明细', name: '物资名称', spec: '规格', unit: '单位', quantity: '数量', qtyM: '数量（千分单位）', manufacturer: '厂家', purpose: '用途', regionName: '区域', categoryName: '分类', warehouse: '仓库', batch: '批号', expiryDate: '有效期', code: '编码' }
  const changes: { path: string; before: string; after: string }[] = []
  const display = (value: unknown) => value === null || value === undefined || value === '' ? '—' : String(value)
  function compare(before: any, after: any, path: string) {
    if (JSON.stringify(before) === JSON.stringify(after)) return
    if ((before && typeof before === 'object') || (after && typeof after === 'object')) {
      const keys = new Set([...Object.keys(before || {}), ...Object.keys(after || {})])
      for (const key of keys) compare(before?.[key], after?.[key], [path, /^\d+$/.test(key) ? `第${Number(key) + 1}项` : names[key] || key].filter(Boolean).join(' / '))
      return
    }
    changes.push({ path, before: display(before), after: display(after) })
  }
  if (revisionDetail.value) compare(revisionDetail.value.before, revisionDetail.value.after, '')
  return changes
})
const labelReceipt = ref<MaterialRecord | null>(null)
const scannerVisible = ref(false)
const issueBatchKey = (row: MaterialRecord) => JSON.stringify([stockIdentityKey(row), String(row.id)])
const selectedBatchKey = ref(''), batches = ref<MaterialRecord[]>([])
const chosenIssueBatch = ref<MaterialRecord>()
const selectedBatch = computed(() => batches.value.find(row => issueBatchKey(row) === selectedBatchKey.value) ?? chosenIssueBatch.value)
let alive = true, loadTicket = 0, readTicket = 0, catalogTicket = 0, batchTicket = 0, arrivalTicket = 0
let scannerEditor: MaterialRecord | null = null
let pendingSuccess: ((result: MaterialRecord) => Promise<void> | void) | null = null
const cap = (key: string) => Boolean(meta.value?.capabilities[key])
const receiptSections: Record<string, string> = { arrivals: '到货复核与资料', attachments: '申报附件', revisions: '原提交版／修订' }
const reviewReason = reactive<Record<number,string>>({})
const receivable = computed(() => ['submitted', 'partial'].includes(record.value?.status) && cap('receive'))
const selectedItems = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0 && drafts[item.id]?.selected))
const eligible = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0))
const receiptBlockers = computed(() => {
  const reasons: string[] = []
  if (conflict.value) reasons.push('单据版本或库存状态已变化，请读取并核对最新状态。')
  if (!receivable.value) return []
  if (!selectedItems.value.length) reasons.push(eligible.value.length ? '请勾选本次到货的物资。' : '没有剩余待验物资。')
  for (const item of selectedItems.value) {
    try { receiptBody(item, drafts[item.id], catalogs.value) }
    catch (caught) { reasons.push(`${item.name}：${caught instanceof Error ? caught.message : '请检查填写内容。'}`) }
  }
  return reasons
})
const someSelected = computed(() => selectedItems.value.length > 0), allSelected = computed(() => eligible.value.length > 0 && selectedItems.value.length === eligible.value.length)
const canUploadAttachment = computed(() => attachmentKind.value === 'receipt' ? cap('receive') && cap('viewAmount') : record.value?.canEditHeader)
const hasDirty = computed(() => dirty.value || Object.values(drafts).some(receiptDraftChanged) || arrivalFiles.value.length > 0 || Boolean(arrivalReason.value.trim()))
useUnsavedChanges({ dirty: hasDirty, busy, uncertain, onBlocked: value => { error.value = value } })
const labels: Record<string, string> = { draft: '草稿', submitted: '已提交', cancelled: '已作废', pending: '待办理', pending_review: '待复核', review_approved: '审核通过 · 待提交', returned: '已退回', partial: '部分验收', done: '已验收', closed: '差缺结案', acceptance: '合格验收', rejection: '拒收', withdrawal: '验收撤销', reversal: '整笔冲正', close: '差缺结案', issued: '已发放', rejected: '已驳回' }
const stateName = (value: string) => labels[value] || value || '—'
const money = (value: unknown, pending = false) => !cap('viewAmount') ? '无金额读取权限' : pending ? '金额待补' : Number.isSafeInteger(value) ? formatScaled(value, 100) + ' 元' : '—'
const warehouseName = (code: string) => meta.value?.warehouses.find(row => row.code === code)?.name || code
const itemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 96, useSlot: true, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 82, showOverflowTooltip: true },
  { prop: 'unit', label: '单位', width: 46 },
  ...[['qtyM', '申报量'], ['acceptedQtyM', '已验量'], ['remainingQtyM', '剩余量']].map(([prop, label]) =>
    ({ prop, label, width: 58, align: 'right', useSlot: true, slotName: 'number' }))
]
const legacyItemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资', minWidth: 144, formatter: row => `${row.name} · ${row.spec}`, className: 'labos-name-cell' },
  { prop: 'qty_m', label: '申报数量', minWidth: 100, formatter: row => `${formatScaled(row.qty_m)} ${row.unit}` },
  { prop: 'warehouse', label: '仓库', minWidth: 100 },
  { prop: 'purpose', label: '厂家／用途', minWidth: 140, formatter: row => `${row.manufacturer || '—'} / ${row.purpose || '—'}` }
]
const closedColumn = computed<ColumnOption[]>(() => record.value?.items?.some((row: MaterialRecord) => row.closedQtyM) ?
  [{ prop: 'closedQtyM', label: '结案量', width: 58, align: 'right', useSlot: true, slotName: 'number' }] : [])
const rowActions = { prop: 'actions', label: '操作', width: 184, useSlot: true, className: 'labos-action-cell' }
const requestColumns = computed<ColumnOption[]>(() => [...itemColumns, ...closedColumn.value,
  { prop: 'referencePrice', label: '库存参考均价 / 预计金额', minWidth: 160, formatter: row => referenceText(row.referencePriceState, row.referencePrice, formatScaled(row.qtyM), row.unit) },
  { prop: 'manufacturer', label: '厂家', minWidth: 70, formatter: row => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', minWidth: 60 },
  { prop: 'suggestedLocation', label: '建议存放层位', minWidth: 165, useSlot: true },
  { prop: 'code', label: '物资编码', minWidth: 100, formatter: row => row.code || '待关联' },
  { prop: 'purchaseCode', label: '公司存货编码', minWidth: 100, formatter: row => row.purchaseCode || '—' },
  { prop: 'authorName', label: '填报人', minWidth: 60 },
  { prop: 'purpose', label: '用途', minWidth: 74, showOverflowTooltip: true }, rowActions])
const acceptanceColumns = computed<ColumnOption[]>(() => [
  { prop: 'selected', label: '本次', width: 48, useSlot: true, disabled: true, className: 'labos-check-cell' },
  { ...itemColumns[0], disabled: true },
  ...itemColumns.filter(column => column.prop === 'remainingQtyM'),
  { prop: 'quantity', label: '本次合格量', minWidth: 90, useSlot: true, disabled: true },
  { prop: 'location', label: '实际入库（仓库／库位）', minWidth: 186, useSlot: true, disabled: true, className: 'receipt-card-input' }, { ...rowActions, width: 120 }
])
function receiptRowClass({ row }: { row: MaterialRecord }) {
  const draft = drafts[row.id]
  return draft?.selected || draft?.expanded ? 'receipt-card-editing' : ''
}
const eventColumns: ColumnOption[] = [
  { prop: 'eventMaterial', label: '物资', minWidth: 120, useSlot: true, className: 'labos-name-cell' },
  { prop: 'label', label: '标签', width: 104, useSlot: true, disabled: true },
  { prop: 'eventType', label: '事件／日期', minWidth: 110, useSlot: true },
  { prop: 'eventQuantity', label: '数量', minWidth: 75, useSlot: true },
  { prop: 'eventLocation', label: '入库仓库／库位', minWidth: 110, useSlot: true },
  { ...rowActions, width: 112 }
]
const issueBatchDates = (batch: MaterialRecord) => `批号：${batch.batch || '未填写'} · 有效期：${batch.expiryDate || '未填写'}`
const issueBatchLocation = (batch: MaterialRecord) => [batch.manufacturer || '厂家未填', batch.regionName, meta.value?.warehouses.find(w => w.code === batch.warehouse)?.name || batch.warehouse, batch.location].filter(Boolean).join(' · ')
const issueFields = computed(() => {
  const row = record.value
  if (!row) return []
  const unit = row.snapshot?.unit
  return [
    ['单号', row.no], ['申请人', (row.guestBorrow ? '无账号：' : '') + row.creatorName],
    ['申请时间', row.createdAt], ['状态', stateName(row.status)],
    ['物资／规格', row.snapshot?.name + ' · ' + row.snapshot?.spec],
    ...(row.stockIncident ? [['来源', '库内异常隔离']] : []),
    ...(row.damagedQtyM ? [['损坏待处理', `${formatScaled(row.damagedQtyM)} ${unit}`]] : []),
    ...(row.lostQtyM ? [['丢失／报废', `${formatScaled(row.lostQtyM)} ${unit}`]] : []),
    ['厂家', row.manufacturer || '未填写'], ['申请数量', `${formatScaled(row.qtyM)} ${unit}`],
    ['区域／仓库', row.snapshot?.regionName + ' / ' + warehouseName(row.warehouse)],
    ['批次／有效期', (row.batch || '未填') + ' / ' + (row.expiryDate || '未填')],
    ['位置', row.location], ['用途', row.purpose], ['办理人', row.operatorName || '待办理'],
    ['实际收领人', row.recipientName || '待确认'], ['复核人／时间', (row.reviewerName || '待复核') + ' / ' + (row.processedAt || '')],
    ['办理原因', row.reason], ...(cap('viewAmount') ? [['金额', row.status === 'issued' ? money(row.amountCents, row.amountPending) : '未记账']] : [])
  ]
})
interface Field { key: string; label: string; required?: boolean; wide?: boolean; type?: string; max?: number; decimal?: boolean; disabled?: boolean; options?: { value: string | number; label: string }[] }
const options = (rows: MaterialRecord[]) => rows.map(row => ({ value: row.id, label: row.name }))
const catalogOptions = computed(() => catalogs.value.map(row => ({ value: row.id, label: `${row.name} · ${row.spec} · ${row.unit}` })))
const newCatalogFields = computed<Field[]>(() => [ { key: 'newName', label: '物资名称', required: true }, { key: 'newSpec', label: '规格', required: true }, { key: 'newUnit', label: '基本单位', required: true }, { key: 'newCategoryId', label: '分类', required: true, options: options(categories.value) }, { key: 'newTrackingMode', label: '管理方式', options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '数量管理' }] }, { key: 'newRemark', label: '档案备注' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' } ])
const editorTitle = computed(() => ({ item: editor.value?.item ? '编辑申报物资' : '连续填报物资', header: '标题与说明', catalog: '建档并关联申报', 'reopen-shared': '设置填报截止时间', 'delete-item': '删除明细', close: '差缺结案', withdraw: '撤销验收', reverse: '整笔冲正', attachment: '上传附件', 'remove-attachment': '移除附件', 'issue-create': '申请领用', issue: '批准并发放', approve: '复核通过并发放', 'review-reject': '复核驳回', reject: '驳回申请', cancel: '取消申请' })[editor.value?.mode as string] || '录入')
const editorFields = computed<Field[]>(() => {
  const context = editor.value; if (!context) return []
  const reason = { key: 'reason', label: '操作原因', required: true, wide: true, type: 'textarea' }
  if (context.mode === 'reopen-shared') return [{ key: 'collaborativeDeadline', label: '填报截止时间（选填，本地时间）', type: 'datetime-local', wide: true }]
  if (context.mode === 'header') return [{ key: 'title', label: '申报主题', required: true, wide: true }, { key: 'description', label: '说明', type: 'textarea', wide: true, max: 5000 }, ...(record.value?.status === 'submitted' ? [reason] : [])]
  if (context.mode === 'item' || context.mode === 'catalog') { const protectedIdentity = Boolean(context.item?.identityLocked || context.item?.hasEvents || context.item?.acceptedQtyM || context.item?.closedQtyM), linked = Boolean(context.data.catalogId)
    return [...(context.mode === 'item' ? [{ key: 'catalogId', label: '先查询已有物资', wide: true, disabled: protectedIdentity, options: catalogOptions.value }] : []),
      { key: 'name', label: '物资名称', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) }, { key: 'spec', label: '规格', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) },
      { key: 'unit', label: '单位', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity), max: 30 }, { key: 'categoryId', label: '分类', required: true, options: options(categories.value) },
      ...(context.mode === 'catalog' ? [{ key: 'trackingMode', label: '管理方式', required: true, options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '按数量管理' }] }, { key: 'remark', label: '档案备注', type: 'textarea' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' }, reason] : [
        { key: 'regionId', label: '归属区域', required: true, disabled: protectedIdentity, options: options(regions.value) },
        { key: 'quantity', label: '申报数量', required: true, decimal: true }, { key: 'manufacturer', label: '申报厂家' }, { key: 'purpose', label: '用途', type: 'textarea', wide: true }, ...(record.value?.status === 'submitted' ? [reason] : [])])]
  }
  if (context.mode === 'issue-create') return [{ key: 'quantity', label: '申请数量', required: true, decimal: true }, { key: 'purpose', label: '领用用途', required: true, type: 'textarea' }]
  if (context.mode === 'issue') return record.value?.trackingMode === 'unit' ? [{ key: 'unitCodes', label: '本次实际发放的单件编号（空白或换行分隔）', required: true, type: 'textarea' }] : (record.value?.openedBottles || []).length ? [{ key: 'openedBottleId', label: '发放来源', options: [{value: '', label: '普通库存（不动开封余量）'}, ...(record.value?.openedBottles || []).map((bottle: MaterialRecord) => ({value:String(bottle.id), label:`开封瓶 #${bottle.id} · ${bottle.openedDate} · 余 ${bottle.measureUnit ? `${bottle.measuredRemainder} ${bottle.measureUnit}` : `${formatScaled(bottle.remainingQtyM)} ${record.value?.snapshot?.unit}` }`}))] }] : []
  if (context.mode === 'approve') return []
  if (context.mode === 'attachment') return context.attachmentKind === 'receipt' || record.value?.status === 'submitted' ? [reason] : []
  if (context.mode === 'delete-item') return []
  return [reason]
})

async function load() {
  chosenIssueBatch.value = undefined
  newRequestLines.value = []
  returnTarget.value = null
  const current = ++loadTicket; loading.value = true; error.value = ''; message.value = ''; refreshError.value = ''; record.value = null; legacy.value = null; legacyIssue.value = null; editor.value = null; eventDetail.value = null; revisionDetail.value = null; arrivalData.value = null; arrivalFiles.value = []; arrivalReason.value = ''; attachmentFile.value = null; selectedBatchKey.value = ''; scannerVisible.value = false; dirty.value = false; tab.value = 'items'; conflict.value = false
  Object.keys(drafts).forEach(key => delete drafts[key])
  Object.keys(storageRecs).forEach(key => delete storageRecs[key])
  Object.keys(storageConflicts).forEach(key => delete storageConflicts[key])
  rulesConfigured.value = false
  try {
    const [newMeta, categoryData, regionData, catalogData, locationData] = await Promise.all([
      getMeta(),
      allRows<MaterialRecord>('/api/materials/categories'),
      allRows<MaterialRecord>('/api/materials/regions'),
      request<MaterialRecord>('/api/materials/catalog?pageSize=50'),
      acceptanceMode.value ? request<{ items: MaterialRecord[] }>('/api/lab/materials/storage-places').catch(() => null) : Promise.resolve(null)
    ])
    if (!alive || current !== loadTicket) return
    meta.value = newMeta; categories.value = categoryData; regions.value = regionData; catalogs.value = catalogData.items
    if (acceptanceMode.value && cap('manageLocation') && locationData) {
      places.value = locationData.items.filter(place => place.effectiveActive).map(place => String(place.path))
    }
    if (isNew.value) {
      if (issueMode.value) {
        if (!cap('createIssue')) throw new Error('没有领用申请权限。')
        await searchBatches('', true); if (!alive || current !== loadTicket) return
        editor.value = { mode: 'issue-create', data: { quantity: '', purpose: '' } }
      } else {
        editor.value = { mode: 'new-request', data: { title: '', scope: '', description: '', collaborativeDeadline: '', collaborativeOpen: true, sendNotice: false } }
        if (typeof route.query.warning === 'string' && !newRequestLines.value.length) {
          const line = await warningLine(route.query.warning)
          if (!alive || current !== loadTicket) return
          newRequestLines.value.push(line)
          editor.value.data.title = '库存预警补货申报'
        }
      }
    } else {
      const id = materialId(route.params.id)
      if (issueMode.value && route.query.archiveId !== undefined) {
        const archiveId = materialId(route.query.archiveId), historical = await request<MaterialRecord>(`/api/materials/legacy-archives/${archiveId}/issues/${id}`)
        if (!alive || current !== loadTicket) return
        legacyIssue.value = historical; await searchBatches(historical.issue.snapshot.name || ''); return
      }
      let data: MaterialRecord
      try { if (!issueMode.value && route.query.archiveId !== undefined) throw new LabosError('历史归档', 404); data = await request<MaterialRecord>(`/api/materials/${issueMode.value ? 'issues' : 'requests'}/${id}`) }
      catch (caught) {
        if (!(caught instanceof LabosError) || caught.status !== 404) throw caught
        if (issueMode.value) { const historical = await request<MaterialRecord>(`/api/materials/legacy-archives/issues/${id}`); if (alive && current === loadTicket) { legacyIssue.value = historical; await searchBatches(historical.issue.snapshot.name || '') }; return }
        const archiveQuery = route.query.archiveId === undefined ? '' : `?archiveId=${materialId(route.query.archiveId)}`
        const historical = await request<MaterialRecord>(`/api/materials/legacy-archives/requests/${id}/workbench${archiveQuery}`)
        if (alive && current === loadTicket) { legacy.value = historical; Object.keys(carryChoices).forEach(key => delete carryChoices[key]); for (const line of historical.carryLines) carryChoices[line.id] = { categoryId: '', regionId: '', warehouse: '', catalogId: '' } }
        return
      }
      if (!alive || current !== loadTicket) return
      record.value = issueMode.value ? data.issue : data; syncDrafts()
      prefillAcceptance()
      if ((acceptanceMode.value && cap('manageLocation')) || (!issueMode.value && !acceptanceMode.value && record.value?.items?.length)) {
        void loadLocalRecommendations()
      }
      if (acceptanceMode.value && route.query.eventId === undefined && route.query.itemId === undefined && (cap('reviewReceipt') || cap('receive'))) {
        try {
          await readArrivals()
          if (alive && current === loadTicket && arrivals.value.some(row => row.status === 'pending')) tab.value = 'arrivals'
        } catch (caught) { if (alive && current === loadTicket) refreshError.value = '未能读取到货复核记录：' + (caught instanceof Error ? caught.message : '请重试。') }
      }
      if (!issueMode.value && route.query.eventId !== undefined) {
        const eventId = materialId(route.query.eventId), itemId = route.query.eventItemId === undefined ? undefined : materialId(route.query.eventItemId)
        const history = await allRows<MaterialRecord>('/api/materials/receipts', { requestId: id, itemId })
        if (!alive || current !== loadTicket) return
        const selected = history.find(row => String(row.id) === eventId && String(row.requestId) === id)
        if (!selected) throw new Error('指定验收事件不属于当前申报单，或已无法读取。')
        eventDetail.value = selected; tab.value = 'events'; eventPage.value = 1; await readEvents()
      }
    }
  } catch (caught) { if (alive && current === loadTicket) error.value = caught instanceof Error ? caught.message : '读取失败。' }
  finally {
    if (alive && current === loadTicket) {
      loading.value = false
      if (issueMode.value && record.value?.status === 'issued' && cap('adjustStock')) {
        try {
          if (readPendingReturn(user.info.userId, record.value.id) || route.query.action === 'return') {
            beginReturn(route.query.returnStock, route.query.returnUnit)
          }
        } catch (caught) { report(caught) }
      }
      if (mode.value === 'requests' && record.value?.canAddItem && route.query.addItem === '1') {
        openEditor('item')
        const query = { ...route.query }; delete query.addItem
        await router.replace({ path: route.path, query })
      }
      if (acceptanceMode.value && typeof route.query.itemId === 'string' && drafts[route.query.itemId]) focusError({ itemId: route.query.itemId })
    }
  }
}
function prefillAcceptance() {
  if (!acceptanceMode.value || typeof route.query.itemId !== 'string') return
  const id = materialId(route.query.itemId), row = drafts[id]
  if (!row || !record.value?.items.some((item: MaterialRecord) => String(item.id) === id && item.remainingQtyM > 0)) throw new Error('指定待验物资不存在或已处理完毕，请核对当前单据。')
  if (typeof route.query.batch === 'string') { if (route.query.batch.length > 100) throw new Error('扫码批号过长，请重新核对。'); row.batch = route.query.batch }
  if (typeof route.query.expiryDate === 'string') {
    const date = route.query.expiryDate
    if (date && (!/^\d{4}-\d{2}-\d{2}$/.test(date) || !Number.isFinite(Date.parse(date + 'T00:00:00Z')) || new Date(date + 'T00:00:00Z').toISOString().slice(0, 10) !== date)) throw new Error('扫码有效期无效，请重新核对。')
    row.expiryDate = date
  }
  row.expanded = true
}
function syncDrafts() { for (const item of record.value?.items || []) if (!drafts[item.id]) drafts[item.id] = receiptDraft(item, arrivalDate.value) }
function chooseReceipt(item: MaterialRecord) {
  dirty.value = true
  const row = drafts[item.id]
  if (row.selected && !item.catalogId) row.expanded = true
  if (row.selected && row.warehouse && item.catalogId) void readPosition(item).catch(() => undefined)
}
function selectAll(value: boolean) {
  if (locked.value || !receivable.value) return
  const posQueue: MaterialRecord[] = []
  eligible.value.forEach((item: MaterialRecord) => {
    drafts[item.id].selected = value
    dirty.value = true
    const row = drafts[item.id]
    if (value && !item.catalogId) row.expanded = true
    if (value && row.warehouse && item.catalogId) posQueue.push(item)
  })
  if (posQueue.length) {
    let idx = 0
    const worker = async () => {
      while (idx < posQueue.length) {
        const next = posQueue[idx++]
        await readPosition(next).catch(() => undefined)
      }
    }
    void Promise.all(Array.from({ length: Math.min(6, posQueue.length) }, worker))
  }
}
function applyDate() { for (const row of Object.values(drafts)) if (!row.dateOverride) row.date = arrivalDate.value; dirty.value = true }
function back() { router.push({ path: `/materials/${mode.value}`, query: route.query }) }
function original(revision: number) { router.push({ path: `/materials/original/${record.value!.id}`, query: { revision: String(revision) } }) }
function openPaper(kind: PaperKind, source?: string) { router.push({ name: 'RequestOriginal', params: { id: record.value!.id }, query: { revision: String(record.value!.revision), kind, source } }) }
async function downloadDepartmentSummary() {
  if (!record.value || locked.value) return
  try { await materialDownload(`/api/lab/materials/requests/${materialId(record.value.id)}/summary.xlsx`, `部门申报汇总-${record.value.id}.xlsx`) } catch (caught) { report(caught) }
}
async function downloadOriginal() { try { await materialDownload(originalPath(record.value!.id, record.value!.revision, true), `申报原单-${record.value!.id}-r${record.value!.revision}.xlsx`) } catch (caught) { report(caught) } }
async function downloadReport(version: string) {
  if (locked.value || !record.value || !cap('export')) return
  if (version === 'snapshot') { await downloadOriginal(); return }
  if (!['current', 'original'].includes(version) || version === 'original' && !record.value.revision) return
  try { await materialDownload(materialReportPath('requests', { requestId: record.value.id, version }), `申报${version === 'original' ? '原提交' : '当前'}完整报表-${record.value.id}.xlsx`) } catch (caught) { report(caught) }
}
function printReceiptLabels(row: MaterialRecord) {
  if (canPrintReceipt(row)) { eventDetail.value = null; labelReceipt.value = row }
}
function units(query: Record<string, number>) { router.push({ path: '/materials/tools', query: { mode: 'units', ...query } }) }
function canBuildCatalog(item: MaterialRecord) { return cap('manageCatalog') && item.canEdit && !item.catalogId && !item.identityLocked && !item.hasEvents && !item.acceptedQtyM && !item.closedQtyM }
function report(caught: unknown) { error.value = caught instanceof Error ? caught.message : '操作失败。' }
function reverseSelectedEvent(action: 'reverse' | 'withdraw' = 'reverse') {
  const source = eventDetail.value, item = record.value?.items.find((row: MaterialRecord) => row.id === source?.itemId)
  if (locked.value || !source || source.type !== 'acceptance' || source.reversed || !cap(action === 'reverse' ? 'reverseReceipt' : 'withdrawReceipt') || !item) return
  eventDetail.value = null; openEditor(action, item, source)
}
function confirmDiscard() { return !hasDirty.value || window.confirm('有未保存的输入，确定放弃这些输入？') }
function closeEditor() { if (locked.value || !confirmDiscard()) return; editor.value = null; attachmentFile.value = null; dirty.value = false }
function openRequestAction(action: RequestAction) {
  if (locked.value || !record.value || !confirmDiscard()) return
  editor.value = null; attachmentFile.value = null; dirty.value = false
  requestAction.value = { action, row: record.value }
}
function requestActionApplied(target: RequestActionTarget, result: MaterialRecord) {
  if (target.action === 'delete') { back(); return }
  record.value = result
  message.value = `${requestActionDetails(target.action).label}成功。`
  syncDrafts()
}
function deadlineInput(value?: string) {
  if (!value) return ''
  const date = new Date(value)
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)
}
function openEditor(kind: string, item?: MaterialRecord, source?: MaterialRecord) {
  if (locked.value || editor.value && !confirmDiscard()) return
  const row = record.value, data: MaterialRecord = kind === 'header' ? { title: row?.title, description: row?.description, reason: '' }
    : kind === 'item' || kind === 'catalog' ? { catalogId: item?.catalogId || '', code: item?.code || '', name: item?.name || '', spec: item?.spec || '', unit: item?.unit || '', categoryId: item?.categoryId || '', regionId: item?.regionId || defaults.regionId, quantity: item ? formatScaled(item.qtyM) : '', manufacturer: item?.manufacturer || '', purpose: item?.purpose || '', reason: '', trackingMode: item?.trackingMode || 'unit', remark: '', casNumber: '', purity: '', storageConditions: '', sdsUrl: '' }
    : kind === 'reopen-shared' ? { collaborativeDeadline: deadlineInput(row?.collaborativeDeadline) }
    : { reason: '', unitCodes: '', recipientId: '', openedBottleId: '' }
  editor.value = { mode: kind, item, source, requestVersion: row?.version, itemVersion: item?.version, data: { ...data, purchaseCode: item?.purchaseCode || '', purchaseSpecLocked: Boolean(item?.purchaseCode) },
    ...(kind === 'attachment' ? { attachmentKind: attachmentKind.value, attachmentOwner: attachmentOwner.value } : {}) }
  attachmentFile.value = null
  error.value = ''; dirty.value = false
  if (kind === 'item') void getReference(data.catalogId)
  return editor.value
}
function beginReturn(stock?: unknown, unit?: unknown) {
  if (locked.value || !record.value || !cap('adjustStock')) return
  error.value = ''; message.value = ''
  returnTarget.value = { stockId: typeof stock === 'string' ? stock : undefined, unitCode: typeof unit === 'string' ? unit : undefined }
}
function addRequestLine() {
  if (locked.value || newRequestLines.value.length >= 50) return
  const previous = newRequestLines.value.at(-1)
  newRequestLines.value.push({ localKey: secureId(), catalogId: '', name: '', spec: '', unit: '', categoryId: '', regionId: previous?.regionId || '', quantity: '', manufacturer: '', purpose: '' })
}
function removeRequestLine(index: number) {
  if (locked.value || !window.confirm('移除此项未保存的申报物资？')) return
  const removed = newRequestLines.value.splice(index, 1)[0]
  if (removed?.localKey) {
    if (newLineRecTimers[removed.localKey]) { clearTimeout(newLineRecTimers[removed.localKey]); delete newLineRecTimers[removed.localKey] }
    delete newLineRecs[removed.localKey]
  }
  dirty.value = true
}
function purchaseLabel(line: MaterialRecord) {
  return line.catalogId ? '公司存货编码（选填）' : '公司存货档案（未找到已有物资时）'
}
function selectPurchase(line: MaterialRecord, source: PurchaseItem | null) {
  if (source && line.catalogId && (source.name.toLowerCase() !== line.name.toLowerCase() ||
      source.unit.toLowerCase() !== line.unit.toLowerCase() || (source.spec && source.spec.toLowerCase() !== line.spec.toLowerCase()))) {
    error.value = '公司档案与已选物资的名称、规格或单位不一致。请核对后重新选择。'
    return
  }
  error.value = ''
  line.purchaseCode = source?.code || ''
  line.purchaseSpecLocked = Boolean(source?.spec)
  if (source && !line.catalogId) Object.assign(line, { code: '', name: source.name, spec: source.spec, unit: source.unit,
    categoryId: categories.value.find(row => row.name === source.categoryName)?.id || line.categoryId })
  dirty.value = true
  scheduleNewLineRecommend(line)
}
function newLineCatalogChanged(line: MaterialRecord) {
  if (line.warningId) delete line.warningId
  void getReference(line.catalogId)
  const master = catalogs.value.find(row => row.id === line.catalogId)
  const matchesReference = master && ['name', 'spec', 'unit'].every(key =>
    String(master[key]).toLowerCase() === String(line[key]).toLowerCase())
  if (!matchesReference) {
    line.purchaseCode = ''
    line.purchaseSpecLocked = false
  }
  if (master) Object.assign(line, { code: master.code, name: master.name, spec: master.spec, unit: master.unit, categoryId: master.categoryId })
  else line.code = ''
  scheduleNewLineRecommend(line)
  error.value = ''
  dirty.value = true
}
function editorChanged(key: string) {
  dirty.value = true
  const context = editor.value
  if (!context) return
  if (key === 'catalogId') newLineCatalogChanged(context.data)
}
let catalogTimer: ReturnType<typeof setTimeout> | undefined
let catalogCtrl: AbortController | undefined
let batchTimer: ReturnType<typeof setTimeout> | undefined
let batchCtrl: AbortController | undefined
function searchCatalog(q: string) {
  const current = ++catalogTicket
  if (catalogTimer) clearTimeout(catalogTimer)
  catalogCtrl?.abort()
  const activeScope = editor.value?.mode === 'new-request' ? (editor.value.data.scope || '') : (record.value?.scope || '')
  const run = async () => {
    const ctrl = new AbortController()
    catalogCtrl = ctrl
    try {
      const data = await request<MaterialRecord>('/api/materials/catalog?' + queryString({ q, pageSize: 50, ...(activeScope ? { scope: activeScope } : {}) }), { signal: ctrl.signal })
      if (alive && current === catalogTicket) catalogs.value = data.items
    } catch (caught) {
      if (alive && current === catalogTicket && !ctrl.signal.aborted) report(caught)
    } finally {
      if (catalogCtrl === ctrl) catalogCtrl = undefined
    }
  }
  if (q) catalogTimer = setTimeout(() => void run(), 250)
  else return run()
}
async function searchBatches(q: string, fromRoute = false) {
  const current = ++batchTicket
  if (batchTimer) clearTimeout(batchTimer)
  batchCtrl?.abort()
  const query: MaterialRecord = { q, pageSize: 50, detail: 1 }
  const run = async () => {
    const ctrl = new AbortController()
    batchCtrl = ctrl
    try {
      if (fromRoute && route.query.catalogId !== undefined) {
        query.catalogId = materialId(route.query.catalogId)
        if (route.query.regionId && route.query.warehouse) Object.assign(query, { regionId: materialId(route.query.regionId), warehouse: requiredText(route.query.warehouse, '仓库', 50), batch: String(route.query.batch || ''), expiryDate: String(route.query.expiryDate || '') })
      }
      const data = await request<MaterialRecord>('/api/materials/stock/batches?' + queryString(query), { signal: ctrl.signal })
      if (!alive || current !== batchTicket) return
      batches.value = data.items.filter((row: MaterialRecord) => row.qtyM > 0)
      if (fromRoute) {
        const matching = query.catalogId && query.regionId && query.warehouse ? batches.value.filter(row => Object.entries(query).filter(([key]) => !['q', 'pageSize', 'detail'].includes(key)).every(([key, value]) => String(row[key] ?? '') === String(value))) : []
        const match = route.query.stockId ? matching.find(row => String(row.id) === materialId(route.query.stockId)) : matching.length === 1 ? matching[0] : undefined
        selectedBatchKey.value = match ? issueBatchKey(match) : ''
        chosenIssueBatch.value = match
      }
    } catch (caught) { if (alive && current === batchTicket && !ctrl.signal.aborted) { report(caught); if (fromRoute) throw caught } }
    finally { if (batchCtrl === ctrl) batchCtrl = undefined }
  }
  if (q && !fromRoute) { batchTimer = setTimeout(() => void run(), 250); return }
  return run()
}
const dispatchCodes = computed(() => String(editor.value?.data.unitCodes || '').trim().split(/\s+/).filter(Boolean))
const dispatchReady = computed(() => {
  if (record.value?.trackingMode !== 'unit') return true
  try { issueUnitCodes(editor.value?.data.unitCodes || '', record.value.qtyM); return true } catch { return false }
})
function openIssueScanner() { if (locked.value || conflict.value || editor.value?.mode !== 'issue' || record.value?.trackingMode !== 'unit') return; scannerEditor = editor.value; scannerVisible.value = true }
async function scanIssueUnit(code: string) {
  const context = scannerEditor, issue = record.value
  if (locked.value || conflict.value || !context || context !== editor.value || context.mode !== 'issue' || issue?.trackingMode !== 'unit') return
  preparing.value = true
  try {
    const identity = stockIdentityKey(issue), result = await resolveUnitScan(code)
    const currentIssue = record.value
    if (!alive || context !== editor.value || !currentIssue || currentIssue.id !== issue.id || stockIdentityKey(currentIssue) !== identity) return
    if (result.kind !== 'unit' || result.unit?.status !== 'in_stock') throw new Error('请扫描在库的独立单件码，包装码或批次码不能指定实物。')
    if (stockIdentityKey(result.unit) !== identity) throw new Error('该单件的物资、区域、仓库、批次或有效期与本次领用不一致。')
    if (issue.snapshot?.stockSelection === 'exact-v1' && Number(result.unit.stockId) !== Number(issue.stockId)) throw new Error('该单件不属于本次指定厂家库存。')
    const codes = dispatchCodes.value
    if (codes.includes(result.unit.code)) throw new Error('该单件已添加，请勿重复扫描。')
    if (codes.length >= Math.min(1000, issue.qtyM / 1000)) throw new Error('已达到本次办理件数，请核对已选单件。')
    context.data.unitCodes = [...codes, result.unit.code].join('\n'); error.value = ''; dirty.value = true
    if (codes.length + 1 === issue.qtyM / 1000) scannerVisible.value = false
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
function chooseBatch() {
  chosenIssueBatch.value = batches.value.find(row => issueBatchKey(row) === selectedBatchKey.value)
  dirty.value = true
}
const matchingLegacyIssueBatches = computed(() => { const old = legacyIssue.value?.issue; return old ? batches.value.filter(row => row.name === old.snapshot.name && row.spec === old.snapshot.spec && row.unit === old.snapshot.unit && row.trackingMode === old.trackingMode && (row.batch || '') === (old.batch || '') && (row.expiryDate || '') === (old.expiry_date || '') && row.qtyM >= old.qty_m) : [] })
async function carryLegacyIssue() {
  if (!legacyIssue.value || !selectedBatch.value || !matchingLegacyIssueBatches.value.includes(selectedBatch.value) || locked.value || conflict.value) return
  if (!window.confirm('确认按已选当前批次承接为新待发放申请？此时不扣库存，后续仍须发放及独立复核。')) return
  try { const operation = workOperation(`/api/materials/legacy-archives/${materialId(legacyIssue.value.archiveId)}/issues/${materialId(legacyIssue.value.issue.id)}/carry`, { ...stockIdentity(selectedBatch.value), stockId: Number(materialId(selectedBatch.value.id)) }); await execute(operation, async result => { dirty.value = false; await router.push(`/materials/issues/${materialId(result.id)}/workbench`) }) } catch (caught) { report(caught) }
}
function matchingCarryCatalog(line: MaterialRecord) { return catalogs.value.filter(row => row.name === line.name && row.spec === line.spec && row.unit === line.unit && row.trackingMode === line.tracking_mode) }
async function carryLegacy() {
  if (!legacy.value || locked.value || conflict.value) return
  try {
    const lines = legacy.value.carryLines.map((line: MaterialRecord) => { const value = carryChoices[line.id]; if (!value?.warehouse) throw new Error('请逐项选择当前仓库。'); if (line.tracking_mode === 'unit' && !value.catalogId) throw new Error('逐件物资必须匹配当前物资。'); return { sourceItemId: Number(materialId(line.id)), categoryId: Number(materialId(value.categoryId)), regionId: Number(materialId(value.regionId)), warehouse: value.warehouse, ...(value.catalogId ? { catalogId: Number(materialId(value.catalogId)) } : {}) } })
    if (!window.confirm('确认仅将旧单剩余需求承接为新草稿？旧库存、旧验收及附件不会自动入账或复制。')) return
    const operation = workOperation(`/api/materials/legacy-archives/${materialId(legacy.value.archiveId)}/requests/${materialId(legacy.value.order.id)}/carry`, { lines })
    await execute(operation, async result => { dirty.value = false; await router.push(`/materials/requests/${materialId(result.id)}/workbench`) })
  } catch (caught) { report(caught) }
}
function legacyOriginal(revision: number) { if (legacy.value) router.push({ path: `/materials/original/${materialId(legacy.value.order.id)}`, query: { revision: String(revision), archiveId: String(legacy.value.archiveId) } }) }
async function downloadLegacy(file: MaterialRecord) { if (!legacy.value) return; try { await materialDownload(`/api/lab/materials/legacy-archives/${materialId(legacy.value.archiveId)}/requests/${materialId(legacy.value.order.id)}/attachments/${materialId(file.id)}/download`, file.name) } catch (caught) { report(caught) } }
async function refresh() { if (locked.value || !(returnTarget.value ? confirmLeave() : confirmDiscard())) return; await load() }
async function readLatest() {
  if (locked.value || !record.value) return
  const id = record.value.id, current = ++readTicket; loading.value = true
  try { const data = await request<MaterialRecord>(`/api/materials/${issueMode.value ? 'issues' : 'requests'}/${id}`); if (!alive || current !== readTicket || record.value?.id !== id) return; record.value = issueMode.value ? data.issue : data; syncDrafts(); latestRead.value = true; refreshError.value = '已显示最新状态，原输入及旧版本仍保留。核对后再明确采用版本。' }
  catch (caught) { report(caught) } finally { loading.value = false }
}
function adoptLatest() {
  if (locked.value || !latestRead.value || !record.value) return
  if (!issueMode.value) for (const item of record.value.items) if (drafts[item.id]?.selected && drafts[item.id].identity !== receiptDraft(item).identity) { error.value = '选中物资身份已变化，不能自动采用版本，请保留需要的内容并重新打开。'; return }
  if (editor.value?.item) { const next = record.value.items?.find((row: MaterialRecord) => row.id === editor.value!.item.id); if (!next || receiptDraft(next).identity !== receiptDraft(editor.value.item).identity) { error.value = '编辑物资身份已变化，不能自动换用版本。'; return }; editor.value.item = next; editor.value.itemVersion = next.version }
  if (editor.value) editor.value.requestVersion = record.value.version
  conflict.value = false; latestRead.value = false; error.value = ''; refreshError.value = ''
}
async function execute(operation: WorkOperation, success: (result: MaterialRecord) => Promise<void> | void) {
  pendingOperation.value = operation; pendingSuccess = success; await submitPending()
}
function applyReturn(issue: MaterialRecord, notice: string) {
  record.value = issue
  message.value = notice
}
async function submitPending() {
  const operation = pendingOperation.value, success = pendingSuccess
  if (!operation || operation.busy) return
  error.value = ''; fieldErrors.value = []
  let result: MaterialRecord
  try { result = await sendWorkOperation<MaterialRecord>(operation) }
  catch (caught) {
    report(caught); const failure = caught as { status?: number; errors?: MaterialRecord[] }; fieldErrors.value = failure.errors || []
    for (const entry of fieldErrors.value) if (drafts[entry.itemId]) drafts[entry.itemId].expanded = true
    conflict.value = failure.status === 409; latestRead.value = false
    if (!operation.uncertain) { pendingOperation.value = null; pendingSuccess = null }
    return
  }
  pendingOperation.value = null; pendingSuccess = null; conflict.value = false; fieldErrors.value = []; error.value = ''; message.value = '操作已成功保存。'
  try { await success?.(result) } catch (caught) { refreshError.value = '操作已保存，后续读取失败；不要重复提交。' + (caught instanceof Error ? caught.message : '') }
}
async function retry() { if (pendingOperation.value?.idempotent && pendingOperation.value.uncertain && !busy.value) await submitPending() }
async function saveEditor(continueAdding: boolean, requestReview = false) {
  if (locked.value || conflict.value || !editor.value) return
  if (requestReview && !window.confirm('送审后将锁定部门填报，等待主任审核；需要修改时可先撤回。确定送审？')) return
  preparing.value = true
  const context = editor.value, row = record.value, data = context.data, kind = context.mode
  try {
    let path = '', method = 'POST', idempotent = false, body: MaterialRecord = {}, rootPath = row ? `/api/materials/requests/${materialId(row.id)}` : ''
    const tokens = { requestVersion: context.requestVersion, ...(context.item ? { version: context.itemVersion } : {}) }
    if (kind === 'new-request') {
      path = '/api/materials/requests'; body = { title: requiredText(data.title, '申报主题'), scope: data.scope || '', description: data.description, collaborativeOpen: Boolean(data.collaborativeOpen), sendNotice: Boolean(data.collaborativeOpen && data.sendNotice) }
      if (cap('submitRequest') && data.collaborativeDeadline) body.collaborativeDeadline = new Date(data.collaborativeDeadline).toISOString()
      if (newRequestLines.value.length) {
        body.items = newRequestLines.value.map((line, index) => {
          try {
            scaledDecimal(line.quantity, 3, '申报数量')
            return { catalogId: line.catalogId ? Number(materialId(line.catalogId)) : null, name: requiredText(line.name, '物资名称'), spec: line.catalogId ? (line.spec || '') : requiredText(line.spec, '规格'), purchaseCode: line.purchaseCode || '', unit: requiredText(line.unit, '单位', 30), categoryId: Number(materialId(line.categoryId)), regionId: Number(materialId(line.regionId)), quantity: line.quantity, manufacturer: line.manufacturer, purpose: line.purpose, ...(line.warningId ? { warningId: line.warningId } : {}) }
          } catch (caught) { throw new Error(`第${index + 1}项：${caught instanceof Error ? caught.message : '输入无效'}`) }
        })
        if (requestReview) body.requestReview = true
        path += '/batch-draft'; idempotent = true
      }
    }
    else if (kind === 'reopen-shared') { path = rootPath + '/reopen'; body = { ...tokens, collaborativeDeadline: data.collaborativeDeadline ? new Date(data.collaborativeDeadline).toISOString() : null } }
    else if (kind === 'header') { path = rootPath; method = 'PATCH'; body = { ...tokens, title: requiredText(data.title, '申报主题'), description: data.description, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '修订原因', 2000) } : {}) } }
    else if (kind === 'item' || kind === 'catalog') {
      body = { ...tokens, catalogId: data.catalogId ? Number(data.catalogId) : null, code: data.code, purchaseCode: data.purchaseCode || '', name: requiredText(data.name, '物资名称'), spec: data.catalogId ? (data.spec || '') : requiredText(data.spec, '规格'), unit: requiredText(data.unit, '单位', 30), categoryId: Number(materialId(data.categoryId)) }
      if (kind === 'catalog') { path = `${rootPath}/items/${materialId(context.item.id)}/catalog`; idempotent = true; body = { ...body, itemVersion: context.itemVersion, trackingMode: data.trackingMode, remark: data.remark, casNumber: data.casNumber, purity: data.purity, storageConditions: data.storageConditions, sdsUrl: data.sdsUrl, reason: requiredText(data.reason, '建档原因', 1000) } }
      else { scaledDecimal(data.quantity, 3, '申报数量'); Object.assign(body, { regionId: Number(materialId(data.regionId)), quantity: data.quantity, manufacturer: data.manufacturer, purpose: data.purpose, ...(!context.item && data.warningId ? { warningId: data.warningId } : {}) }); if (row?.status === 'submitted') body.reason = requiredText(data.reason, '修订原因', 2000); path = `${rootPath}/items${context.item ? '/' + materialId(context.item.id) : ''}`; method = context.item ? 'PATCH' : 'POST' }
    } else if (kind === 'delete-item') { path = rootPath + '/items/' + materialId(context.item.id); method = 'DELETE'; body = tokens }
    else if (kind === 'close' || kind === 'reverse' || kind === 'withdraw') { idempotent = true; path = kind === 'close' ? `${rootPath}/items/${materialId(context.item.id)}/close` : `/api/materials/receipts/${materialId(context.source.id)}/${kind}`; body = { ...tokens, reason: requiredText(data.reason, '操作原因', 1000), ...(kind === 'close' ? receiptCatalog(context.item, drafts[context.item.id]) : {}) } }
    else if (kind === 'issue-create') { if (!selectedBatch.value) throw new Error('请选择真实库存批次。'); const quantity = scaledDecimal(data.quantity, 3, '申请数量'); if (quantity > selectedBatch.value.qtyM) throw new Error('数量超过显示的批次余额。'); path = '/api/materials/issues'; idempotent = true; body = { ...stockIdentity(selectedBatch.value), stockId: Number(materialId(selectedBatch.value.id)), quantity: data.quantity, purpose: requiredText(data.purpose, '领用用途', 1000) } }
    else if (['issue', 'reject', 'cancel', 'approve', 'review-reject'].includes(kind)) { path = `/api/materials/issues/${materialId(row!.id)}/${kind === 'issue' ? 'dispatch' : kind}`; idempotent = true; body = { version: context.requestVersion, ...(kind === 'issue' ? (row!.trackingMode === 'unit' ? { unitCodes: issueUnitCodes(data.unitCodes, row!.qtyM) } : data.openedBottleId ? { openedBottleId: Number(materialId(data.openedBottleId)) } : {}) : kind === 'approve' ? { reason: '' } : { reason: requiredText(data.reason, '办理原因', 1000) }) } }
    else if (kind === 'attachment') { if (!attachmentFile.value) throw new Error('请选择附件。'); body = { files: [await materialFile(attachmentFile.value)], ...(context.attachmentKind === 'request' ? { requestVersion: context.requestVersion } : {}), ...(context.attachmentKind === 'receipt' || row?.status === 'submitted' ? { reason: requiredText(data.reason, '附件说明／修改原因', 2000) } : {}) }; path = `/api/materials/${context.attachmentKind === 'request' ? 'requests' : 'receipts'}/${materialId(context.attachmentOwner)}/attachments` }
    else if (kind === 'remove-attachment') { path = '/api/materials/attachments/' + materialId(context.source.id); method = 'DELETE'; body = { requestVersion: context.requestVersion, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '移除原因', 2000) } : {}) } }
    if (!path) throw new Error('未知操作。')
    const operation = workOperation(path, body, idempotent, method)
    preparing.value = false
    await execute(operation, async result => {
      dirty.value = false; attachmentFile.value = null; editor.value = null
      if (kind === 'new-request') { const hasLines = newRequestLines.value.length > 0; newRequestLines.value = []; record.value = result; syncDrafts(); const query = { ...route.query }; if (hasLines) delete query.addItem; else query.addItem = '1'; await router.replace({ path: `/materials/requests/${materialId(result.id)}/workbench`, query }); return }
      if (kind === 'issue-create') { record.value = result.issue; await router.replace(`/materials/issues/${materialId(result.issue.id)}/workbench`); return }
      if (['issue', 'reject', 'cancel', 'approve', 'review-reject'].includes(kind)) { record.value = result.issue; message.value = kind === 'issue' ? '已批准并发放，库存已扣减。' : kind === 'approve' ? '复核通过，实际发放已记账。' : '领用申请已办理，未扣库存。'; return }
      if (kind === 'attachment' || kind === 'remove-attachment') { await readAttachments(); await readCurrentRequest(); return }
      if (result.request) record.value = result.request
      else if (result.items && result.id) record.value = result
      else await readCurrentRequest()
      syncDrafts()
      if (tab.value === 'events') await readEvents()
      if (continueAdding && record.value?.canAddItem) openEditor('item')
    })
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
const storageRecs = reactive<Record<string, StorageRecommendationItem>>({})
const newLineRecs = reactive<Record<string, StorageRecommendationItem>>({})
const newLineRecTimers: Record<string, ReturnType<typeof setTimeout>> = {}
const storageConflicts = reactive<Record<string, ConflictCheckResult>>({})
const aiLoadingMap = reactive<Record<string, boolean>>({})
const rulesConfigured = ref(false)
const storageAiEnabled = computed(() => Boolean(meta.value?.storageAiEnabled))
const conflictTimers: Record<string, ReturnType<typeof setTimeout>> = {}

function buildRecommendPayload(item: MaterialRecord, row?: MaterialRecord) {
  const catId = Number(item.catalogId || row?.catalogId || 0) || null
  const regId = Number(item.regionId || 0) || null
  return {
    itemId: item.id,
    catalogId: catId,
    name: row?.newName || item.name || '',
    spec: row?.newSpec || item.spec || '',
    unit: row?.newUnit || item.unit || '',
    casNumber: row?.casNumber || row?.newCasNumber || item.casNumber || '',
    storageConditions: row?.storageConditions || row?.newStorageConditions || item.storageConditions || '',
    regionId: regId
  }
}

function scheduleNewLineRecommend(line: MaterialRecord) {
  const key = String(line.localKey || '')
  if (!key) return
  if (newLineRecTimers[key]) clearTimeout(newLineRecTimers[key])
  const nm = String(line.name || '').trim()
  if (!nm && !line.catalogId) { delete newLineRecs[key]; return }
  newLineRecTimers[key] = setTimeout(async () => {
    try {
      const res = await recommendStorage([{
        itemId: 1,
        catalogId: Number(line.catalogId || 0) || null,
        name: nm,
        spec: String(line.spec || '').trim(),
        unit: String(line.unit || '').trim(),
        regionId: Number(line.regionId || 0) || null
      }], false, 3)
      if (!alive) return
      rulesConfigured.value = Boolean(res.rulesConfigured)
      const entry = res.items?.[0]
      if (entry && res.rulesConfigured) newLineRecs[key] = entry
      else delete newLineRecs[key]
    } catch {
      delete newLineRecs[key]
    }
  }, 350)
}

async function loadLocalRecommendations() {
  const items = record.value?.items || []
  const pending = acceptanceMode.value ? items.filter((it: MaterialRecord) => it.remainingQtyM > 0) : items
  if (!pending.length) return
  try {
    const res = await recommendStorage(pending.map((it: MaterialRecord) => buildRecommendPayload(it, drafts[it.id])), false, 3)
    if (!alive) return
    rulesConfigured.value = Boolean(res.rulesConfigured)
    for (const entry of res.items || []) {
      if (entry.itemId != null) storageRecs[entry.itemId] = entry
    }
  } catch {
    // Silent fallback: never disturb normal acceptance when recommendation rules are unconfigured or unavailable
  }
}

async function requestAiForLine(item: MaterialRecord) {
  if (aiLoadingMap[item.id]) return
  aiLoadingMap[item.id] = true
  try {
    const row = drafts[item.id]
    if (!row) return
    const res = await recommendStorage([buildRecommendPayload(item, row)], true, 3)
    if (!alive) return
    rulesConfigured.value = Boolean(res.rulesConfigured)
    const entry = res.items?.[0]
    if (entry) {
      storageRecs[item.id] = entry
      if (entry.aiStatus === 'ok') {
        row._aiPendingAttrs = {
          physicalState: entry.profile.physicalState,
          hazardTags: entry.profile.hazardTags,
          controlledTags: entry.profile.controlledTags,
          storageFlags: entry.profile.storageFlags,
          tempMinC: entry.profile.tempMinC,
          tempMaxC: entry.profile.tempMaxC,
          unitWeightG: entry.profile.unitWeightG,
          source: 'ai_confirmed'
        }
        message.value = `已完成「${item.name}」AI 辅助识别，请核对瓶身标签/SDS 后再采用库位。`
      } else if (entry.aiError) {
        error.value = `AI 识别暂不可用，已回落本地规则：${entry.aiError}`
      }
    }
  } catch (caught) {
    error.value = caught instanceof Error ? caught.message : 'AI 识别失败，请继续手动选择库位。'
  } finally {
    aiLoadingMap[item.id] = false
  }
}

function applyRecommendation(item: MaterialRecord, cand: StorageRecommendationCandidate) {
  const row = drafts[item.id]
  if (!row) return
  row.location = cand.path
  row._recMeta = {
    matchSource: storageRecs[item.id]?.profile?.source || '',
    recommendations: storageRecs[item.id]?.recommendations || [],
    aiRawAttrs: storageRecs[item.id]?.aiRawAttrs || null,
    conflictFlags: cand.warnings || []
  }
  const prof = storageRecs[item.id]?.profile
  if (row._aiPendingAttrs) {
    row._materialAttrs = row._aiPendingAttrs
  } else if (prof && !row._materialAttrs && prof.source && prof.source !== 'unknown') {
    row._materialAttrs = {
      physicalState: prof.physicalState,
      hazardTags: prof.hazardTags,
      controlledTags: prof.controlledTags,
      storageFlags: prof.storageFlags,
      tempMinC: prof.tempMinC,
      tempMaxC: prof.tempMaxC,
      unitWeightG: prof.unitWeightG,
      source: prof.source === 'ai_assisted' ? 'ai_confirmed' : 'manual'
    }
  }
  if (cand.warnings?.length) {
    storageConflicts[item.id] = {
      matchedPlace: true,
      placeId: cand.placeId,
      path: cand.path,
      status: 'warn',
      warnings: cand.warnings,
      occupancy: cand.occupancy,
      capacityLimit: cand.capacityLimit
    }
  } else {
    delete storageConflicts[item.id]
  }
  dirty.value = true
}

function onReceiptLocationChange(item: MaterialRecord, loc: string) {
  const row = drafts[item.id]
  if (!row) return
  row.location = loc
  dirty.value = true
  if (conflictTimers[item.id]) clearTimeout(conflictTimers[item.id])
  if (!loc || !loc.trim() || !rulesConfigured.value) {
    delete storageConflicts[item.id]
    return
  }
  conflictTimers[item.id] = setTimeout(async () => {
    try {
      const attrs = row._materialAttrs || storageRecs[item.id]?.profile || {}
      const res = await checkLocationConflict({
        location: loc,
        ...buildRecommendPayload(item, row),
        physicalState: attrs.physicalState || '',
        hazardTags: attrs.hazardTags || [],
        controlledTags: attrs.controlledTags || [],
        storageFlags: attrs.storageFlags || []
      })
      if (!alive) return
      if (res.matchedPlace && res.warnings.length) storageConflicts[item.id] = res
      else delete storageConflicts[item.id]
    } catch {
      delete storageConflicts[item.id]
    }
  }, 250)
}

function invalidatePosition(item: MaterialRecord) { const row = drafts[item.id]; row.position = null; row.positionRead = (row.positionRead || 0) + 1; dirty.value = true }
function changeReceiptWarehouse(item: MaterialRecord, warehouse: string) {
  const row = drafts[item.id]; row.warehouse = warehouse; row.location = ''; invalidatePosition(item)
  if (warehouse && (item.catalogId || row.catalogId)) void readPosition(item).catch(() => undefined)
}
async function readPosition(item: MaterialRecord, force = false): Promise<MaterialRecord> {
  const row = drafts[item.id], identity = { ...stockIdentity({ ...item, ...row, catalogId: item.catalogId || row.catalogId }) }, key = stockIdentityKey(identity)
  if (!identity.catalogId || row.catalogId === 'new' && !item.catalogId) return { key, location: '', locationVersion: 0 }
  if (!force && row.position?.key === key) return row.position
  const current = row.positionRead = (row.positionRead || 0) + 1, orderId = record.value?.id
  const position = await request<MaterialRecord>('/api/materials/stock/position?' + queryString({ ...identity, manufacturer: row.manufacturerStatus === 'unknown' ? '' : row.manufacturer }))
  if (!alive || orderId !== record.value?.id || current !== row.positionRead || key !== stockIdentityKey({ ...item, ...row, catalogId: item.catalogId || row.catalogId })) throw new Error('批次已变化，请重新读取位置。')
  row.position = { key, location: position.location, locationVersion: position.locationVersion }
  return row.position
}
async function receiveSelected() {
  if (locked.value || conflict.value || !receivable.value || !record.value) return
  if (receiptBlockers.value.length) { for (const item of selectedItems.value) drafts[item.id].expanded = true; return }
  if (arrivalFiles.value.length || arrivalReason.value.trim()) { error.value = '上次到货仍有待上传资料，请先上传或明确放弃，再开始下一次到货。'; return }
  preparing.value = true; error.value = ''; fieldErrors.value = []
  try {
    const items: MaterialRecord[] = []
    for (const item of selectedItems.value) {
      try {
        const body = receiptBody(item, drafts[item.id], catalogs.value)
        if (body.amountPending) {
          const position = await readPosition(item, true)
          body.locationVersion = position.locationVersion
          body.location = requiredText((cap('manageLocation') && body.location) || position.location,
            cap('manageLocation') ? '实际存放位置' : '存放位置（未登记时请联系物资管理员）', 200)
        }
        if (drafts[item.id]._materialAttrs) body.materialAttrs = drafts[item.id]._materialAttrs
        if (drafts[item.id]._recMeta) body.recommendationMeta = drafts[item.id]._recMeta
        if (drafts[item.id]._overrideReason?.trim()) body.conflictOverrideReason = drafts[item.id]._overrideReason.trim()
        items.push(body)
      } catch (caught) { drafts[item.id].expanded = true; fieldErrors.value.push({ itemId: item.id, message: item.name + '：' + (caught instanceof Error ? caught.message : '输入错误') }) }
    }
    if (fieldErrors.value.length) { error.value = '本次未提交，请处理所列问题。'; return }
    const direct = cap('confirmReceipt')
    if (direct) {
      try {
        await ElMessageBox.confirm(`本次共 ${items.length} 项，确认合格后按填写的仓库和库位入库，金额留待补填。`, '确认验收入库', {
          type: 'warning', confirmButtonText: '确认入库', cancelButtonText: '返回核对', closeOnClickModal: false
        })
      } catch { return }
    }
    const operation = workOperation(`/api/materials/requests/${materialId(record.value.id)}/receipts/${direct ? 'confirm' : 'batch'}`, { version: record.value.version, items }, true)
    preparing.value = false
    await execute(operation, async result => {
      dirty.value = false; arrivalData.value = null; tab.value = direct ? 'events' : 'arrivals'
      if (direct) await readCurrentRequest()
      for (const body of items) delete drafts[body.itemId]
      syncDrafts()
      if (direct) await showReceiptResult(result.arrivalId, '本次验收已完成。')
      else { message.value = `到货 #${result.arrivalId} 已提交待复核，尚未入账。`; await readArrivals() }
    })
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
async function reviewArrival(a: MaterialRecord, action: 'approve' | 'reject') {
  if (locked.value) return
  if (action === 'approve' && (Number(a.operatorId) === Number(user.info.userId) || Number(a.recipientId) === Number(user.info.userId)) && !window.confirm('本次到货由您办理或收领。确认由本人复核并入账？')) return
  try { const reason = action === 'reject' ? requiredText(reviewReason[a.id], '驳回原因', 1000) : reviewReason[a.id] || ''
    await execute(workOperation(`/api/materials/arrivals/${materialId(a.id)}/${action}`, { version: a.version, reason }, true), async () => {
      message.value = action === 'approve' ? '本次复核已完成。' : '复核驳回，库存未变。'; await readCurrentRequest(); await readArrivals()
      if (action === 'approve') await showReceiptResult(a.id, message.value)
    })
  } catch (caught) { report(caught) }
}
const latestArrivalReceipts = ref<MaterialRecord[]>([])
async function showReceiptResult(arrivalId: number, notice: string) {
  message.value = notice
  tab.value = 'events'
  eventPage.value = 1
  await readEvents()
  latestArrivalReceipts.value = events.value.filter(row => row.arrivalId === arrivalId && canPrintReceipt(row))
  if (latestArrivalReceipts.value.length) {
    message.value = `${notice} 可直接点击右侧按钮打印本次到货标签。`
  }
}
async function readCurrentRequest() { if (!record.value || issueMode.value) return; const id = record.value.id; const data = await request<MaterialRecord>(`/api/materials/requests/${materialId(id)}`); if (alive && record.value?.id === id) { record.value = data; syncDrafts() } }
function openReceiptSection(command: string) {
  if (locked.value || !record.value) return
  if (command === 'attachments') return openAttachments('request', record.value.id)
  if (command === 'original') return original(record.value.revision)
  if (command.startsWith('export:')) return downloadReport(command.slice(7))
  return switchTab(command)
}
async function switchTab(next: string) {
  if (locked.value) return
  tab.value = next
  try { if (next === 'events') await readEvents(); if (next === 'arrivals') await readArrivals(); if (next === 'revisions') { const id = record.value!.id, data = await request<MaterialRecord>(`/api/materials/requests/${materialId(id)}/revisions`); if (alive && record.value?.id === id) revisions.value = data.revisions } } catch (caught) { report(caught) }
}
async function readEvents() { const id = record.value!.id, current = ++readTicket; const data = await request<MaterialRecord>('/api/materials/receipts?' + queryString({ requestId: id, page: eventPage.value, pageSize: 20 })); if (alive && record.value?.id === id && current === readTicket) { events.value = data.items; eventTotal.value = data.total } }
async function readArrivals() { const id = record.value!.id, current = ++readTicket; const data = await request<MaterialRecord>(`/api/materials/requests/${materialId(id)}/arrivals?` + queryString({ page: arrivalPage.value, pageSize: 20 })); if (alive && record.value?.id === id && current === readTicket) { arrivals.value = data.items; arrivalTotal.value = data.total } }
async function openArrival(id: number) {
  if (!cap('viewAmount') || locked.value) return
  if (arrivalData.value?.arrival.id === id && (arrivalFiles.value.length || arrivalReason.value)) return
  if (arrivalData.value && arrivalData.value.arrival.id !== id && (arrivalFiles.value.length || arrivalReason.value) && !window.confirm('放弃当前到货尚未上传的资料，切换到另一到货？')) return
  const current = ++arrivalTicket, orderId = record.value!.id, data = await request<MaterialRecord>(`/api/materials/arrivals/${materialId(id)}/documents`)
  if (!alive || current !== arrivalTicket || record.value?.id !== orderId || data.arrival?.id !== id || data.arrival.requestId !== orderId) return
  arrivalData.value = data; arrivalFiles.value = []; arrivalReason.value = ''; arrivalConflict.value = false
}
function closeArrival() { if (locked.value || (arrivalFiles.value.length || arrivalReason.value) && !window.confirm('放弃本次尚未上传的资料？')) return; arrivalData.value = null; arrivalFiles.value = []; arrivalReason.value = ''; arrivalTicket++ }
function openArrivalCamera() { if (locked.value) return; arrivalCameraLoaded.value = true; arrivalCameraOpen.value = true }
function onArrivalCameraCaptured(file: File) { if (locked.value) return; const files = [...arrivalFiles.value, file]; try { validateArrivalFiles(files); arrivalFiles.value = files } catch (caught) { report(caught) } }
function chooseArrivalFiles(event: Event) { if (locked.value) return; const files = [...arrivalFiles.value, ...Array.from((event.target as HTMLInputElement).files || [])]; try { validateArrivalFiles(files); arrivalFiles.value = files } catch (caught) { report(caught) } }
async function reloadArrival() { if (locked.value || !arrivalData.value) return; const id = arrivalData.value.arrival.id, orderId = record.value!.id, current = ++arrivalTicket; const data = await request<MaterialRecord>(`/api/materials/arrivals/${materialId(id)}/documents`); if (alive && current === arrivalTicket && arrivalData.value?.arrival.id === id && data.arrival?.id === id && data.arrival.requestId === orderId) { arrivalData.value = data; arrivalConflict.value = false; refreshError.value = '已读取最新资料版本，待上传文件和原因保留；请核对后再确认。' } }
async function saveArrival() {
  if (locked.value || !arrivalData.value || !cap('receive') || !cap('viewAmount') || arrivalConflict.value) return
  preparing.value = true
  try { validateArrivalFiles(arrivalFiles.value); const id = arrivalData.value.arrival.id, reason = arrivalData.value.version ? requiredText(arrivalReason.value, '替换原因', 1000) : '', files = await Promise.all(arrivalFiles.value.map(materialFile)); const operation = workOperation(`/api/materials/arrivals/${materialId(id)}/documents`, { version: arrivalData.value.version, reason, files }, true); preparing.value = false; await execute(operation, result => { if (result.arrival?.id !== id || result.arrival?.requestId !== record.value?.id) throw new Error('返回资料归属不一致，请重新查询。'); arrivalData.value = result; arrivalFiles.value = []; arrivalReason.value = ''; message.value = `到货 #${id} 资料 v${result.version} 已保存，库存未重复记账。` }); if (conflict.value) { arrivalConflict.value = true; conflict.value = false } }
  catch (caught) { report(caught) } finally { preparing.value = false }
}
const attachmentUrl = (id: unknown) => `/api/lab/materials/attachments/${materialId(id)}/download`
async function downloadAttachment(file: MaterialRecord) { try { await materialDownload(attachmentUrl(file.id),file.name) } catch (caught) { report(caught) } }
async function openAttachments(kind: 'request' | 'receipt', id: number) { if (locked.value) return; attachmentKind.value = kind; attachmentOwner.value = id; tab.value = 'attachments'; try { await readAttachments() } catch (caught) { report(caught) } }
async function readAttachments() { const kind = attachmentKind.value, id = attachmentOwner.value, current = ++readTicket, data = await request<MaterialRecord>(`/api/materials/${kind === 'request' ? 'requests' : 'receipts'}/${materialId(id)}/attachments`); if (alive && current === readTicket && attachmentKind.value === kind && attachmentOwner.value === id) attachments.value = data.items }
function chooseAttachment(event: Event) { if (locked.value) return; attachmentFile.value = (event.target as HTMLInputElement).files?.[0] || null; dirty.value = true }
function toggleReceiptDetails(itemId: number) {
  if (drafts[itemId].expanded) drafts[itemId].expanded = false
  else focusError({ itemId })
}
function closeReceiptDetails(itemId: number) {
  drafts[itemId].expanded = false
  document.querySelector<HTMLElement>(`button[data-receipt-toggle="${itemId}"]`)?.focus()
}
function focusError(entry: MaterialRecord) {
  const draft = drafts[entry.itemId]
  if (!draft) return
  draft.expanded = true
  requestAnimationFrame(() => {
    const section = document.querySelector<HTMLElement>(`[data-receipt-item="${Number(entry.itemId)}"]`)
    section?.focus({ preventScroll: true })
    section?.scrollIntoView({ block: 'start' })
  })
}
watch([() => route.path, () => route.query.archiveId, () => route.query.itemId, () => route.query.catalogId, () => route.query.regionId, () => route.query.warehouse, () => route.query.batch, () => route.query.expiryDate, () => route.query.eventId, () => route.query.eventItemId, () => route.query.usage, () => route.query.stockId, () => route.query.action, () => route.query.returnStock, () => route.query.returnUnit], load, { immediate: true })
onBeforeUnmount(() => { alive = false; loadTicket++; readTicket++; catalogTicket++; batchTicket++; arrivalTicket++; if (catalogTimer) clearTimeout(catalogTimer); if (batchTimer) clearTimeout(batchTimer); Object.values(conflictTimers).forEach(clearTimeout); Object.values(newLineRecTimers).forEach(clearTimeout); catalogCtrl?.abort(); batchCtrl?.abort() })
</script>

<style scoped>
.legacy-workbench h2{margin:24px 0 12px;font-size:18px}.legacy-workbench table{width:100%;border-collapse:collapse}.legacy-workbench th,.legacy-workbench td{text-align:left;padding:10px;border-bottom:1px solid var(--el-border-color)}.native-workbench{font-size:14px;letter-spacing:0;min-width:0}.workbench-heading,.workbench-title,.workbench-actions,.workbench-section-heading,.workbench-submitbar{display:flex;align-items:center;gap:12px}.workbench-heading,.workbench-section-heading,.workbench-submitbar{justify-content:space-between;flex-wrap:wrap}.workbench-title{min-width:0}.workbench-title>div{min-width:0}.workbench-title h1{font-size:22px;line-height:1.4;margin:0;overflow-wrap:anywhere}.workbench-title p{margin:4px 0;color:var(--el-text-color-secondary);font-size:13px}.workbench-actions{flex-wrap:wrap}.workbench-actions :deep(.el-button+.el-button){margin-left:0}.workbench-tabs{padding:8px 0;border-bottom:1px solid var(--labos-border-subtle)}.workbench-commandbar{padding:8px 0}.workbench-description{white-space:pre-wrap;overflow-wrap:anywhere;color:var(--labos-muted);margin:6px 0}.workbench-editor,.workbench-receipt-detail,.workbench-attachments,.workbench-revisions{padding:14px 16px;border:1px solid var(--labos-border-subtle);border-radius:12px;background:var(--labos-surface-soft);margin-top:10px}.workbench-editor h2,.workbench-receipt-detail h2,.workbench-attachments h2,.workbench-revisions h2{font-size:16px;font-weight:600;line-height:1.4;margin:0 0 12px}.workbench-form{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 16px}.workbench-form .field-wide{grid-column:1/-1}.workbench-form :deep(.el-select){width:100%}.workbench-form :deep(.el-form-item){min-width:0}.workbench-date{display:flex;align-items:center;gap:8px;font-size:13px}.workbench-date :deep(.el-input){width:160px}.receipt-blockers{padding:10px 14px;margin:10px 0;color:#b06000;background:#fef7e0;border:1px solid #fde293;border-radius:12px}.receipt-blockers ul{margin:6px 0 0;padding-left:20px}.workbench-submitbar{padding:10px 0;border-top:1px solid var(--labos-border-subtle)}.workbench-notice{margin-top:10px}.workbench-summary{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px 18px;padding:12px 14px;margin:10px 0;background:var(--labos-surface-soft);border:1px solid var(--labos-border-subtle);border-radius:12px}.workbench-summary>div{min-width:0}.workbench-summary dt{font-size:12px;color:var(--labos-muted)}.workbench-summary dd{margin:3px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}.workbench-document-version{padding:10px 0;border-bottom:1px solid var(--labos-border-subtle)}.workbench-document-version a{display:block;overflow-wrap:anywhere;color:var(--labos-primary)}.workbench-revisions>section{padding:12px 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px}input[type=file]{max-width:100%}.native-workbench :deep(.el-alert){margin:8px 0}.native-workbench :deep(.el-table .el-input){margin:4px 0}.native-workbench :deep(.el-table .el-input input){min-width:0}.native-workbench :deep(.el-table .cell){overflow-wrap:anywhere}
.workbench-new-line{padding:12px 14px;border:1px solid var(--labos-border-subtle);border-radius:12px;background:#fff;margin-top:10px}.workbench-new-line .workbench-form{margin-top:8px}.workbench-line-details summary{cursor:pointer;color:var(--labos-primary);font-size:13px}.workbench-defaults{padding:4px 0 8px;align-items:flex-end}.workbench-defaults>label{display:grid;gap:4px;flex:0 1 240px;min-width:0;max-width:100%;font-size:12.5px;color:var(--labos-muted)}.workbench-defaults :deep(.el-select){width:100%}
.workbench-tabs,.workbench-commandbar,.workbench-submitbar{padding-block:8px}
.workbench-create{margin-top:10px;padding:14px 16px}
.native-workbench :deep(.el-form-item){margin-bottom:8px}
.native-workbench :deep(.el-form-item__label){margin-bottom:2px;line-height:18px;font-size:12px}
.native-workbench :deep(.el-table td .el-select){min-width:0;max-width:100%}
.workbench-heading { gap: 8px; }
.workbench-title h1 { font-size: 18px; }
.workbench-issue-create { max-width: 820px; margin-top: 10px; }
.workbench-issue-create .workbench-form { grid-template-columns: minmax(160px, 1fr) minmax(96px, .65fr) minmax(136px, .8fr); }
.issue-stock-summary { min-width: 0; width: 100%; display: grid; gap: 2px; margin: 6px 0 0; line-height: 1.5; color: var(--labos-muted); font-size: 13px; overflow-wrap: anywhere; }
.issue-stock-summary strong { color: var(--labos-text); }
.workbench-receipt-detail { scroll-margin-top: 108px; }
.receipt-card-spec { display: none; }
.receipt-order-details { padding: 8px 0 0; color: var(--labos-muted); }
.receipt-order-details > summary { cursor: pointer; }
.receipt-submit-sticky { position: sticky; bottom: 0; z-index: 5; padding-inline: 12px; background: var(--labos-surface); }
.workbench-section-heading h2 { min-width: 0; overflow-wrap: anywhere; }
:global(.labos-batch-options .el-select-dropdown__item) { height: auto !important; min-height: 52px; padding: 8px 12px !important; display: flex !important; flex-direction: column; align-items: flex-start; gap: 2px; white-space: normal !important; line-height: 1.45 !important; overflow-wrap: anywhere; }
:global(.labos-batch-options .el-select-dropdown__item small) { font-size: 12px; color: var(--el-text-color-secondary); }
@media(max-width:1000px){.workbench-form,.workbench-summary{grid-template-columns:repeat(2,minmax(0,1fr))}}
@media(max-width:767px){.workbench-heading{align-items:flex-start}.workbench-form,.workbench-summary{grid-template-columns:minmax(0,1fr)}.workbench-title h1{font-size:22px}.workbench-actions{gap:8px}.workbench-submitbar>.el-button{width:100%;min-height:44px}.native-workbench :deep(.el-input__inner),.native-workbench :deep(.el-textarea__inner){font-size:16px}.workbench-date{flex-wrap:wrap}.workbench-date :deep(.el-input){width:100%}.workbench-date{width:100%}}
@media (max-width: 767px) {
  .workbench-title h1 { font-size: 17px; }
  .receipt-commandbar .el-checkbox { min-height: 44px; }
  .receipt-commandbar .workbench-date { flex-wrap: nowrap; flex: 0 1 256px; }
  .receipt-commandbar .workbench-date :deep(.el-input) { flex: 1; min-width: 0; }
  .receipt-commandbar .workbench-date { white-space: nowrap; }
  .workbench-submitbar { flex-wrap: nowrap; }
  .workbench-submitbar > .el-button { width: auto; }
  .workbench-issue-create { margin-top: 4px; }
  .workbench-issue-create .workbench-form { grid-template-columns: minmax(0, 1fr); }
  .workbench-issue-create :deep(.el-form-item) { margin-bottom: 6px; }
  .workbench-issue-create :deep(.el-form-item__label) { height: auto; padding: 0; line-height: 20px; }
  .workbench-issue-create .workbench-actions .el-button { width: 100%; }
  .workbench-date { width: auto; }
}
.req-rec-cell { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; cursor: pointer; font-size: 12px; line-height: 1.35; }
.req-rec-path { word-break: break-word; }
.req-rec-inline { margin: 2px 0 0; font-size: 12px; color: var(--el-text-color-regular); display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
.req-rec-pop { font-size: 12px; line-height: 1.45; }
.req-rec-tags { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 6px; }
.req-rec-list { margin: 0; padding-left: 16px; display: grid; gap: 4px; }
.req-rec-meta { color: var(--el-text-color-secondary); }
.req-rec-warn { color: var(--el-color-warning-dark-2); font-size: 12px; }
</style>
