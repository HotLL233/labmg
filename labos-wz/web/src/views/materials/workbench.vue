<template>
  <section class="labos-workspace native-workbench" :aria-busy="busy" :data-workbench="mode">
    <header class="workbench-heading">
      <div class="workbench-title"><ElButton :icon="ArrowLeft" link aria-label="返回列表" :disabled="locked" @click="back">返回列表</ElButton>
        <div v-if="!isNew"><h1>{{ record?.title || legacy?.order.title || legacyIssue?.issue.snapshot.name || record?.snapshot?.name }}</h1>
          <p v-if="record || legacy?.order.no">{{ record?.no || legacy?.order.no }}<template v-if="record?.revision"> · 申报 r{{ record.revision }}</template>
            <template v-if="record"> · 读取版本 {{ record.version }} · {{ record.creatorName }}</template></p></div>
      </div>
      <div class="workbench-actions">
        <ElTag v-if="record">{{ stateName(!issueMode ? (record.reviewState || record.status) : record.status) }}</ElTag>
        <ElTooltip content="重新读取"><ElButton :icon="Refresh" circle aria-label="重新读取" :disabled="locked" @click="refresh" /></ElTooltip>
        <ElButton v-if="!issueMode && !acceptanceMode && record?.revision" :icon="Printer" :disabled="locked" @click="original(record.revision)">原单</ElButton>
        <ElDropdown v-if="!issueMode && !acceptanceMode && record && cap('export')" trigger="click" :disabled="locked" @command="downloadReport">
          <ElButton :icon="Download" :disabled="locked">导出报表<ElIcon class="el-icon--right"><ArrowDown /></ElIcon></ElButton>
          <template #dropdown><ElDropdownMenu><ElDropdownItem command="current">当前完整报表</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="original">原提交完整报表</ElDropdownItem>
            <ElDropdownItem v-if="record.revision" command="snapshot">当前修订原单 Excel</ElDropdownItem></ElDropdownMenu></template>
        </ElDropdown>
      </div>
    </header>
    <ElAlert v-if="error" type="error" :closable="false" show-icon class="workbench-notice"><template #title>{{ error }}</template>
      <ul v-if="fieldErrors.length"><li v-for="(entry, index) in fieldErrors" :key="index"><ElButton link @click="focusError(entry)">{{ entry.message }}</ElButton></li></ul>
    </ElAlert>
    <ElAlert v-if="uncertain" type="warning" :closable="false" show-icon title="提交结果待确认，原输入与提交正文已保留。">
      <div class="workbench-actions"><ElButton v-if="pendingOperation?.idempotent" type="primary" :disabled="busy" @click="retry">按原内容重试</ElButton>
        <span v-else>此操作没有幂等合同，不能再次提交。请在另一窗口核对最新记录后再处理。</span></div>
    </ElAlert>
    <ElAlert v-if="message" type="success" :closable="false" :title="message" />
    <ElAlert v-if="refreshError" type="warning" :closable="false" :title="refreshError" />
    <ElAlert v-if="conflict && !uncertain" type="warning" :closable="false" title="版本或库存状态已变化，原输入保留。">
      <ElButton :disabled="busy" @click="readLatest">读取最新状态</ElButton>
      <ElButton :disabled="busy || !latestRead" @click="adoptLatest">已核对，采用显示的最新版本</ElButton>
    </ElAlert>

    <ElAlert v-if="record?.legacySource" type="info" :closable="false" :title="issueMode ? '此新领用由旧待办承接；旧发放和库存历史仍保留在归档。' : '此新单由旧申报剩余需求承接；旧验收、库存与附件仍保留在历史归档。'"><ElButton link type="primary" @click="router.push({ path: `/materials/${issueMode ? 'issues' : 'requests'}/${issueMode ? record.legacySource.issueId : record.legacySource.requestId}/workbench`, query: { archiveId: String(record.legacySource.archiveId) } })">{{ issueMode ? '查看旧领用' : '查看旧申报与附件' }}</ElButton></ElAlert>
    <template v-if="!loading && !issueMode && record">
      <nav class="workbench-actions workbench-tabs" aria-label="申报单内分区">
        <ElButton :type="tab === 'items' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('items')">{{ acceptanceMode ? '本次到货' : '申报明细' }}</ElButton>
        <ElButton :type="tab === 'events' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('events')">验收历史</ElButton>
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
          <ElButton v-if="cap('viewAmount') || cap('reviewReceipt') || cap('receive')" :type="tab === 'arrivals' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('arrivals')">到货复核与资料</ElButton>
          <ElButton :type="tab === 'attachments' ? 'primary' : 'default'" :disabled="locked" @click="openAttachments('request', record.id)">申报附件</ElButton>
          <ElButton v-if="record.revision" :type="tab === 'revisions' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('revisions')">原提交版／修订</ElButton>
        </template>
      </nav>
      <details v-if="acceptanceMode && (record.description || record.submittedName)" class="receipt-order-details">
        <summary>申报说明与提交人</summary>
        <p v-if="record.description" class="workbench-description">{{ record.description }}</p>
        <p v-if="record.submittedName" class="labos-secondary"><template v-if="record.reviewApprovedAt">审核人 {{ record.reviewApprovedName }} · {{ record.reviewApprovedAt }}　</template>提交人 {{ record.submittedName }}</p>
      </details>
      <p v-else-if="record.description" class="workbench-description">{{ record.description }}</p>
      <ElAlert v-if="record.collaborativeDeadline && !acceptanceMode" :type="record.collaborativeOpen ? 'info' : 'warning'" :closable="false" show-icon :title="`部门共同申报（${record.collaborativeDepartmentName || '归属待核对'}） · ${record.collaborativeOpen ? '填报中' : '已截止'} · 截止 ${new Date(record.collaborativeDeadline).toLocaleString('zh-CN', { hour12: false })}`" description="同部门人员可填写各自需求；截止后由物资负责人汇总。" />
      <ElAlert v-if="record.reviewState === 'returned' && record.reviewReturnReason" type="warning" :closable="false" :title="`已退回复核：${record.reviewReturnReason}`" />
      <ElAlert v-if="record.reviewState === 'pending_review'" type="info" :closable="false" title="待实验室主任审核。草稿已锁定，送审人可撤回。" />
      <ElAlert v-if="record.reviewState === 'review_approved'" type="success" :closable="false" :title="`${record.reviewApprovedName} 已审核通过，等待物资管理员正式提交。`" />
      <ElAlert v-if="record.reviewState === 'draft' && record.reviewRequired" type="info" :closable="false" title="此申报须重新送审，主任审核通过后才能正式提交。" />
      <p v-if="!acceptanceMode && record.submittedName" class="labos-secondary"><template v-if="record.reviewApprovedAt">审核人 {{ record.reviewApprovedName }} · {{ record.reviewApprovedAt }}　</template>提交人 {{ record.submittedName }}</p>
      <div v-if="tab === 'items' && !acceptanceMode" class="workbench-actions workbench-commandbar">
        <ElButton v-if="record.canAddItem" :icon="Plus" type="primary" :disabled="locked" @click="openEditor('item')">添加申报物资</ElButton>
        <ElButton v-if="record.canEditHeader" :disabled="locked" @click="openEditor('header')">{{ record.status === 'submitted' ? '修订标题／说明' : '编辑标题／说明' }}</ElButton>
        <ElButton v-if="record.canRequestReview" :disabled="locked" @click="openEditor('request-review')">送实验室主任审核</ElButton>
        <ElButton v-if="record.canWithdrawReview" :disabled="locked" @click="openEditor('withdraw-review')">撤回复核申请</ElButton>
        <ElButton v-if="record.canApproveReview" type="primary" :disabled="locked" @click="openEditor('approve-review')">审核通过</ElButton>
        <ElButton v-if="record.canReturnReview" :disabled="locked" @click="openEditor('return-review')">退回修改</ElButton>
        <ElButton v-if="record.canSubmit" type="primary" :disabled="locked" @click="openEditor('submit')">正式提交申报</ElButton>
        <ElButton v-if="record.canReopenShared" :disabled="locked" @click="openEditor('reopen-shared')">调整截止时间</ElButton>
        <ElButton v-if="record.collaborativeDeadline && cap('export')" :disabled="locked" :icon="Download" @click="downloadDepartmentSummary">导出当前汇总</ElButton>
        <ElButton v-if="record.status === 'submitted' && cap('receive')" :disabled="locked" @click="router.push({ path: `/materials/acceptance/${record.id}/workbench`, query: { ...route.query, status: 'open', page: '1' } })">办理验收</ElButton>
        <ElButton v-if="record.canCancel" type="danger" plain :disabled="locked" @click="openEditor('cancel-request')">作废</ElButton>
        <ElButton v-if="record.canDelete" type="danger" plain :disabled="locked" @click="openEditor('delete-request')">删除整单草稿</ElButton>
      </div>
      <div v-if="tab === 'items' && !acceptanceMode && record.canAddItem" class="workbench-actions workbench-defaults">
        <label>本单新增默认区域<ElSelect v-model="defaults.regionId" clearable :disabled="locked"><ElOption v-for="region in regions" :key="region.id" :value="region.id" :label="region.name" /></ElSelect></label>
        <label>本单新增默认仓库<ElSelect v-model="defaults.warehouse" clearable :disabled="locked"><ElOption v-for="warehouse in meta?.warehouses" :key="warehouse.code" :value="warehouse.code" :label="warehouse.name" /></ElSelect></label>
      </div>
      <div v-if="tab === 'items' && acceptanceMode" class="workbench-actions workbench-commandbar receipt-commandbar">
        <ElCheckbox :model-value="allSelected" :indeterminate="someSelected && !allSelected" :disabled="locked || !receivable" @change="selectAll(Boolean($event))">选择全部待验项</ElCheckbox>
        <label class="workbench-date">本次默认日期<ElInput v-model="arrivalDate" type="date" :disabled="locked || !receivable" @change="applyDate" /></label>
      </div>

      <section v-if="editor" class="workbench-editor" :aria-label="editorTitle">
        <div class="workbench-section-heading"><h2>{{ editorTitle }}</h2><ElButton :icon="Close" circle aria-label="关闭录入" :disabled="locked" @click="closeEditor" /></div>
        <p v-if="editor.mode === 'request-review'">送审后草稿锁定。主任审核通过后，由物资管理员正式提交。</p>
        <p v-if="editor.mode === 'withdraw-review'">撤回后可修改草稿，正式提交前需要重新送审。</p>
        <p v-if="editor.mode === 'approve-review'">确认审核通过后，物资管理员即可正式提交。</p>
        <p v-if="editor.mode === 'submit'">{{ record.title }} · {{ record.items.length }} 项。提交后固定原单；普通填报人只读，受控修订须保留原因。</p>
        <p v-if="['delete-request', 'delete-item'].includes(editor.mode)">删除后不能继续使用此草稿；关联权限和版本由服务端再次核验。</p>
        <p v-if="editor.mode === 'close'">拒收不会减少剩余需求。结案将把当前剩余需求 {{ formatScaled(editor.item.remainingQtyM) }} {{ editor.item.unit }} 明确终止。</p>
        <p v-if="editor.mode === 'reverse'">整笔冲正原合格验收，精确回退原数量与金额；已出库的单件不能冲正。</p>
        <ElForm label-position="top" :disabled="locked" class="workbench-form" @submit.prevent="saveEditor(false)">
          <template v-for="field in editorFields" :key="field.key">
            <ElFormItem :label="field.label" :required="field.required" :class="{ 'field-wide': field.wide }">
              <ElSelect v-if="field.options" v-model="editor.data[field.key]" filterable clearable :remote="field.key === 'catalogId'" :remote-method="searchCatalog" :disabled="field.disabled" @change="editorChanged(field.key)">
                <ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" />
              </ElSelect>
              <ElInput v-else v-model="editor.data[field.key]" :type="field.type || 'text'" :rows="field.type === 'textarea' ? 3 : undefined"
                :disabled="field.disabled || (Boolean(editor.data.purchaseCode) && ['name','unit'].includes(field.key)) || (editor.data.purchaseSpecLocked && field.key === 'spec')" :maxlength="field.max || 2000" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" />
            </ElFormItem>
            <ElFormItem v-if="field.key === 'catalogId' && !field.disabled" :label="purchaseLabel(editor.data)" class="field-wide">
              <PurchaseCatalogPicker :code="editor.data.purchaseCode || ''" @select="selectPurchase(editor.data, $event)" />
            </ElFormItem>
          </template>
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
          empty-height="auto" empty-text="暂无明细" row-key="id" :row-class-name="acceptanceMode ? receiptRowClass : undefined">
          <template #selected="{ row }"><ElCheckbox v-model="drafts[row.id].selected" :disabled="locked || !receivable || row.remainingQtyM <= 0" :aria-label="`本次到货选择${row.name}`" @change="dirty = true" /></template>
          <template #name="{ row }"><strong>{{ row.name }}</strong><small v-if="acceptanceMode" class="labos-cell-caption receipt-card-spec">{{ row.spec }} · {{ row.unit }}</small></template>
          <template #number="{ value }">{{ formatScaled(value ?? 0) }}</template>
          <template #quantity="{ row }"><ElInput v-model="drafts[row.id].quantity" :disabled="locked || !receivable || row.remainingQtyM <= 0" inputmode="decimal" :aria-label="`${row.name}本次合格数量`" @input="dirty = true" /></template>
          <template #amount="{ row }"><ElInput v-model="drafts[row.id].amount" :disabled="locked || !receivable || row.remainingQtyM <= 0 || drafts[row.id].amountPending" inputmode="decimal" :aria-label="`${row.name}实付总额`" @input="dirty = true" /></template>
          <template #amountPending="{ row }"><ElCheckbox v-model="drafts[row.id].amountPending" :disabled="locked || !receivable || row.remainingQtyM <= 0" :aria-label="`${row.name}金额待补`" @change="dirty = true" /></template>
          <template #actualManufacturer="{ row }"><ElInput v-model="drafts[row.id].manufacturer" :disabled="locked || !receivable || row.remainingQtyM <= 0 || drafts[row.id].manufacturerStatus === 'unknown'" :aria-label="`${row.name}实到厂家`" @input="dirty = true" /></template>
          <template #location="{ row }"><ElInput v-model="drafts[row.id].location" :disabled="locked || !receivable || !cap('manageLocation') || row.remainingQtyM <= 0" :aria-label="`${row.name}存放位置`" placeholder="选填" @input="dirty = true" /></template>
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
              <template v-if="drafts[item.id].catalogId === 'new'"><ElFormItem v-for="field in newCatalogFields" :key="field.key" :label="field.label" :required="field.required">
                <ElSelect v-if="field.options" v-model="drafts[item.id][field.key]"><ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect>
                <ElInput v-else v-model="drafts[item.id][field.key]" @input="dirty = true" /></ElFormItem></template>
            </template>
            <ElFormItem label="生产批号／批次"><ElInput v-model="drafts[item.id].batch" @input="invalidatePosition(item)" /></ElFormItem>
            <ElFormItem label="有效期"><ElInput v-model="drafts[item.id].expiryDate" type="date" @input="invalidatePosition(item)" /></ElFormItem>
            <ElFormItem label="验收日期"><ElInput v-model="drafts[item.id].date" type="date" @input="drafts[item.id].dateOverride = true; dirty = true" /></ElFormItem>
            <ElFormItem label="本次拒收数量"><ElInput v-model="drafts[item.id].rejectedQuantity" inputmode="decimal" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="拒收原因"><ElInput v-model="drafts[item.id].rejectedReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem v-if="!drafts[item.id].amountPending" label="零金额原因"><ElInput v-model="drafts[item.id].zeroAmountReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="厂家状态"><ElCheckbox :model-value="drafts[item.id].manufacturerStatus === 'unknown'" @change="drafts[item.id].manufacturerStatus = $event ? 'unknown' : 'known'; dirty = true">厂家未标明</ElCheckbox></ElFormItem>
            <ElFormItem label="厂家未标明原因"><ElInput v-model="drafts[item.id].manufacturerReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="差异说明"><ElInput v-model="drafts[item.id].differenceReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="本次备注" class="field-wide"><ElInput v-model="drafts[item.id].note" type="textarea" @input="dirty = true" /></ElFormItem>
            <div class="workbench-actions field-wide"><ElButton :disabled="locked || !receivable" @click="readPosition(item, true).catch(report)">读取本批当前位置</ElButton>
              <span>位置版本 {{ drafts[item.id].position?.locationVersion ?? '未读取' }}。拒收不减少剩余需求。</span></div>
          </ElForm>
        </section>
        <p v-if="receivable" class="labos-secondary">实际收领人：{{ user.info.userName || '当前登录用户' }}（自动填写）。确认前请核对实物，入库后可在验收历史打印标签。</p>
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
        <ArtTable :data="events" :columns="eventColumns" :border="true" :show-table-header="false" empty-height="auto" empty-text="暂无验收事件">
          <template #amount="{ row }">{{ money(row.amountCents, row.amountPending) }}</template>
          <template #actions="{ row }"><div class="labos-row-actions">
            <ElButton v-if="row.type === 'acceptance' && row.amountPending && cap('priceReceipt')" link type="primary" :disabled="locked" @click="router.push({ path: '/materials/prices', query: { receiptId: row.id } })">补填金额</ElButton>
            <ElButton v-if="canPrintReceipt(row)" link :icon="Printer" :disabled="locked" @click="receiptBatchLabels(row)">批次标签</ElButton>
            <ElButton v-if="row.unitCount" link :disabled="locked" @click="units({ receiptId: row.id })">单件</ElButton>
            <LabosRowMenu :disabled="locked">
              <ElDropdownItem @click="eventDetail = row">全部字段</ElDropdownItem>
              <ElDropdownItem v-if="cap('viewAmount')" @click="openAttachments('receipt', row.id)">附件</ElDropdownItem>
              <ElDropdownItem v-if="row.type === 'acceptance' && !row.reversed && cap('reverseReceipt')" class="labos-danger-action" @click="openEditor('reverse', record.items.find((entry: MaterialRecord) => entry.id === row.itemId), row)">整笔冲正</ElDropdownItem>
              <ElDropdownItem v-if="row.type === 'acceptance' && !row.reversed && cap('withdrawReceipt')" @click="openEditor('withdraw', record.items.find((entry: MaterialRecord) => entry.id === row.itemId), row)">撤销验收</ElDropdownItem>
            </LabosRowMenu></div></template>
        </ArtTable><ElPagination :current-page="eventPage" :page-size="20" :total="eventTotal" layout="total, prev, next" @current-change="eventPage = $event; readEvents().catch(report)" />
      </section>
      <section v-if="tab === 'arrivals'" aria-label="到货复核记录">
        <article v-for="a in arrivals" :key="a.id" class="workbench-document-version"><h3>到货 #{{ a.id }} · {{ ({pending:'待复核', approved:'已入账', rejected:'已驳回'} as Record<string,string>)[a.status] }}</h3>
          <p>办理：{{ a.actorName }}　实际收领：{{ a.recipientName }}　复核：{{ a.reviewerName || '未办理' }} {{ a.reason }}</p>
          <ul><li v-for="i in a.items" :key="i.itemId">{{ record?.items?.find((x: MaterialRecord) => x.id === i.itemId)?.name || ('明细 #' + i.itemId) }}：合格 {{ i.quantity }}、拒收 {{ i.rejectedQuantity || '0' }}，厂家 {{ i.manufacturer || i.manufacturerReason }}，批号 {{ i.batch || '未填' }}，效期 {{ i.expiryDate || '未填' }}<template v-if="i.amountPending">，金额待补</template><template v-else-if="i.amount !== undefined">，实付 {{ i.amount }} 元</template>。{{ i.differenceReason || i.zeroAmountReason || i.rejectedReason }}</li></ul>
          <p v-if="a.canReview && (Number(a.operatorId) === Number(user.info.userId) || Number(a.recipientId) === Number(user.info.userId))" class="labos-secondary">本次由您办理或收领；您可以以物资管理员身份自行复核入账。</p>
          <div v-if="a.canReview" class="workbench-actions"><ElInput v-model="reviewReason[a.id]" aria-label="复核意见" placeholder="驳回必须填写原因" :disabled="locked" /><ElButton type="primary" :disabled="locked" @click="reviewArrival(a,'approve')">复核通过并入账</ElButton><ElButton :disabled="locked" @click="reviewArrival(a,'reject')">复核驳回</ElButton></div>
          <p v-else-if="a.status === 'pending'" class="labos-secondary" role="status">{{ !cap('reviewReceipt') ? '当前账号没有到货复核权限，请联系管理员检查角色权限并重新登录。' : '该到货由当前账号办理或收领，须由另一名有复核权限的人员处理。' }}</p>
        </article>
      </section>
      <section v-if="tab === 'arrivals'" class="labos-table labos-record-table"><ArtTable :data="arrivals" :columns="arrivalColumns" :show-table-header="false" :border="true" empty-height="auto" empty-text="尚无到货登记">
        <template #documentVersion="{ row }">{{ row.documentVersion ? `v${row.documentVersion}` : '资料待补' }}</template>
        <template #actions="{ row }"><ElButton v-if="row.status === 'approved' && cap('viewAmount')" link type="primary" :disabled="locked" @click="openArrival(row.id).catch(report)">查看／补传资料</ElButton></template>
      </ArtTable><ElPagination :current-page="arrivalPage" :page-size="20" :total="arrivalTotal" layout="total, prev, next" @current-change="arrivalPage = $event; readArrivals().catch(report)" /></section>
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
              <LabosFilePicker label="拍摄清单" icon="ri:camera-line" accept="image/*" capture="environment" :disabled="locked" hide-file-name @change="chooseArrivalFiles" />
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
      <section v-if="editor" :class="editor.mode === 'issue-create' ? 'workbench-issue-create' : 'workbench-editor'"><h2 v-if="editor.mode !== 'issue-create'">{{ editorTitle }}</h2><p v-if="editor.mode === 'issue' && record?.trackingMode === 'unit'">已登记 {{ dispatchCodes.length }} / {{ record.qtyM / 1000 }} 件。扫码只登记，确认发放后扣库。</p><p v-else-if="editor.mode === 'issue'">核对厂家、批次和实物。选用开封余量时，申请数量须等于所选瓶的余量。</p>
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
          <ElFormItem v-for="field in editorFields" :key="field.key" :label="field.label" :required="field.required" :class="{ 'field-wide': editor.mode !== 'issue-create' || field.key === 'purpose' }"><ElSelect v-if="field.options" v-model="editor.data[field.key]" filterable :aria-label="field.label" @change="editorFieldChanged(field.key)"><ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect><ElInput v-else v-model="editor.data[field.key]" :type="field.type || 'text'" :rows="field.type === 'textarea' ? (editor.mode === 'issue-create' ? 2 : 3) : undefined" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" /></ElFormItem>
          <div class="workbench-actions field-wide"><ElButton v-if="['issue','return-borrow'].includes(editor.mode) && record?.trackingMode === 'unit'" :icon="Camera" :disabled="locked || conflict" @click="openIssueScanner">扫描单件码</ElButton><ElButton v-if="editor.mode === 'issue'" type="primary" native-type="button" :disabled="locked || conflict || scannerVisible || !dispatchReady" :loading="busy" @click="saveEditor(false)">确认发放</ElButton><ElButton v-else type="primary" native-type="submit" :disabled="locked || conflict || (editor.mode === 'issue-create' && !selectedBatch)" :loading="busy">{{ editor.mode === 'issue-create' ? (editor.data.usage === 'borrow' ? '提交借用申请' : '提交领用申请') : '确认办理' }}</ElButton><ElButton v-if="record" :disabled="locked" @click="closeEditor">取消</ElButton></div></ElForm>
      </section>
      <template v-if="record">
        <div v-if="!editor" class="workbench-actions"><ElButton v-if="record.canIssue && cap('issueStock')" type="primary" :disabled="locked" @click="openEditor('issue')">批准并发放</ElButton>
          <ElButton v-if="record.canReject && cap('issueStock')" type="danger" plain :disabled="locked" @click="openEditor('reject')">驳回申请</ElButton>
          <ElButton v-if="record.canReview && cap('reviewIssue')" type="primary" :disabled="locked" @click="openEditor('approve')">复核通过并发放</ElButton>
          <ElButton v-if="record.canReview && cap('reviewIssue')" type="danger" plain :disabled="locked" @click="openEditor('review-reject')">复核驳回</ElButton>
          <ElButton v-if="record.canReturnBorrow" type="primary" plain :disabled="locked" @click="openEditor('return-borrow')">确认归还</ElButton>
          <ElButton v-if="record.borrow && record.status === 'issued' && cap('issueStock') && cap('adjustStock') && cap('advancedRead')" :disabled="locked" @click="router.push({ path: '/materials/incidents', query: { issueId: String(record.id) } })">异常处理</ElButton>
          <ElButton v-if="record.canCancel" :disabled="locked" @click="openEditor('cancel')">取消申请</ElButton>
          <ElButton v-if="record.status === 'issued' && record.trackingMode === 'unit'" :disabled="locked" @click="units({ issueId: record.id })">已发放单件／标签</ElButton></div>
        <dl class="workbench-summary"><div v-for="[label, value] in issueFields" :key="label"><dt>{{ label }}</dt><dd>{{ value || '—' }}</dd></div></dl>
      </template>
    </template>
    <section v-if="!loading && !issueMode && !record && editor" class="workbench-editor workbench-create" aria-label="填写申报单"><ElForm label-position="top" :disabled="locked" @submit.prevent="saveEditor(false)">
      <ElFormItem label="申报主题" required><ElInput v-model="editor.data.title" maxlength="200" @input="dirty = true" /></ElFormItem>
      <ElFormItem label="说明"><ElInput v-model="editor.data.description" type="textarea" :rows="3" maxlength="5000" @input="dirty = true" /></ElFormItem>
      <ElFormItem><ElCheckbox v-model="editor.data.shared" @change="dirty = true">部门共同填报</ElCheckbox></ElFormItem>
      <ElFormItem v-if="editor.data.shared" label="截止时间（本地时间）" required><ElInput v-model="editor.data.collaborativeDeadline" type="datetime-local" aria-label="共同申报截止时间" @input="dirty = true" /><small>所属部门人员可填写自己的明细；截止后由物资负责人汇总。</small></ElFormItem>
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
          <ElFormItem v-if="!line.catalogId" label="物资名称" required><ElInput v-model="line.name" :disabled="Boolean(line.purchaseCode)" :aria-label="`第${index + 1}项物资名称`" maxlength="200" @input="dirty = true" /></ElFormItem>
          <ElFormItem v-if="!line.catalogId" label="规格" required><ElInput v-model="line.spec" :disabled="line.purchaseSpecLocked" :aria-label="`第${index + 1}项规格`" maxlength="200" @input="dirty = true" /></ElFormItem>
          <ElFormItem v-if="!line.catalogId" label="单位" required><ElInput v-model="line.unit" :disabled="Boolean(line.purchaseCode)" :aria-label="`第${index + 1}项单位`" maxlength="30" @input="dirty = true" /></ElFormItem>
          <ElFormItem label="分类" required><ElSelect v-model="line.categoryId" :aria-label="`第${index + 1}项分类`" @change="dirty = true"><ElOption v-for="option in options(categories)" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect></ElFormItem>
          <ElFormItem label="归属区域" required><ElSelect v-model="line.regionId" :aria-label="`第${index + 1}项归属区域`" @change="dirty = true"><ElOption v-for="option in options(regions)" :key="String(option.value)" :value="option.value" :label="option.label" /></ElSelect></ElFormItem>
          <ElFormItem label="仓库" required><ElSelect v-model="line.warehouse" :aria-label="`第${index + 1}项仓库`" @change="dirty = true"><ElOption v-for="warehouse in meta?.warehouses || []" :key="warehouse.code" :value="warehouse.code" :label="warehouse.name" /></ElSelect></ElFormItem>
          <ElFormItem label="申报数量" required><ElInput v-model="line.quantity" inputmode="decimal" :aria-label="`第${index + 1}项申报数量`" @input="dirty = true" /></ElFormItem>
          <details class="field-wide workbench-line-details"><summary>补充厂家或用途（选填）</summary><div class="workbench-form">
            <ElFormItem label="申报厂家"><ElInput v-model="line.manufacturer" :aria-label="`第${index + 1}项申报厂家`" maxlength="300" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="用途"><ElInput v-model="line.purpose" :aria-label="`第${index + 1}项用途`" maxlength="1000" @input="dirty = true" /></ElFormItem>
          </div></details>
        </div>
      </section>
      <div class="workbench-actions"><ElButton native-type="submit" :disabled="locked" :loading="busy">{{ newRequestLines.length ? `保存草稿（${newRequestLines.length}项）` : '创建空草稿并继续填报' }}</ElButton><ElButton v-if="newRequestLines.length && !editor.data.shared" type="primary" :disabled="locked" :loading="busy" @click="saveEditor(false, true)">送实验室主任审核</ElButton></div></ElForm></section>
    <section v-if="legacy && !loading" class="legacy-workbench" aria-label="旧申报只读工作台">
      <ElAlert type="warning" :closable="false" title="旧申报只读历史：不能在此修改或验收，旧数量未自动计入新库存。" />
      <p>{{ legacy.order.description || '无申报说明' }} · 原状态：{{ stateName(legacy.order.status) }} · 创建：{{ legacy.order.created_at }}</p>
      <h2>申报明细</h2><div class="labos-table"><table><thead><tr><th>物资</th><th>申报数量</th><th>仓库</th><th>厂家／用途</th></tr></thead><tbody>
        <tr v-for="item in legacy.items" :key="item.id"><td>{{ item.name }} · {{ item.spec }}</td><td>{{ formatScaled(item.qty_m) }} {{ item.unit }}</td><td>{{ item.warehouse }}</td><td>{{ item.manufacturer || '—' }} / {{ item.purpose || '—' }}</td></tr>
      </tbody></table></div>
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
    <MaterialScanner v-model="scannerVisible" :batch-scan="editor?.mode === 'issue' ? scanIssueUnit : undefined" :batch-error="editor?.mode === 'issue' ? error : ''" :batch-count="dispatchCodes.length" :batch-total="Number(record?.qtyM || 0) / 1000" @scanned="scanIssueUnit" />
    <ElDialog :model-value="Boolean(eventDetail || revisionDetail)" title="完整记录" width="min(920px, calc(100% - 24px))" :before-close="closeDetails" append-to-body>
      <template v-if="eventDetail"><dl class="workbench-summary"><div v-for="[key, value] in Object.entries(eventDetail)" :key="key"><dt>{{ detailLabels[key] || key }}</dt><dd>{{ typeof value === 'object' ? JSON.stringify(value, null, 2) : value }}</dd></div></dl></template>
      <template v-if="revisionDetail"><p>{{ revisionDetail.reason }}</p><h3>修订前</h3><pre>{{ JSON.stringify(revisionDetail.before, null, 2) }}</pre><h3>修订后</h3><pre>{{ JSON.stringify(revisionDetail.after, null, 2) }}</pre></template>
      <template #footer><ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && cap('reverseReceipt')" type="danger" :disabled="locked" @click="reverseSelectedEvent()">整笔冲正此记录</ElButton><ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && cap('withdrawReceipt')" :disabled="locked" @click="reverseSelectedEvent('withdraw')">撤销此验收</ElButton><ElButton @click="closeDetails">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import PurchaseCatalogPicker from '@/components/labos/PurchaseCatalogPicker.vue'
import type { PurchaseItem } from '@/api/purchase-catalog' 
import { remainderPackage, remainderPreset, remainderBody } from '@/api/material-remainder'
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useUserStore } from '@/store/modules/user'
import { ArrowDown, ArrowLeft, Refresh, Plus, Close, Check, Printer, Download, Camera } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
import MaterialScanner from '@/components/labos/MaterialScanner.vue'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import { request, formatScaled, LabosError, secureId } from '@/api/labos-client'
import { getMeta, allRows, queryString, type Meta } from '@/api/materials'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { materialId, localDate, requiredText, scaledDecimal, workOperation, sendWorkOperation, stockIdentity,
  stockIdentityKey, mobileMaterialLabel, receiptDraft, receiptDraftChanged, receiptBody, receiptCatalog, issueUnitCodes, materialFile, validateArrivalFiles,
  originalPath, materialReportPath, materialDownload, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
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
const busy = computed(() => loading.value || preparing.value || Boolean(pendingOperation.value?.busy))
const uncertain = computed(() => Boolean(pendingOperation.value?.uncertain)), locked = computed(() => busy.value || uncertain.value)
const editor = ref<MaterialRecord | null>(null), tab = ref('items'), arrivalDate = ref(localDate()), defaults = reactive({ regionId: '', warehouse: '' })
const categories = ref<MaterialRecord[]>([]), regions = ref<MaterialRecord[]>([]), catalogs = ref<MaterialRecord[]>([]), drafts = reactive<Record<string, MaterialRecord>>({})
const newRequestLines = ref<MaterialRecord[]>([])
const events = ref<MaterialRecord[]>([]), eventPage = ref(1), eventTotal = ref(0), arrivals = ref<MaterialRecord[]>([]), arrivalPage = ref(1), arrivalTotal = ref(0)
const revisions = ref<MaterialRecord[]>([]), attachments = ref<MaterialRecord[]>([]), attachmentKind = ref<'request' | 'receipt'>('request'), attachmentOwner = ref(0)
const arrivalData = ref<MaterialRecord | null>(null), arrivalFiles = ref<File[]>([]), arrivalReason = ref(''), arrivalConflict = ref(false)
const attachmentFile = ref<File | null>(null), eventDetail = ref<MaterialRecord | null>(null), revisionDetail = ref<MaterialRecord | null>(null)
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
const receivable = computed(() => record.value?.status === 'submitted' && cap('receive'))
const selectedItems = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0 && drafts[item.id]?.selected))
const eligible = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0))
const receiptBlockers = computed(() => {
  const reasons: string[] = []
  if (conflict.value) reasons.push('单据版本或库存状态已变化，请读取并核对最新状态。')
  if (!receivable.value) reasons.push(record.value?.status !== 'submitted' ? '申报单未处于已提交状态，不能办理到货。' : '当前账号没有到货验收权限。')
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
const detailLabels: Record<string, string> = { id: '记录编号', requestId: '申报单', itemId: '物资明细', requestRevision: '申报修订', arrivalId: '到货编号', type: '事件', date: '日期', actorName: '办理人', reason: '原因', rejectedReason: '拒收原因', zeroAmountReason: '零金额原因', differenceReason: '差异说明', manufacturerReason: '厂家未标明原因', batch: '批次', expiryDate: '有效期', snapshot: '原始身份', note: '备注' }
const warehouseName = (code: string) => meta.value?.warehouses.find(row => row.code === code)?.name || code
const itemColumns: ColumnOption[] = [
  { prop: 'name', label: '物资名称', minWidth: 96, useSlot: true, className: 'labos-name-cell' },
  { prop: 'spec', label: '规格', minWidth: 82, showOverflowTooltip: true },
  { prop: 'unit', label: '单位', width: 46 },
  ...[['qtyM', '申报量'], ['acceptedQtyM', '已验量'], ['remainingQtyM', '剩余量']].map(([prop, label]) =>
    ({ prop, label, width: 58, align: 'right', useSlot: true, slotName: 'number' }))
]
const closedColumn = computed<ColumnOption[]>(() => record.value?.items?.some((row: MaterialRecord) => row.closedQtyM) ?
  [{ prop: 'closedQtyM', label: '结案量', width: 58, align: 'right', useSlot: true, slotName: 'number' }] : [])
const rowActions = { prop: 'actions', label: '操作', width: 184, useSlot: true, className: 'labos-action-cell' }
const requestColumns = computed<ColumnOption[]>(() => [...itemColumns, ...closedColumn.value,
  { prop: 'manufacturer', label: '厂家', minWidth: 70, formatter: row => row.manufacturer || '—' },
  { prop: 'regionName', label: '区域', minWidth: 60 },
  { prop: 'warehouse', label: '仓库', minWidth: 56, formatter: row => warehouseName(row.warehouse) },
  { prop: 'code', label: '物资编码', minWidth: 100, formatter: row => row.code || '待关联' },
  { prop: 'purchaseCode', label: '公司存货编码', minWidth: 100, formatter: row => row.purchaseCode || '—' },
  { prop: 'authorName', label: '填报人', minWidth: 60 },
  { prop: 'purpose', label: '用途', minWidth: 74, showOverflowTooltip: true }, rowActions])
const acceptanceColumns = computed<ColumnOption[]>(() => [
  { prop: 'selected', label: '本次', width: 48, useSlot: true, className: 'labos-check-cell' },
  ...itemColumns.map(column => ['name', 'remainingQtyM'].includes(column.prop || '') ? column : { ...column, className: 'receipt-card-secondary' }), ...closedColumn.value,
  { prop: 'receiptStatus', label: '状态', minWidth: 64, formatter: row => stateName(row.receiptStatus) },
  { prop: 'quantity', label: '合格量', minWidth: 68, useSlot: true },
  { prop: 'amount', label: '实付（元）', minWidth: 80, useSlot: true, className: 'receipt-card-input' },
  { prop: 'amountPending', label: '金额待补', width: 72, useSlot: true, align: 'center', className: 'receipt-card-input' },
  { prop: 'manufacturer', label: '申报厂家', minWidth: 70, formatter: row => row.manufacturer || '未指定', className: 'receipt-card-secondary' },
  { prop: 'actualManufacturer', label: '实到厂家', minWidth: 88, useSlot: true, className: 'receipt-card-input' },
  { prop: 'location', label: '存放位置', minWidth: 80, useSlot: true, className: 'receipt-card-input' }, { ...rowActions, width: 130 }
])
function receiptRowClass({ row }: { row: MaterialRecord }) {
  const draft = drafts[row.id]
  return draft?.selected || draft?.expanded ? 'receipt-card-editing' : ''
}
const eventColumns: ColumnOption[] = [
  { prop: 'snapshot.name', label: '物资名称', minWidth: 96, className: 'labos-name-cell' },
  { prop: 'type', label: '事件', minWidth: 72, formatter: row => stateName(row.type) },
  { prop: 'id', label: '编号', width: 55 }, { prop: 'requestRevision', label: '版本', width: 50, formatter: row => `r${row.requestRevision}` },
  { prop: 'date', label: '日期', width: 96 }, { prop: 'actorName', label: '办理人', minWidth: 65 },
  ...[['qtyM', '合格量'], ['rejectedQtyM', '拒收量'], ['closedQtyM', '结案量']].map(([prop, label]) =>
    ({ prop, label, width: 58, align: 'right', formatter: (row: MaterialRecord) => formatScaled(row[prop] || 0) })),
  { prop: 'amount', label: '实付金额', minWidth: 74, useSlot: true },
  { prop: 'manufacturer', label: '实到厂家', minWidth: 70, formatter: row => row.manufacturer || '—' },
  { prop: 'reason', label: '原因', minWidth: 68, showOverflowTooltip: true, formatter: row => row.reason || row.manufacturerReason || row.differenceReason || row.rejectedReason || row.note || '—' },
  { prop: 'reversed', label: '冲正', width: 49, formatter: row => row.reversed ? '已冲正' : '—' }, { ...rowActions, width: 232 }
]
const canPrintReceipt = (row: MaterialRecord) => row.type === 'acceptance' && !row.reversed && row.snapshot?.catalogId && row.snapshot?.regionId
const issueBatchDates = (batch: MaterialRecord) => `批号：${batch.batch || '未填写'} · 有效期：${batch.expiryDate || '未填写'}`
const issueBatchLocation = (batch: MaterialRecord) => [batch.manufacturer || '厂家未填', batch.regionName, meta.value?.warehouses.find(w => w.code === batch.warehouse)?.name || batch.warehouse, batch.location].filter(Boolean).join(' · ')
const arrivalColumns: ColumnOption[] = [{ prop: 'id', label: '到货编号', width: 110 }, { prop: 'createdAt', label: '登记时间', minWidth: 180 }, { prop: 'actorName', label: '办理人', width: 130 }, { prop: 'documentVersion', label: '资料', width: 110, useSlot: true }, { prop: 'actions', label: '操作', minWidth: 160, useSlot: true }]
const issueFields = computed(() => { const row = record.value; if (!row) return []; return [['单号', row.no], ['申请人', (row.guestBorrow ? '无账号：' : '') + row.creatorName], ['申请时间', row.createdAt], ['状态', stateName(row.status)], ['物资／规格', row.snapshot?.name + ' · ' + row.snapshot?.spec], ...(row.borrow ? [['业务类型', row.stockIncident ? '库内异常隔离' : '借用'], ['预计归还日期', row.expectedReturnDate], ['已归还／尚未归还', formatScaled(row.returnedQtyM || 0) + ' / ' + formatScaled(row.borrowedQtyM || 0) + ' ' + row.snapshot?.unit], ...(row.damagedQtyM ? [['损坏待处理', formatScaled(row.damagedQtyM) + ' ' + row.snapshot?.unit]] : []), ...(row.lostQtyM ? [['丢失／报废', formatScaled(row.lostQtyM) + ' ' + row.snapshot?.unit]] : [])] : []), ['厂家', row.manufacturer || '未填写'], ['申请数量', formatScaled(row.qtyM) + ' ' + row.snapshot?.unit], ['区域／仓库', row.snapshot?.regionName + ' / ' + warehouseName(row.warehouse)], ['批次／有效期', (row.batch || '未填') + ' / ' + (row.expiryDate || '未填')], ['位置', row.location], ['用途', row.purpose], ['办理人', row.operatorName || '待办理'], ['实际收领人', row.recipientName || '待确认'], ['复核人／时间', (row.reviewerName || '待复核') + ' / ' + (row.processedAt || '')], ['办理原因', row.reason], ...(cap('viewAmount') ? [['金额', row.status === 'issued' ? money(row.amountCents, row.amountPending) : '未记账']] : [])] })
interface Field { key: string; label: string; required?: boolean; wide?: boolean; type?: string; max?: number; decimal?: boolean; disabled?: boolean; options?: { value: string | number; label: string }[] }
const options = (rows: MaterialRecord[]) => rows.map(row => ({ value: row.id, label: row.name }))
const catalogOptions = computed(() => catalogs.value.map(row => ({ value: row.id, label: `${row.name} · ${row.spec} · ${row.unit}` })))
const newCatalogFields = computed<Field[]>(() => [ { key: 'newName', label: '物资名称', required: true }, { key: 'newSpec', label: '规格', required: true }, { key: 'newUnit', label: '基本单位', required: true }, { key: 'newCategoryId', label: '分类', required: true, options: options(categories.value) }, { key: 'newTrackingMode', label: '管理方式', options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '数量管理' }] }, { key: 'newRemark', label: '档案备注' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' } ])
const editorTitle = computed(() => ({ item: editor.value?.item ? '编辑申报物资' : '连续填报物资', header: '标题与说明', catalog: '建档并关联申报', submit: '正式提交申报', 'approve-review': '审核通过', 'request-review': '送审申报', 'withdraw-review': '撤回审核', 'return-review': '退回申报', 'reopen-shared': '调整共同申报截止时间', 'cancel-request': '作废申报单', 'delete-request': '删除整单草稿', 'delete-item': '删除明细', close: '差缺结案', withdraw: '撤销验收', reverse: '整笔冲正', attachment: '上传附件', 'remove-attachment': '移除附件', 'issue-create': editor.value?.data?.usage === 'borrow' ? '申请借用' : '申请领用', issue: '批准并发放', 'return-borrow': '确认借用归还', approve: '复核通过并发放', 'review-reject': '复核驳回', reject: '驳回申请', cancel: '取消申请' })[editor.value?.mode as string] || '录入')
const editorFields = computed<Field[]>(() => {
  const context = editor.value; if (!context) return []
  const reason = { key: 'reason', label: '操作原因', required: true, wide: true, type: 'textarea' }
  if (context.mode === 'reopen-shared') return [{ key: 'collaborativeDeadline', label: '新的截止时间（本地时间）', type: 'datetime-local', required: true, wide: true }]
  if (context.mode === 'header') return [{ key: 'title', label: '申报主题', required: true, wide: true }, { key: 'description', label: '说明', type: 'textarea', wide: true, max: 5000 }, ...(record.value?.status === 'submitted' ? [reason] : [])]
  if (context.mode === 'item' || context.mode === 'catalog') { const protectedIdentity = Boolean(context.item?.identityLocked || context.item?.hasEvents || context.item?.acceptedQtyM || context.item?.closedQtyM), linked = Boolean(context.data.catalogId)
    return [...(context.mode === 'item' ? [{ key: 'catalogId', label: '先查询已有物资', wide: true, disabled: protectedIdentity, options: catalogOptions.value }] : []),
      { key: 'name', label: '物资名称', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) }, { key: 'spec', label: '规格', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) },
      { key: 'unit', label: '单位', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity), max: 30 }, { key: 'categoryId', label: '分类', required: true, options: options(categories.value) },
      ...(context.mode === 'catalog' ? [{ key: 'trackingMode', label: '管理方式', required: true, options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '按数量管理' }] }, { key: 'remark', label: '档案备注', type: 'textarea' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' }, reason] : [
        { key: 'regionId', label: '归属区域', required: true, disabled: protectedIdentity, options: options(regions.value) }, { key: 'warehouse', label: '仓库', required: true, disabled: protectedIdentity, options: meta.value?.warehouses.map(row => ({ value: row.code, label: row.name })) || [] },
        { key: 'quantity', label: '申报数量', required: true, decimal: true }, { key: 'manufacturer', label: '申报厂家' }, { key: 'purpose', label: '用途', type: 'textarea', wide: true }, ...(record.value?.status === 'submitted' ? [reason] : [])])]
  }
  if (context.mode === 'issue-create') return [{ key: 'usage', label: '申请方式', required: true, options: [{ value: 'issue', label: '领用（使用后可退余量）' }, { value: 'borrow', label: '借用（需要归还）' }] }, { key: 'quantity', label: '申请数量', required: true, decimal: true }, ...(context.data.usage === 'borrow' ? [{ key: 'expectedReturnDate', label: '预计归还日期', type: 'date', required: true }] : []), { key: 'purpose', label: context.data.usage === 'borrow' ? '借用用途' : '领用用途', required: true, type: 'textarea' }]
  if (context.mode === 'return-borrow') {
    const measurement = context.data.bottleOpenedOn && context.data.measureUnit
    return [
      ...(remainderPackage(record.value?.trackingMode, record.value?.snapshot?.unit) ? [{ key: 'bottleOpenedOn', label: '开封日期（未开封不填）', type: 'date' }, ...(context.data.bottleOpenedOn ? [{ key: 'measureUnit', label: '余量填写方式', options: [{value:'',label:'按瓶'},{value:'mL',label:'按体积（mL）'},{value:'g',label:'按质量（g）'}] }] : [])] : []),
      ...(measurement ? [{ key: 'packageCapacity', label: `单包装净含量（${context.data.measureUnit}）`, required: true, decimal: true }, { key: 'measuredRemainder', label: `实测余量（${context.data.measureUnit}）`, required: true, decimal: true }] : [{ key: 'quantity', label: context.data.bottleOpenedOn ? '该瓶实测余量（瓶）' : `本次归还数量（${record.value?.snapshot?.unit || '库存单位'}）`, required: true, decimal: true }]),
      ...(record.value?.trackingMode === 'unit' ? [{ key: 'unitCodes', label: '本次归还单件编号（空白或换行分隔）', type: 'textarea', required: true }] : []), { key: 'note', label: '归还备注', type: 'textarea' }]
  }
  if (context.mode === 'issue') return record.value?.trackingMode === 'unit' ? [{ key: 'unitCodes', label: '本次实际发放的单件编号（空白或换行分隔）', required: true, type: 'textarea' }] : (record.value?.openedBottles || []).length ? [{ key: 'openedBottleId', label: '发放来源', options: [{value: '', label: '普通库存（不动开封余量）'}, ...(record.value?.openedBottles || []).map((bottle: MaterialRecord) => ({value:String(bottle.id), label:`开封瓶 #${bottle.id} · ${bottle.openedDate} · 余 ${bottle.measureUnit ? `${bottle.measuredRemainder} ${bottle.measureUnit}` : `${formatScaled(bottle.remainingQtyM)} ${record.value?.snapshot?.unit}` }`}))] }] : []
  if (context.mode === 'approve') return []
  if (context.mode === 'attachment') return context.attachmentKind === 'receipt' || record.value?.status === 'submitted' ? [reason] : []
  if (['submit', 'delete-item', 'request-review', 'withdraw-review', 'approve-review'].includes(context.mode)) return []
  return [reason]
})

async function load() {
  chosenIssueBatch.value = undefined
  newRequestLines.value = []
  const current = ++loadTicket; loading.value = true; error.value = ''; message.value = ''; refreshError.value = ''; record.value = null; legacy.value = null; legacyIssue.value = null; editor.value = null; eventDetail.value = null; revisionDetail.value = null; arrivalData.value = null; arrivalFiles.value = []; arrivalReason.value = ''; attachmentFile.value = null; selectedBatchKey.value = ''; scannerVisible.value = false; dirty.value = false; tab.value = 'items'; conflict.value = false
  Object.keys(drafts).forEach(key => delete drafts[key])
  try {
    const [newMeta, categoryData, regionData, catalogData] = await Promise.all([getMeta(), allRows<MaterialRecord>('/api/materials/categories'), allRows<MaterialRecord>('/api/materials/regions'), request<MaterialRecord>('/api/materials/catalog?pageSize=200')])
    if (!alive || current !== loadTicket) return
    meta.value = newMeta; categories.value = categoryData; regions.value = regionData; catalogs.value = catalogData.items
    if (isNew.value) {
      if (issueMode.value) {
        if (!cap('createIssue')) throw new Error('没有领用申请权限。')
        await searchBatches('', true); if (!alive || current !== loadTicket) return
        editor.value = { mode: 'issue-create', data: { usage: route.query.usage === 'borrow' ? 'borrow' : 'issue', quantity: '', purpose: '', expectedReturnDate: '' } }
      } else editor.value = { mode: 'new-request', data: { title: '', description: '', shared: false, collaborativeDeadline: '' } }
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
      if (issueMode.value && route.query.action === 'return' && record.value?.canReturnBorrow) {
        const unit = route.query.returnUnit
        const opened = openEditor('return-borrow')
        if (opened && record.value.trackingMode === 'unit' && typeof unit === 'string' && unit.length <= 512) Object.assign(opened.data, { quantity: '1', unitCodes: unit })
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
function selectAll(value: boolean) { if (locked.value || !receivable.value) return; eligible.value.forEach((item: MaterialRecord) => { drafts[item.id].selected = value }); dirty.value = true }
function applyDate() { for (const row of Object.values(drafts)) if (!row.dateOverride) row.date = arrivalDate.value; dirty.value = true }
function back() { router.push({ path: `/materials/${mode.value}`, query: route.query }) }
function original(revision: number) { router.push({ path: `/materials/original/${record.value!.id}`, query: { revision: String(revision) } }) }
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
function receiptBatchLabels(row: MaterialRecord) {
  const snap = row.snapshot
  const quantity = Number(row.qtyM)
  const copies = Number.isSafeInteger(quantity) && quantity > 0 && quantity % 1000 === 0 && quantity / 1000 <= 1000 ? String(quantity / 1000) : undefined
  router.push({ path: '/materials/tools', query: { mode: 'batches', action: 'labels', catalogId: String(snap.catalogId), regionId: String(snap.regionId), warehouse: String(snap.warehouse || ''), batch: String(snap.batch || ''), expiryDate: String(snap.expiryDate || ''), manufacturer: String(snap.manufacturer || ''), labelReceiptId: String(row.eventId || row.id), ...(copies ? { copies } : {}) } })
}
function units(query: Record<string, number>) { router.push({ path: '/materials/tools', query: { mode: 'units', ...query } }) }
function canBuildCatalog(item: MaterialRecord) { return cap('manageCatalog') && item.canEdit && !item.catalogId && !item.identityLocked && !item.hasEvents && !item.acceptedQtyM && !item.closedQtyM }
function report(caught: unknown) { error.value = caught instanceof Error ? caught.message : '操作失败。' }
function closeDetails() { eventDetail.value = null; revisionDetail.value = null }
function reverseSelectedEvent(action: 'reverse' | 'withdraw' = 'reverse') {
  const source = eventDetail.value, item = record.value?.items.find((row: MaterialRecord) => row.id === source?.itemId)
  if (locked.value || !source || source.type !== 'acceptance' || source.reversed || !cap(action === 'reverse' ? 'reverseReceipt' : 'withdrawReceipt') || !item) return
  eventDetail.value = null; openEditor(action, item, source)
}
function confirmDiscard() { return !hasDirty.value || window.confirm('有未保存的输入，确定放弃这些输入？') }
function closeEditor() { if (locked.value || !confirmDiscard()) return; editor.value = null; attachmentFile.value = null; dirty.value = false }
function editorFieldChanged(key: string) {
  dirty.value = true
  if (key === 'measureUnit' && editor.value) {
    const preset = remainderPreset(record.value?.snapshot?.spec)
    editor.value.data.packageCapacity = preset.measureUnit === editor.value.data.measureUnit ? preset.packageCapacity : ''
    editor.value.data.measuredRemainder = ''
  }
}
function openEditor(kind: string, item?: MaterialRecord, source?: MaterialRecord) {
  if (locked.value || editor.value && !confirmDiscard()) return
  const row = record.value, data: MaterialRecord = kind === 'header' ? { title: row?.title, description: row?.description, reason: '' }
    : kind === 'item' || kind === 'catalog' ? { catalogId: item?.catalogId || '', code: item?.code || '', name: item?.name || '', spec: item?.spec || '', unit: item?.unit || '', categoryId: item?.categoryId || '', regionId: item?.regionId || defaults.regionId, warehouse: item?.warehouse || defaults.warehouse, quantity: item ? formatScaled(item.qtyM) : '', manufacturer: item?.manufacturer || '', purpose: item?.purpose || '', reason: '', trackingMode: item?.trackingMode || 'unit', remark: '', casNumber: '', purity: '', storageConditions: '', sdsUrl: '' }
    : kind === 'reopen-shared' ? { collaborativeDeadline: '' }
    : kind === 'return-borrow' ? { quantity: formatScaled(row?.guestReturnRequestedQtyM || row?.borrowedQtyM || 0), unitCodes: row?.guestUnitCode || '', note: '', ...remainderPreset(row?.snapshot?.spec), measuredRemainder: '' }
    : { reason: '', unitCodes: '', recipientId: '', openedBottleId: '' }
  editor.value = { mode: kind, item, source, requestVersion: row?.version, itemVersion: item?.version, data: { ...data, purchaseCode: item?.purchaseCode || '', purchaseSpecLocked: Boolean(item?.purchaseCode) },
    ...(kind === 'attachment' ? { attachmentKind: attachmentKind.value, attachmentOwner: attachmentOwner.value } : {}) }
  attachmentFile.value = null
  error.value = ''; dirty.value = false
  return editor.value
}
function addRequestLine() {
  if (locked.value || newRequestLines.value.length >= 50) return
  const previous = newRequestLines.value.at(-1)
  newRequestLines.value.push({ localKey: secureId(), catalogId: '', name: '', spec: '', unit: '', categoryId: '', regionId: previous?.regionId || '', warehouse: previous?.warehouse || '', quantity: '', manufacturer: '', purpose: '' })
  dirty.value = true
}
function removeRequestLine(index: number) {
  if (locked.value || !window.confirm('移除此项未保存的申报物资？')) return
  newRequestLines.value.splice(index, 1); dirty.value = true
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
}
function newLineCatalogChanged(line: MaterialRecord) {
  const master = catalogs.value.find(row => row.id === line.catalogId)
  const matchesReference = master && ['name', 'spec', 'unit'].every(key =>
    String(master[key]).toLowerCase() === String(line[key]).toLowerCase())
  if (!matchesReference) {
    line.purchaseCode = ''
    line.purchaseSpecLocked = false
  }
  if (master) Object.assign(line, { code: master.code, name: master.name, spec: master.spec, unit: master.unit, categoryId: master.categoryId })
  else line.code = ''
  error.value = ''
  dirty.value = true
}
function editorChanged(key: string) {
  dirty.value = true
  const context = editor.value
  if (!context) return
  if (key === 'catalogId') newLineCatalogChanged(context.data)
}
async function searchCatalog(q: string) { const current = ++catalogTicket; try { const data = await request<MaterialRecord>('/api/materials/catalog?' + queryString({ q, pageSize: 200 })); if (alive && current === catalogTicket) catalogs.value = data.items } catch (caught) { if (alive && current === catalogTicket) report(caught) } }
async function searchBatches(q: string, fromRoute = false) {
  const current = ++batchTicket, query: MaterialRecord = { q, pageSize: 200, detail: 1 }
  try {
    if (fromRoute && route.query.catalogId !== undefined) {
      query.catalogId = materialId(route.query.catalogId)
      if (route.query.regionId && route.query.warehouse) Object.assign(query, { regionId: materialId(route.query.regionId), warehouse: requiredText(route.query.warehouse, '仓库', 50), batch: String(route.query.batch || ''), expiryDate: String(route.query.expiryDate || '') })
    }
    const data = await request<MaterialRecord>('/api/materials/stock/batches?' + queryString(query))
    if (!alive || current !== batchTicket) return
    batches.value = data.items.filter((row: MaterialRecord) => row.qtyM > 0)
    if (fromRoute) {
      const matching = query.catalogId && query.regionId && query.warehouse ? batches.value.filter(row => Object.entries(query).filter(([key]) => !['q', 'pageSize', 'detail'].includes(key)).every(([key, value]) => String(row[key] ?? '') === String(value))) : []
      const match = route.query.stockId ? matching.find(row => String(row.id) === materialId(route.query.stockId)) : matching.length === 1 ? matching[0] : undefined
      selectedBatchKey.value = match ? issueBatchKey(match) : ''
      chosenIssueBatch.value = match
    }
  } catch (caught) { if (alive && current === batchTicket) { report(caught); if (fromRoute) throw caught } }
}
const dispatchCodes = computed(() => String(editor.value?.data.unitCodes || '').trim().split(/\s+/).filter(Boolean))
const dispatchReady = computed(() => {
  if (record.value?.trackingMode !== 'unit') return true
  try { issueUnitCodes(editor.value?.data.unitCodes || '', record.value.qtyM); return true } catch { return false }
})
function openIssueScanner() { if (locked.value || conflict.value || !['issue','return-borrow'].includes(editor.value?.mode) || record.value?.trackingMode !== 'unit') return; scannerEditor = editor.value; scannerVisible.value = true }
async function scanIssueUnit(code: string) {
  const context = scannerEditor, issue = record.value
  if (locked.value || conflict.value || !context || context !== editor.value || !['issue','return-borrow'].includes(context.mode) || issue?.trackingMode !== 'unit') return
  preparing.value = true
  try {
    const identity = stockIdentityKey(issue), mobile=mobileMaterialLabel(code)
    if(mobile){if(mobile.kind!=='unit')throw new Error('请扫描单件工具标签，批次标签不能指定单件。');const item=await request<MaterialRecord>(`/api/lab/public-borrow/items/unit/${mobile.code}`);code=String(item.unitCode || '');if(!code)throw new Error('单件标签不可用。')}
    const result = await request<MaterialRecord>('/api/materials/scan/resolve', { method: 'POST', body: JSON.stringify({ code }) })
    const currentIssue = record.value
    if (!alive || context !== editor.value || !currentIssue || currentIssue.id !== issue.id || stockIdentityKey(currentIssue) !== identity) return
    const returning=context.mode === 'return-borrow'
    if (result.kind !== 'unit' || result.unit?.status !== (returning ? 'issued' : 'in_stock')) throw new Error(returning ? '请扫描本次借出且尚未归还的单件码。' : '请扫描在库的独立单件码，包装码或批次码不能指定实物。')
    if (stockIdentityKey(result.unit) !== identity) throw new Error('该单件的物资、区域、仓库、批次或有效期与本次领用不一致。')
    if (issue.snapshot?.stockSelection === 'exact-v1' && Number(result.unit.stockId) !== Number(issue.stockId)) throw new Error('该单件不属于本次指定厂家库存。')
    if (returning && !result.returnOptions?.some((option: MaterialRecord) => option.issueId === issue.id && option.borrow)) throw new Error('该单件不属于当前借用单。')
    const codes = String(context.data.unitCodes || '').trim().split(/\s+/).filter(Boolean)
    if (codes.includes(result.unit.code)) throw new Error('该单件已添加，请勿重复扫描。')
    const limit=returning ? scaledDecimal(context.data.quantity,3,'归还数量') : issue.qtyM
    if (codes.length >= Math.min(1000, limit / 1000)) throw new Error('已达到本次办理件数，请核对已选单件。')
    context.data.unitCodes = [...codes, result.unit.code].join('\n'); error.value = ''; dirty.value = true
    if (!returning && codes.length + 1 === issue.qtyM / 1000) scannerVisible.value = false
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
async function refresh() { if (locked.value || !confirmDiscard()) return; await load() }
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
async function submitPending() {
  const operation = pendingOperation.value, success = pendingSuccess
  if (!operation || operation.busy) return
  error.value = ''; fieldErrors.value = []
  let result: MaterialRecord
  try { result = await sendWorkOperation<MaterialRecord>(operation) }
  catch (caught) { report(caught); const failure = caught as { status?: number; errors?: MaterialRecord[] }; fieldErrors.value = failure.errors || []; for (const entry of fieldErrors.value) if (drafts[entry.itemId]) drafts[entry.itemId].expanded = true; conflict.value = failure.status === 409; latestRead.value = false; if (!operation.uncertain) pendingOperation.value = null; return }
  pendingOperation.value = null; pendingSuccess = null; conflict.value = false; fieldErrors.value = []; error.value = ''; message.value = '操作已成功保存。'
  try { await success?.(result) } catch (caught) { refreshError.value = '操作已保存，后续读取失败；不要重复提交。' + (caught instanceof Error ? caught.message : '') }
}
async function retry() { if (pendingOperation.value?.idempotent && pendingOperation.value.uncertain && !busy.value) await submitPending() }
async function saveEditor(continueAdding: boolean, requestReview = false) {
  if (locked.value || conflict.value || !editor.value) return
  if (requestReview && !window.confirm('提交后草稿进入待复核，尚不会入库；需要修改时可先撤回。确定提交申请？')) return
  preparing.value = true
  const context = editor.value, row = record.value, data = context.data, kind = context.mode
  try {
    let path = '', method = 'POST', idempotent = false, body: MaterialRecord = {}, rootPath = row ? `/api/materials/requests/${materialId(row.id)}` : ''
    const tokens = { requestVersion: context.requestVersion, ...(context.item ? { version: context.itemVersion } : {}) }
    if (kind === 'new-request') {
      path = '/api/materials/requests'; body = { title: requiredText(data.title, '申报主题'), description: data.description }
      if (data.shared) { const date = new Date(data.collaborativeDeadline); if (!data.collaborativeDeadline || !Number.isFinite(date.getTime())) throw new Error('请选择共同申报截止时间。'); body.collaborativeDeadline = date.toISOString() }
      if (newRequestLines.value.length) {
        body.items = newRequestLines.value.map((line, index) => {
          try {
            scaledDecimal(line.quantity, 3, '申报数量')
            return { catalogId: line.catalogId ? Number(materialId(line.catalogId)) : null, name: requiredText(line.name, '物资名称'), spec: line.catalogId ? (line.spec || '') : requiredText(line.spec, '规格'), purchaseCode: line.purchaseCode || '', unit: requiredText(line.unit, '单位', 30), categoryId: Number(materialId(line.categoryId)), regionId: Number(materialId(line.regionId)), warehouse: requiredText(line.warehouse, '仓库', 50), quantity: line.quantity, manufacturer: line.manufacturer, purpose: line.purpose }
          } catch (caught) { throw new Error(`第${index + 1}项：${caught instanceof Error ? caught.message : '输入无效'}`) }
        })
        if (requestReview) body.requestReview = true
        path += '/batch-draft'; idempotent = true
      }
    }
    else if (kind === 'reopen-shared') { const date = new Date(data.collaborativeDeadline); if (!data.collaborativeDeadline || !Number.isFinite(date.getTime())) throw new Error('请选择新的截止时间。'); path = rootPath + '/reopen'; body = { ...tokens, collaborativeDeadline: date.toISOString() } }
    else if (kind === 'header') { path = rootPath; method = 'PATCH'; body = { ...tokens, title: requiredText(data.title, '申报主题'), description: data.description, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '修订原因', 2000) } : {}) } }
    else if (kind === 'item' || kind === 'catalog') {
      body = { ...tokens, catalogId: data.catalogId ? Number(data.catalogId) : null, code: data.code, purchaseCode: data.purchaseCode || '', name: requiredText(data.name, '物资名称'), spec: data.catalogId ? (data.spec || '') : requiredText(data.spec, '规格'), unit: requiredText(data.unit, '单位', 30), categoryId: Number(materialId(data.categoryId)) }
      if (kind === 'catalog') { path = `${rootPath}/items/${materialId(context.item.id)}/catalog`; idempotent = true; body = { ...body, itemVersion: context.itemVersion, trackingMode: data.trackingMode, remark: data.remark, casNumber: data.casNumber, purity: data.purity, storageConditions: data.storageConditions, sdsUrl: data.sdsUrl, reason: requiredText(data.reason, '建档原因', 1000) } }
      else { scaledDecimal(data.quantity, 3, '申报数量'); Object.assign(body, { regionId: Number(materialId(data.regionId)), warehouse: requiredText(data.warehouse, '仓库', 50), quantity: data.quantity, manufacturer: data.manufacturer, purpose: data.purpose }); if (row?.status === 'submitted') body.reason = requiredText(data.reason, '修订原因', 2000); path = `${rootPath}/items${context.item ? '/' + materialId(context.item.id) : ''}`; method = context.item ? 'PATCH' : 'POST' }
    } else if (['request-review', 'withdraw-review', 'return-review', 'approve-review'].includes(kind)) {
      const action = kind === 'request-review' ? 'request' : kind === 'withdraw-review' ? 'withdraw' : kind === 'approve-review' ? 'approve' : 'return'
      path = `${rootPath}/review/${action}`; idempotent = true; body = { ...tokens, ...(action === 'return' ? { reason: requiredText(data.reason, '退回原因', 1000) } : {}) }
    } else if (kind === 'submit') { path = rootPath + '/submit'; body = tokens }
    else if (kind === 'delete-request' || kind === 'cancel-request') { path = rootPath + (kind === 'cancel-request' ? '/cancel' : ''); method = kind === 'delete-request' ? 'DELETE' : 'POST'; body = { ...tokens, reason: requiredText(data.reason, '操作原因', 1000) } }
    else if (kind === 'delete-item') { path = rootPath + '/items/' + materialId(context.item.id); method = 'DELETE'; body = tokens }
    else if (kind === 'close' || kind === 'reverse' || kind === 'withdraw') { idempotent = true; path = kind === 'close' ? `${rootPath}/items/${materialId(context.item.id)}/close` : `/api/materials/receipts/${materialId(context.source.id)}/${kind}`; body = { ...tokens, reason: requiredText(data.reason, '操作原因', 1000), ...(kind === 'close' ? receiptCatalog(context.item, drafts[context.item.id]) : {}) } }
    else if (kind === 'issue-create') { if (!selectedBatch.value) throw new Error('请选择真实库存批次。'); const quantity = scaledDecimal(data.quantity, 3, '申请数量'); if (quantity > selectedBatch.value.qtyM) throw new Error('数量超过显示的批次余额。'); path = '/api/materials/issues'; idempotent = true; body = { ...stockIdentity(selectedBatch.value), stockId: Number(materialId(selectedBatch.value.id)), quantity: data.quantity, purpose: requiredText(data.purpose, data.usage === 'borrow' ? '借用用途' : '领用用途', 1000), ...(data.usage === 'borrow' ? { borrow: true, expectedReturnDate: requiredText(data.expectedReturnDate, '预计归还日期', 10) } : {}) } }
    else if (kind === 'return-borrow') {
      const measured = data.bottleOpenedOn && data.measureUnit
      const qty = measured ? 0 : scaledDecimal(data.quantity, 3, '归还数量')
      path = `/api/materials/issues/${materialId(row!.id)}/return-borrow`; idempotent = true
      body = { version: context.requestVersion, note: data.note || '', ...(measured ? remainderBody(data) : { quantity: data.quantity, ...(data.bottleOpenedOn ? { bottleOpenedOn: data.bottleOpenedOn } : {}) }), ...(row!.trackingMode === 'unit' ? { unitCodes: issueUnitCodes(data.unitCodes, qty) } : {}) }
    }
    else if (['issue', 'reject', 'cancel', 'approve', 'review-reject'].includes(kind)) { path = `/api/materials/issues/${materialId(row!.id)}/${kind === 'issue' ? 'dispatch' : kind}`; idempotent = true; body = { version: context.requestVersion, ...(kind === 'issue' ? (row!.trackingMode === 'unit' ? { unitCodes: issueUnitCodes(data.unitCodes, row!.qtyM) } : data.openedBottleId ? { openedBottleId: Number(materialId(data.openedBottleId)) } : {}) : kind === 'approve' ? { reason: '' } : { reason: requiredText(data.reason, '办理原因', 1000) }) } }
    else if (kind === 'attachment') { if (!attachmentFile.value) throw new Error('请选择附件。'); body = { ...await materialFile(attachmentFile.value), ...(context.attachmentKind === 'request' ? { requestVersion: context.requestVersion } : {}), ...(context.attachmentKind === 'receipt' || row?.status === 'submitted' ? { reason: requiredText(data.reason, '附件说明／修改原因', 2000) } : {}) }; path = `/api/materials/${context.attachmentKind === 'request' ? 'requests' : 'receipts'}/${materialId(context.attachmentOwner)}/attachments` }
    else if (kind === 'remove-attachment') { path = '/api/materials/attachments/' + materialId(context.source.id); method = 'DELETE'; body = { requestVersion: context.requestVersion, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '移除原因', 2000) } : {}) } }
    if (!path) throw new Error('未知操作。')
    const operation = workOperation(path, body, idempotent, method)
    preparing.value = false
    await execute(operation, async result => {
      dirty.value = false; attachmentFile.value = null; editor.value = null
      if (kind === 'new-request') { const hasLines = newRequestLines.value.length > 0; newRequestLines.value = []; record.value = result; syncDrafts(); const query = { ...route.query }; if (hasLines) delete query.addItem; else query.addItem = '1'; await router.replace({ path: `/materials/requests/${materialId(result.id)}/workbench`, query }); return }
      if (kind === 'delete-request') { await router.push('/materials/requests'); return }
      if (kind === 'issue-create') { record.value = result.issue; await router.replace(`/materials/issues/${materialId(result.issue.id)}/workbench`); return }
      if (['issue', 'reject', 'cancel', 'approve', 'review-reject', 'return-borrow'].includes(kind)) { record.value = result.issue; message.value = kind === 'return-borrow' ? '已确认归还，库存已恢复。' : kind === 'issue' ? '已批准并发放，库存已扣减。' : kind === 'approve' ? '复核通过，实际发放已记账。' : '领用申请已办理，未扣库存。'; return }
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
function invalidatePosition(item: MaterialRecord) { const row = drafts[item.id]; row.position = null; row.positionRead = (row.positionRead || 0) + 1; dirty.value = true }
async function readPosition(item: MaterialRecord, force = false): Promise<MaterialRecord> {
  const row = drafts[item.id], identity = { ...stockIdentity({ ...item, ...row, catalogId: item.catalogId || row.catalogId }) }, key = stockIdentityKey(identity)
  if (!identity.catalogId || row.catalogId === 'new' && !item.catalogId) return { key, location: row.location || '', locationVersion: 0 }
  if (!force && row.position?.key === key) return row.position
  const current = row.positionRead = (row.positionRead || 0) + 1, orderId = record.value?.id
  const position = await request<MaterialRecord>('/api/materials/stock/position?' + queryString({ ...identity, manufacturer: row.manufacturerStatus === 'unknown' ? '' : row.manufacturer }))
  if (!alive || orderId !== record.value?.id || current !== row.positionRead || key !== stockIdentityKey({ ...item, ...row, catalogId: item.catalogId || row.catalogId })) throw new Error('批次已变化，请重新读取位置。')
  row.position = { key, location: position.location, locationVersion: position.locationVersion }
  if (!row.location || !cap('manageLocation')) row.location = row.position.location
  return row.position
}
async function receiveSelected() {
  if (locked.value || conflict.value || !receivable.value || !record.value) return
  if (receiptBlockers.value.length) { for (const item of selectedItems.value) drafts[item.id].expanded = true; return }
  if (arrivalFiles.value.length || arrivalReason.value.trim()) { error.value = '上次到货仍有待上传资料，请先上传或明确放弃，再开始下一次到货。'; return }
  preparing.value = true; error.value = ''; fieldErrors.value = []
  try {
    const items: MaterialRecord[] = []
    for (const item of selectedItems.value) { try { const body = receiptBody(item, drafts[item.id], catalogs.value), position = await readPosition(item); body.locationVersion = position.locationVersion; if (!body.location || !cap('manageLocation')) body.location = position.location; items.push(body) } catch (caught) { drafts[item.id].expanded = true; fieldErrors.value.push({ itemId: item.id, message: item.name + '：' + (caught instanceof Error ? caught.message : '输入错误') }) } }
    if (fieldErrors.value.length) { error.value = '本次未提交，请处理所列问题。'; return }
    const direct = cap('confirmReceipt')
    if (direct && !window.confirm('确认本次所选物资符合申报要求并入库？')) return
    const operation = workOperation(`/api/materials/requests/${materialId(record.value.id)}/receipts/${direct ? 'confirm' : 'batch'}`, { version: record.value.version, items }, true)
    preparing.value = false
    await execute(operation, async result => {
      for (const body of items) delete drafts[body.itemId]; syncDrafts(); dirty.value = false; arrivalData.value = null
      if (direct) { message.value = `到货 #${result.arrivalId} 已入库，请在验收历史查看单件并打印标签。`; await readCurrentRequest(); tab.value = 'events'; await readEvents() }
      else { message.value = `到货 #${result.arrivalId} 已提交待复核，尚未入账。`; tab.value = 'arrivals'; await readArrivals() }
    })
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
async function reviewArrival(a: MaterialRecord, action: 'approve' | 'reject') {
  if (locked.value) return
  if (action === 'approve' && (Number(a.operatorId) === Number(user.info.userId) || Number(a.recipientId) === Number(user.info.userId)) && !window.confirm('本次到货由您办理或收领。确认由本人复核并入账？')) return
  try { const reason = action === 'reject' ? requiredText(reviewReason[a.id], '驳回原因', 1000) : reviewReason[a.id] || ''
    await execute(workOperation(`/api/materials/arrivals/${materialId(a.id)}/${action}`, { version: a.version, reason }, true), async () => {
      message.value = action === 'approve' ? '复核通过，已入账。' : '复核驳回，库存未变。'; await readCurrentRequest(); await readArrivals()
    })
  } catch (caught) { report(caught) }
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
function chooseArrivalFiles(event: Event) { if (locked.value) return; const files = [...arrivalFiles.value, ...Array.from((event.target as HTMLInputElement).files || [])]; try { validateArrivalFiles(files); arrivalFiles.value = files } catch (caught) { report(caught) } }
async function reloadArrival() { if (locked.value || !arrivalData.value) return; const id = arrivalData.value.arrival.id, orderId = record.value!.id, current = ++arrivalTicket; const data = await request<MaterialRecord>(`/api/materials/arrivals/${materialId(id)}/documents`); if (alive && current === arrivalTicket && arrivalData.value?.arrival.id === id && data.arrival?.id === id && data.arrival.requestId === orderId) { arrivalData.value = data; arrivalConflict.value = false; refreshError.value = '已读取最新资料版本，待上传文件和原因保留；请核对后再确认。' } }
async function saveArrival() {
  if (locked.value || !arrivalData.value || !cap('receive') || !cap('viewAmount') || arrivalConflict.value) return
  preparing.value = true
  try { validateArrivalFiles(arrivalFiles.value); const id = arrivalData.value.arrival.id, reason = arrivalData.value.version ? requiredText(arrivalReason.value, '替换原因', 1000) : '', files = []; for (const file of arrivalFiles.value) files.push(await materialFile(file)); const operation = workOperation(`/api/materials/arrivals/${materialId(id)}/documents`, { version: arrivalData.value.version, reason, files }, true); preparing.value = false; await execute(operation, result => { if (result.arrival?.id !== id || result.arrival?.requestId !== record.value?.id) throw new Error('返回资料归属不一致，请重新查询。'); arrivalData.value = result; arrivalFiles.value = []; arrivalReason.value = ''; message.value = `到货 #${id} 资料 v${result.version} 已保存，库存未重复记账。` }); if (conflict.value) { arrivalConflict.value = true; conflict.value = false } }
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
watch([() => route.path, () => route.query.archiveId, () => route.query.itemId, () => route.query.catalogId, () => route.query.regionId, () => route.query.warehouse, () => route.query.batch, () => route.query.expiryDate, () => route.query.eventId, () => route.query.eventItemId, () => route.query.usage, () => route.query.stockId, () => route.query.action, () => route.query.returnUnit], load, { immediate: true })
onBeforeUnmount(() => { alive = false; loadTicket++; readTicket++; catalogTicket++; batchTicket++; arrivalTicket++ })
</script>

<style scoped>
.legacy-workbench h2{margin:24px 0 12px;font-size:18px}.legacy-workbench table{width:100%;border-collapse:collapse}.legacy-workbench th,.legacy-workbench td{text-align:left;padding:10px;border-bottom:1px solid var(--el-border-color)}.native-workbench{font-size:14px;letter-spacing:0;min-width:0}.workbench-heading,.workbench-title,.workbench-actions,.workbench-section-heading,.workbench-submitbar{display:flex;align-items:center;gap:12px}.workbench-heading,.workbench-section-heading,.workbench-submitbar{justify-content:space-between;flex-wrap:wrap}.workbench-title{min-width:0}.workbench-title>div{min-width:0}.workbench-title h1{font-size:22px;line-height:1.4;margin:0;overflow-wrap:anywhere}.workbench-title p{margin:4px 0;color:var(--el-text-color-secondary);font-size:13px}.workbench-actions{flex-wrap:wrap}.workbench-actions :deep(.el-button+.el-button){margin-left:0}.workbench-tabs{padding:16px 0;border-bottom:1px solid var(--el-border-color)}.workbench-commandbar{padding:16px 0}.workbench-description{white-space:pre-wrap;overflow-wrap:anywhere;color:var(--el-text-color-secondary)}.workbench-editor,.workbench-receipt-detail,.workbench-attachments,.workbench-revisions{padding:20px 0;border-block:1px solid var(--el-border-color);margin-top:16px}.workbench-editor h2,.workbench-receipt-detail h2,.workbench-attachments h2,.workbench-revisions h2{font-size:18px;line-height:1.4;margin:0 0 16px}.workbench-form{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 16px}.workbench-form .field-wide{grid-column:1/-1}.workbench-form :deep(.el-select){width:100%}.workbench-form :deep(.el-form-item){min-width:0}.workbench-date{display:flex;align-items:center;gap:8px;font-size:13px}.workbench-date :deep(.el-input){width:160px}.receipt-blockers{padding:12px 16px;margin:12px 0;color:var(--el-color-warning-dark-2);background:var(--el-color-warning-light-9);border-radius:4px}.receipt-blockers ul{margin:6px 0 0;padding-left:20px}.workbench-submitbar{padding:16px 0;border-top:1px solid var(--el-border-color)}.workbench-notice{margin-top:12px}.workbench-summary{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px;padding:16px 0}.workbench-summary>div{min-width:0}.workbench-summary dt{font-size:13px;color:var(--el-text-color-secondary)}.workbench-summary dd{margin:4px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}.workbench-document-version{padding:12px 0;border-bottom:1px solid var(--el-border-color)}.workbench-document-version a{display:block;overflow-wrap:anywhere;color:var(--el-color-primary)}.workbench-revisions>section{padding:16px 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px}input[type=file]{max-width:100%}.native-workbench :deep(.el-alert){margin:12px 0}.native-workbench :deep(.el-table .el-input){margin:4px 0}.native-workbench :deep(.el-table .el-input input){min-width:0}.native-workbench :deep(.el-table .cell){overflow-wrap:anywhere}
.workbench-new-line{padding:12px 0;border-top:1px solid var(--el-border-color);margin-top:12px}.workbench-new-line .workbench-form{margin-top:12px}.workbench-line-details summary{cursor:pointer;color:var(--el-color-primary);font-size:13px}.workbench-defaults{padding:0 0 12px;align-items:flex-end}.workbench-defaults>label{display:grid;gap:6px;flex:0 1 240px;min-width:0;max-width:100%;font-size:13px}.workbench-defaults :deep(.el-select){width:100%}
.workbench-tabs,.workbench-commandbar,.workbench-submitbar{padding-block:12px}
.workbench-create{margin-top:12px;padding-block:12px}
.native-workbench :deep(.el-form-item){margin-bottom:12px}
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
:global(.labos-batch-options .el-select-dropdown__item) { height: auto; min-height: 44px; padding: 8px 12px; display: grid; gap: 2px; white-space: normal; line-height: 1.45; overflow-wrap: anywhere; }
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
</style>
