<template>
  <section class="labos-workspace native-workbench" :aria-busy="busy" :data-workbench="mode">
    <header class="workbench-heading">
      <div class="workbench-title"><ElButton :icon="ArrowLeft" circle aria-label="返回列表" :disabled="locked" @click="back" />
        <div><h1>{{ record?.title || record?.snapshot?.name || (issueMode ? '新建领用申请' : '新建申报单') }}</h1>
          <p>{{ record?.no }}<template v-if="record?.revision"> · 申报 r{{ record.revision }}</template>
            <template v-if="record"> · 读取版本 {{ record.version }} · {{ record.creatorName }}</template></p></div>
      </div>
      <div class="workbench-actions">
        <ElTag v-if="record">{{ stateName(record.status) }}</ElTag>
        <ElTooltip content="重新读取"><ElButton :icon="Refresh" circle aria-label="重新读取" :disabled="locked" @click="refresh" /></ElTooltip>
        <ElButton v-if="!issueMode && record?.revision" :icon="Printer" :disabled="locked" @click="original(record.revision)">原单</ElButton>
        <ElDropdown v-if="!issueMode && record && cap('export')" :disabled="locked" @command="downloadReport">
          <ElButton :icon="Download" :disabled="locked">导出报表</ElButton>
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

    <template v-if="!loading && !issueMode && record">
      <nav class="workbench-actions workbench-tabs" aria-label="申报单内分区">
        <ElButton :type="tab === 'items' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('items')">{{ acceptanceMode ? '本次到货' : '申报明细' }}</ElButton>
        <ElButton :type="tab === 'events' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('events')">验收历史</ElButton>
        <ElButton v-if="cap('viewAmount')" :type="tab === 'arrivals' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('arrivals')">到货资料</ElButton>
        <ElButton :type="tab === 'attachments' ? 'primary' : 'default'" :disabled="locked" @click="openAttachments('request', record.id)">申报附件</ElButton>
        <ElButton v-if="record.revision" :type="tab === 'revisions' ? 'primary' : 'default'" :disabled="locked" @click="switchTab('revisions')">原提交版／修订</ElButton>
      </nav>
      <p v-if="record.description" class="workbench-description">{{ record.description }}</p>
      <div v-if="tab === 'items' && !acceptanceMode" class="workbench-actions workbench-commandbar">
        <ElButton v-if="record.canAddItem" :icon="Plus" type="primary" :disabled="locked" @click="openEditor('item')">添加申报物资</ElButton>
        <ElButton v-if="record.canEditHeader" :disabled="locked" @click="openEditor('header')">{{ record.status === 'submitted' ? '修订标题／说明' : '编辑标题／说明' }}</ElButton>
        <ElButton v-if="record.canSubmit" :disabled="locked" @click="openEditor('submit')">复核并提交整单</ElButton>
        <ElButton v-if="record.status === 'submitted'" :disabled="locked" @click="router.push({ path: `/materials/acceptance/${record.id}/workbench`, query: { ...route.query, status: 'open', page: '1' } })">办理验收</ElButton>
        <ElButton v-if="record.canCancel" type="danger" plain :disabled="locked" @click="openEditor('cancel-request')">作废</ElButton>
        <ElButton v-if="record.canDelete" type="danger" plain :disabled="locked" @click="openEditor('delete-request')">删除整单草稿</ElButton>
      </div>
      <div v-if="tab === 'items' && !acceptanceMode && record.canAddItem" class="workbench-actions workbench-defaults">
        <label>本单新增默认区域<ElSelect v-model="defaults.regionId" clearable :disabled="locked"><ElOption v-for="region in regions" :key="region.id" :value="region.id" :label="region.name" /></ElSelect></label>
        <label>本单新增默认仓库<ElSelect v-model="defaults.warehouse" clearable :disabled="locked"><ElOption v-for="warehouse in meta?.warehouses" :key="warehouse.code" :value="warehouse.code" :label="warehouse.name" /></ElSelect></label>
      </div>
      <div v-if="tab === 'items' && acceptanceMode" class="workbench-actions workbench-commandbar">
        <ElCheckbox :model-value="allSelected" :indeterminate="someSelected && !allSelected" :disabled="locked || !receivable" @change="selectAll(Boolean($event))">选择全部待验项</ElCheckbox>
        <label class="workbench-date">本次默认日期<ElInput v-model="arrivalDate" type="date" :disabled="locked || !receivable" @change="applyDate" /></label>
        <span>本次已选 {{ selectedItems.length }} 项</span>
      </div>

      <section v-if="editor" class="workbench-editor" :aria-label="editorTitle">
        <div class="workbench-section-heading"><h2>{{ editorTitle }}</h2><ElButton :icon="Close" circle aria-label="关闭录入" :disabled="locked" @click="closeEditor" /></div>
        <p v-if="editor.mode === 'submit'">{{ record.title }} · {{ record.items.length }} 项。提交后固定原单；普通填报人只读，受控修订须保留原因。</p>
        <p v-if="['delete-request', 'delete-item'].includes(editor.mode)">删除后不能继续使用此草稿；关联权限和版本由服务端再次核验。</p>
        <p v-if="editor.mode === 'close'">拒收不会减少剩余需求。结案将把当前剩余需求 {{ formatScaled(editor.item.remainingQtyM) }} {{ editor.item.unit }} 明确终止。</p>
        <p v-if="editor.mode === 'reverse'">整笔冲正原合格验收，精确回退原数量与金额；已出库的单件不能冲正。</p>
        <ElForm label-position="top" :disabled="locked" class="workbench-form" @submit.prevent="saveEditor(false)">
          <ElFormItem v-for="field in editorFields" :key="field.key" :label="field.label" :required="field.required" :class="{ 'field-wide': field.wide }">
            <ElSelect v-if="field.options" v-model="editor.data[field.key]" filterable clearable :remote="field.key === 'catalogId'" :remote-method="searchCatalog" :disabled="field.disabled" @change="editorChanged(field.key)">
              <ElOption v-for="option in field.options" :key="String(option.value)" :value="option.value" :label="option.label" />
            </ElSelect>
            <ElInput v-else v-model="editor.data[field.key]" :type="field.type || 'text'" :rows="field.type === 'textarea' ? 3 : undefined"
              :disabled="field.disabled" :maxlength="field.max || 2000" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" />
          </ElFormItem>
          <div v-if="editor.mode === 'attachment'" class="field-wide"><input type="file" aria-label="选择附件" :disabled="locked" @change="chooseAttachment" /></div>
          <div class="workbench-actions field-wide">
            <ElButton type="primary" native-type="submit" :loading="busy" :disabled="uncertain || conflict">{{ editor.mode === 'item' ? '保存本行' : '确认保存' }}</ElButton>
            <ElButton v-if="editor.mode === 'item' && !editor.item" :disabled="locked || conflict" @click="saveEditor(true)">保存并继续添加</ElButton>
            <ElButton :disabled="locked" @click="closeEditor">取消</ElButton>
            <span v-if="editor.requestVersion">基于单据 v{{ editor.requestVersion }}<template v-if="editor.itemVersion"> · 明细 v{{ editor.itemVersion }}</template></span>
          </div>
        </ElForm>
      </section>

      <div v-if="tab === 'items'" class="labos-table">
        <ArtTable :data="record.items" :columns="acceptanceMode ? acceptanceColumns : requestColumns" :show-table-header="false" :border="true"
          empty-height="auto" empty-text="暂无明细" row-key="id">
          <template #selected="{ row }"><ElCheckbox v-model="drafts[row.id].selected" :disabled="locked || !receivable || row.remainingQtyM <= 0" :aria-label="`本次到货选择${row.name}`" @change="dirty = true" /></template>
          <template #name="{ row }"><strong>{{ row.name }}</strong><small class="labos-secondary">{{ row.spec }} · {{ row.unit }}</small><small class="labos-secondary">{{ row.code || '待关联资料' }}</small></template>
          <template #qtyM="{ row }">{{ formatScaled(row.qtyM) }} {{ row.unit }}<small class="labos-secondary">剩余 {{ formatScaled(row.remainingQtyM) }} · 已验 {{ formatScaled(row.acceptedQtyM || 0) }} · 结案 {{ formatScaled(row.closedQtyM || 0) }}</small></template>
          <template #quantity="{ row }"><ElInput v-model="drafts[row.id].quantity" :disabled="locked || !receivable || row.remainingQtyM <= 0" inputmode="decimal" :aria-label="`${row.name}本次合格数量`" @input="dirty = true" /></template>
          <template #amount="{ row }"><ElInput v-model="drafts[row.id].amount" :disabled="locked || !receivable || row.remainingQtyM <= 0" inputmode="decimal" :aria-label="`${row.name}实付总额`" @input="dirty = true" /></template>
          <template #manufacturer="{ row }"><small class="labos-secondary">申报：{{ row.manufacturer || '未指定' }}</small>
            <ElInput v-if="acceptanceMode" v-model="drafts[row.id].manufacturer" :disabled="locked || !receivable || row.remainingQtyM <= 0 || drafts[row.id].manufacturerStatus === 'unknown'" :aria-label="`${row.name}实到厂家`" @input="dirty = true" /><span v-else>{{ row.manufacturer || '—' }}</span>
            <ElInput v-if="acceptanceMode" v-model="drafts[row.id].location" :disabled="locked || !receivable || !cap('manageLocation') || row.remainingQtyM <= 0" :aria-label="`${row.name}存放位置`" placeholder="存放位置（选填）" @input="dirty = true" /></template>
          <template #actions="{ row }"><div class="workbench-actions">
            <template v-if="acceptanceMode"><ElButton link type="primary" :disabled="locked" @click="drafts[row.id].expanded = !drafts[row.id].expanded">批次／差异</ElButton>
              <ElButton v-if="receivable && row.remainingQtyM > 0 && cap('closeReceipt')" link :disabled="locked" @click="openEditor('close', row)">结案</ElButton></template>
            <template v-else><ElButton v-if="row.canEdit" link type="primary" :disabled="locked" @click="openEditor('item', row)">{{ record.status === 'submitted' ? '受控修订' : '编辑' }}</ElButton>
              <ElButton v-if="row.canDelete" link type="danger" :disabled="locked" @click="openEditor('delete-item', row)">删除</ElButton>
              <ElButton v-if="canBuildCatalog(row)" link :disabled="locked" @click="openEditor('catalog', row)">建档并关联</ElButton></template>
          </div></template>
        </ArtTable>
      </div>
      <template v-if="tab === 'items' && acceptanceMode">
        <section v-for="item in record.items.filter((entry: MaterialRecord) => drafts[entry.id]?.expanded && entry.remainingQtyM > 0)" :key="item.id" class="workbench-receipt-detail" :data-receipt-item="item.id">
          <div class="workbench-section-heading"><h2>{{ item.name }} · 批次与差异</h2><ElButton :icon="Close" circle :aria-label="`收起${item.name}批次与差异`" :disabled="locked" @click="drafts[item.id].expanded = false" /></div>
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
            <ElFormItem label="零金额原因"><ElInput v-model="drafts[item.id].zeroAmountReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="厂家状态"><ElCheckbox :model-value="drafts[item.id].manufacturerStatus === 'unknown'" @change="drafts[item.id].manufacturerStatus = $event ? 'unknown' : 'known'; dirty = true">厂家未标明</ElCheckbox></ElFormItem>
            <ElFormItem label="厂家未标明原因"><ElInput v-model="drafts[item.id].manufacturerReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="差异说明"><ElInput v-model="drafts[item.id].differenceReason" @input="dirty = true" /></ElFormItem>
            <ElFormItem label="本次备注" class="field-wide"><ElInput v-model="drafts[item.id].note" type="textarea" @input="dirty = true" /></ElFormItem>
            <div class="workbench-actions field-wide"><ElButton :disabled="locked || !receivable" @click="readPosition(item, true).catch(report)">读取本批当前位置</ElButton>
              <span>位置版本 {{ drafts[item.id].position?.locationVersion ?? '未读取' }}。拒收不减少剩余需求。</span></div>
          </ElForm>
        </section>
        <footer class="workbench-submitbar"><span>本次 {{ selectedItems.length }} 项，不含未勾选物资</span>
          <ElButton type="primary" :icon="Check" :loading="busy" :disabled="locked || conflict || !receivable || !selectedItems.length" @click="receiveSelected">确认本次到货</ElButton></footer>
      </template>

      <section v-if="tab === 'events'" class="labos-table">
        <ArtTable :data="events" :columns="eventColumns" :border="true" :show-table-header="false" empty-height="auto" empty-text="暂无验收事件">
          <template #event="{ row }"><strong>{{ stateName(row.type) }} #{{ row.id }}</strong><small class="labos-secondary">{{ row.date }} · {{ row.actorName }} · r{{ row.requestRevision }}{{ row.reversed ? ' · 已冲正' : '' }}</small></template>
          <template #quantities="{ row }">合格 {{ formatScaled(row.qtyM || 0) }} / 拒收 {{ formatScaled(row.rejectedQtyM || 0) }} / 结案 {{ formatScaled(row.closedQtyM || 0) }}</template>
          <template #amount="{ row }">{{ money(row.amountCents) }}</template>
          <template #reason="{ row }"><span>{{ row.manufacturerStatus === 'unknown' ? row.manufacturerReason : row.manufacturer }}</span><p>{{ row.reason || row.differenceReason || row.rejectedReason || row.note }}</p></template>
          <template #actions="{ row }"><div class="workbench-actions"><ElButton v-if="cap('viewAmount')" link :disabled="locked" @click="openAttachments('receipt', row.id)">附件</ElButton>
            <ElButton v-if="row.unitCount" link :disabled="locked" @click="units({ receiptId: row.id })">单件／标签</ElButton>
            <ElButton v-if="row.type === 'acceptance' && !row.reversed && cap('reverseReceipt')" link type="danger" :disabled="locked" @click="openEditor('reverse', record.items.find((entry: MaterialRecord) => entry.id === row.itemId), row)">整笔冲正</ElButton>
            <ElButton link @click="eventDetail = row">全部字段</ElButton></div></template>
        </ArtTable><ElPagination :current-page="eventPage" :page-size="20" :total="eventTotal" layout="total, prev, next" @current-change="eventPage = $event; readEvents().catch(report)" />
      </section>
      <section v-if="tab === 'arrivals'" class="labos-table"><ArtTable :data="arrivals" :columns="arrivalColumns" :show-table-header="false" :border="true" empty-height="auto" empty-text="尚无到货登记">
        <template #documentVersion="{ row }">{{ row.documentVersion ? `v${row.documentVersion}` : '资料待补' }}</template>
        <template #actions="{ row }"><ElButton link type="primary" :disabled="locked" @click="openArrival(row.id).catch(report)">查看／补传资料</ElButton></template>
      </ArtTable><ElPagination :current-page="arrivalPage" :page-size="20" :total="arrivalTotal" layout="total, prev, next" @current-change="arrivalPage = $event; readArrivals().catch(report)" /></section>
      <section v-if="arrivalData && ['items', 'arrivals'].includes(tab)" class="workbench-editor" :data-arrival="arrivalData.arrival.id">
        <div class="workbench-section-heading"><h2>到货 #{{ arrivalData.arrival.id }} · 资料 {{ arrivalData.version ? `v${arrivalData.version}` : '待补' }}</h2>
          <ElButton :icon="Close" circle aria-label="收起到货资料" :disabled="locked" @click="closeArrival" /></div>
        <p>本次验收已成功登记。上传资料不改变库存。</p>
        <section v-for="version in arrivalData.versions" :key="version.version" class="workbench-document-version"><strong>v{{ version.version }} · {{ version.actorName }} · {{ version.createdAt }}</strong><p>{{ version.reason || '首次上传' }}</p>
          <a v-for="file in version.files" :key="file.id" :href="attachmentUrl(file.id)" target="_blank" rel="noopener noreferrer">{{ file.name }}</a></section>
        <ElForm v-if="cap('receive') && cap('viewAmount')" label-position="top" :disabled="locked">
          <ElFormItem label="清单图片／PDF"><input :key="arrivalData.arrival.id + ':' + fileInputKey" type="file" accept="image/jpeg,image/png,application/pdf,.jpg,.jpeg,.png,.pdf" multiple :disabled="locked" aria-label="本次到货清单文件" @change="chooseArrivalFiles" /></ElFormItem>
          <ElFormItem label="手机拍照"><input type="file" accept="image/*" capture="environment" :disabled="locked" aria-label="拍摄本次到货清单" @change="chooseArrivalFiles" /></ElFormItem>
          <ul><li v-for="(file, index) in arrivalFiles" :key="index">{{ file.name }} · {{ Math.ceil(file.size / 1024) }} KiB <ElButton link :disabled="locked" @click="arrivalFiles.splice(index, 1)">移除</ElButton></li></ul>
          <ElFormItem v-if="arrivalData.version" label="替换本次资料的原因" required><ElInput v-model="arrivalReason" maxlength="1000" /></ElFormItem>
          <ElButton type="primary" :disabled="locked || arrivalConflict || !arrivalFiles.length" :loading="busy" @click="saveArrival">{{ arrivalData.version ? '保存新版本' : '确认上传本次资料' }}</ElButton>
          <ElButton v-if="arrivalConflict" :disabled="locked" @click="reloadArrival().catch(report)">读取最新资料版本</ElButton>
        </ElForm>
      </section>
      <section v-if="tab === 'attachments'" class="workbench-attachments"><div class="workbench-actions"><h2>{{ attachmentKind === 'request' ? '申报附件' : `验收事件 #${attachmentOwner} 附件` }}</h2>
        <ElButton v-if="canUploadAttachment" :icon="Plus" :disabled="locked" @click="openEditor('attachment')">上传附件</ElButton></div>
        <ul><li v-for="file in attachments" :key="file.id"><a :href="attachmentUrl(file.id)" target="_blank" rel="noopener noreferrer">{{ file.name }}</a> · {{ file.createdAt }}
          <ElButton v-if="attachmentKind === 'request' && record.canEditHeader" link type="danger" :disabled="locked" @click="openEditor('remove-attachment', undefined, file)">移除</ElButton></li></ul>
        <p v-if="!attachments.length">暂无附件</p>
      </section>
      <section v-if="tab === 'revisions'" class="workbench-revisions"><ElButton :disabled="locked" @click="original(1)">原提交版 r1</ElButton>
        <section v-for="revision in revisions" :key="revision.id"><h2>r{{ revision.revision }} · {{ revision.actorName }}</h2><p>{{ revision.createdAt }} · {{ revision.reason }}</p>
          <ElButton :disabled="locked" @click="original(revision.revision)">查看此版原单</ElButton><ElButton :disabled="locked" @click="revisionDetail = revision">查看修订前后值</ElButton></section>
      </section>
    </template>

    <template v-if="!loading && issueMode">
      <template v-if="record"><dl class="workbench-summary"><div v-for="[label, value] in issueFields" :key="label"><dt>{{ label }}</dt><dd>{{ value || '—' }}</dd></div></dl>
        <div class="workbench-actions"><ElButton v-if="record.canIssue && cap('issueStock')" type="primary" :disabled="locked" @click="openEditor('issue')">确认实际发放</ElButton>
          <ElButton v-if="record.canReject && cap('issueStock')" type="danger" plain :disabled="locked" @click="openEditor('reject')">驳回申请</ElButton>
          <ElButton v-if="record.canCancel" :disabled="locked" @click="openEditor('cancel')">取消申请</ElButton>
          <ElButton v-if="record.status === 'issued' && record.trackingMode === 'unit'" :disabled="locked" @click="units({ issueId: record.id })">已发放单件／标签</ElButton></div>
      </template>
      <section v-else class="workbench-editor"><h2>选择实际库存批次</h2><ElSelect v-model="selectedBatchKey" filterable remote :remote-method="searchBatches" :disabled="locked" @change="chooseBatch"><ElOption v-for="batch in batches" :key="stockIdentityKey(batch)" :value="stockIdentityKey(batch)" :label="`${batch.name} · ${batch.spec} · ${batch.regionName} · ${batch.warehouse} · ${batch.batch || '无批号'} · ${batch.expiryDate || '无效期'} · 可用${formatScaled(batch.qtyM)}${batch.unit}`" /></ElSelect>
        <p v-if="selectedBatch">{{ selectedBatch.name }} · {{ selectedBatch.location || '位置未设置' }} · 可用 {{ formatScaled(selectedBatch.qtyM) }} {{ selectedBatch.unit }}。申请不预占，实际发放才扣库。</p>
      </section>
      <section v-if="editor" class="workbench-editor"><h2>{{ editorTitle }}</h2><p v-if="editor.mode === 'issue'">请核对实际批次与在库实物，确认后扣账。逐件物资每瓶／件输入一个独立编号。</p>
        <ElForm label-position="top" :disabled="locked" class="workbench-form" @submit.prevent="saveEditor(false)"><ElFormItem v-for="field in editorFields" :key="field.key" :label="field.label" :required="field.required" class="field-wide"><ElInput v-model="editor.data[field.key]" :type="field.type || 'text'" :rows="field.type === 'textarea' ? 4 : undefined" :inputmode="field.decimal ? 'decimal' : undefined" @input="dirty = true" /></ElFormItem>
          <div class="workbench-actions field-wide"><ElButton v-if="editor.mode === 'issue' && record?.trackingMode === 'unit'" :icon="Camera" :disabled="locked || conflict" @click="openIssueScanner">扫描单件码</ElButton><ElButton type="primary" native-type="submit" :disabled="locked || conflict || (editor.mode === 'issue-create' && !selectedBatch)" :loading="busy">{{ editor.mode === 'issue-create' ? '提交领用申请' : '确认办理' }}</ElButton><ElButton v-if="record" :disabled="locked" @click="closeEditor">取消</ElButton></div></ElForm>
      </section>
    </template>
    <section v-if="!loading && !issueMode && !record && editor" class="workbench-editor"><h2>新建申报单</h2><ElForm label-position="top" :disabled="locked" @submit.prevent="saveEditor(false)">
      <ElFormItem label="申报主题" required><ElInput v-model="editor.data.title" maxlength="200" @input="dirty = true" /></ElFormItem>
      <ElFormItem label="说明"><ElInput v-model="editor.data.description" type="textarea" :rows="3" maxlength="5000" @input="dirty = true" /></ElFormItem>
      <ElButton type="primary" native-type="submit" :disabled="locked" :loading="busy">创建草稿并连续填报</ElButton></ElForm></section>
    <p v-if="loading" role="status">正在读取当前任务…</p>
    <MaterialScanner v-model="scannerVisible" @scanned="scanIssueUnit" />
    <ElDialog :model-value="Boolean(eventDetail || revisionDetail)" title="完整记录" width="min(920px, calc(100% - 24px))" :before-close="closeDetails" append-to-body>
      <template v-if="eventDetail"><dl class="workbench-summary"><div v-for="[key, value] in Object.entries(eventDetail)" :key="key"><dt>{{ detailLabels[key] || key }}</dt><dd>{{ typeof value === 'object' ? JSON.stringify(value, null, 2) : value }}</dd></div></dl></template>
      <template v-if="revisionDetail"><p>{{ revisionDetail.reason }}</p><h3>修订前</h3><pre>{{ JSON.stringify(revisionDetail.before, null, 2) }}</pre><h3>修订后</h3><pre>{{ JSON.stringify(revisionDetail.after, null, 2) }}</pre></template>
      <template #footer><ElButton v-if="eventDetail?.type === 'acceptance' && !eventDetail.reversed && cap('reverseReceipt')" type="danger" :disabled="locked" @click="reverseSelectedEvent">整笔冲正此记录</ElButton><ElButton @click="closeDetails">关闭</ElButton></template>
    </ElDialog>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Refresh, Plus, Close, Check, Printer, Download, Camera } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import MaterialScanner from '@/components/labos/MaterialScanner.vue'
import { request, formatScaled } from '@/api/labos-client'
import { getMeta, allRows, queryString, type Meta } from '@/api/materials'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import { materialId, localDate, requiredText, scaledDecimal, workOperation, sendWorkOperation, stockIdentity,
  stockIdentityKey, receiptDraft, receiptDraftChanged, receiptBody, receiptCatalog, issueUnitCodes, materialFile, validateArrivalFiles,
  originalPath, materialReportPath, materialDownload, type MaterialRecord, type WorkOperation } from '@/api/material-workbench'
import type { ColumnOption } from '@/types/component'

const route = useRoute(), router = useRouter(), mode = computed(() => route.path.includes('/acceptance/') ? 'acceptance' : route.path.includes('/issues/') ? 'issues' : 'requests')
const issueMode = computed(() => mode.value === 'issues'), acceptanceMode = computed(() => mode.value === 'acceptance')
const isNew = computed(() => route.path.includes('/new/')), record = ref<MaterialRecord | null>(null), meta = ref<Meta | null>(null)
const loading = ref(false), preparing = ref(false), dirty = ref(false), error = ref(''), message = ref(''), refreshError = ref('')
const conflict = ref(false), latestRead = ref(false), fieldErrors = ref<MaterialRecord[]>([]), pendingOperation = ref<WorkOperation | null>(null)
const busy = computed(() => loading.value || preparing.value || Boolean(pendingOperation.value?.busy))
const uncertain = computed(() => Boolean(pendingOperation.value?.uncertain)), locked = computed(() => busy.value || uncertain.value)
const editor = ref<MaterialRecord | null>(null), tab = ref('items'), arrivalDate = ref(localDate()), defaults = reactive({ regionId: '', warehouse: '' })
const categories = ref<MaterialRecord[]>([]), regions = ref<MaterialRecord[]>([]), catalogs = ref<MaterialRecord[]>([]), drafts = reactive<Record<string, MaterialRecord>>({})
const events = ref<MaterialRecord[]>([]), eventPage = ref(1), eventTotal = ref(0), arrivals = ref<MaterialRecord[]>([]), arrivalPage = ref(1), arrivalTotal = ref(0)
const revisions = ref<MaterialRecord[]>([]), attachments = ref<MaterialRecord[]>([]), attachmentKind = ref<'request' | 'receipt'>('request'), attachmentOwner = ref(0)
const arrivalData = ref<MaterialRecord | null>(null), arrivalFiles = ref<File[]>([]), arrivalReason = ref(''), arrivalConflict = ref(false), fileInputKey = ref(0)
const attachmentFile = ref<File | null>(null), eventDetail = ref<MaterialRecord | null>(null), revisionDetail = ref<MaterialRecord | null>(null)
const scannerVisible = ref(false)
const selectedBatchKey = ref(''), batches = ref<MaterialRecord[]>([]), selectedBatch = computed(() => batches.value.find(row => stockIdentityKey(row) === selectedBatchKey.value))
let alive = true, loadTicket = 0, readTicket = 0, catalogTicket = 0, batchTicket = 0, arrivalTicket = 0
let scannerEditor: MaterialRecord | null = null
let pendingSuccess: ((result: MaterialRecord) => Promise<void> | void) | null = null
const cap = (key: string) => Boolean(meta.value?.capabilities[key])
const receivable = computed(() => record.value?.status === 'submitted' && cap('receive'))
const selectedItems = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0 && drafts[item.id]?.selected))
const eligible = computed(() => (record.value?.items || []).filter((item: MaterialRecord) => item.remainingQtyM > 0))
const someSelected = computed(() => selectedItems.value.length > 0), allSelected = computed(() => eligible.value.length > 0 && selectedItems.value.length === eligible.value.length)
const canUploadAttachment = computed(() => attachmentKind.value === 'receipt' ? cap('receive') && cap('viewAmount') : record.value?.canEditHeader)
const hasDirty = computed(() => dirty.value || Object.values(drafts).some(receiptDraftChanged) || arrivalFiles.value.length > 0 || Boolean(arrivalReason.value.trim()))
useUnsavedChanges({ dirty: hasDirty, busy, uncertain, onBlocked: value => { error.value = value } })
const labels: Record<string, string> = { draft: '草稿', submitted: '已提交', cancelled: '已作废', pending: '待办理', partial: '部分验收', done: '已验收', closed: '差缺结案', acceptance: '合格验收', rejection: '拒收', reversal: '整笔冲正', close: '差缺结案', issued: '已发放', rejected: '已驳回' }
const stateName = (value: string) => labels[value] || value || '—'
const money = (value: unknown) => cap('viewAmount') && Number.isSafeInteger(value) ? formatScaled(value, 100) + ' 元' : '无金额读取权限'
const detailLabels: Record<string, string> = { id: '记录编号', requestId: '申报单', itemId: '物资明细', requestRevision: '申报修订', arrivalId: '到货编号', type: '事件', date: '日期', actorName: '办理人', reason: '原因', rejectedReason: '拒收原因', zeroAmountReason: '零金额原因', differenceReason: '差异说明', manufacturerReason: '厂家未标明原因', batch: '批次', expiryDate: '有效期', snapshot: '原始身份', note: '备注' }
const warehouseName = (code: string) => meta.value?.warehouses.find(row => row.code === code)?.name || code
const requestColumns: ColumnOption[] = [{ prop: 'name', label: '物资名称／规格', minWidth: 210, useSlot: true }, { prop: 'qtyM', label: '申报／进度', minWidth: 180, useSlot: true }, { prop: 'manufacturer', label: '厂家', minWidth: 150, useSlot: true }, { prop: 'regionName', label: '区域', minWidth: 100 }, { prop: 'warehouse', label: '仓库', width: 100 }, { prop: 'authorName', label: '填报人', minWidth: 100 }, { prop: 'purpose', label: '用途', minWidth: 140 }, { prop: 'actions', label: '操作', minWidth: 170, useSlot: true }]
const acceptanceColumns: ColumnOption[] = [{ prop: 'selected', label: '本次', width: 64, useSlot: true }, { prop: 'name', label: '物资名称／规格', minWidth: 200, useSlot: true }, { prop: 'qtyM', label: '申报／剩余', minWidth: 180, useSlot: true }, { prop: 'quantity', label: '本次合格量', minWidth: 110, useSlot: true }, { prop: 'amount', label: '实付总额（元）', minWidth: 130, useSlot: true }, { prop: 'manufacturer', label: '厂家／存放位置', minWidth: 210, useSlot: true }, { prop: 'receiptStatus', label: '状态', width: 100, formatter: row => stateName(row.receiptStatus) }, { prop: 'actions', label: '操作', minWidth: 130, useSlot: true }]
const eventColumns: ColumnOption[] = [{ prop: 'event', label: '事件／版本', minWidth: 220, useSlot: true }, { prop: 'snapshot.name', label: '物资', minWidth: 180 }, { prop: 'quantities', label: '合格／拒收／结案', minWidth: 250, useSlot: true }, { prop: 'amount', label: '实付金额', width: 130, useSlot: true }, { prop: 'reason', label: '厂家／原因', minWidth: 200, useSlot: true }, { prop: 'actions', label: '操作', minWidth: 220, useSlot: true }]
const arrivalColumns: ColumnOption[] = [{ prop: 'id', label: '到货编号', width: 110 }, { prop: 'createdAt', label: '登记时间', minWidth: 180 }, { prop: 'actorName', label: '办理人', width: 130 }, { prop: 'documentVersion', label: '资料', width: 110, useSlot: true }, { prop: 'actions', label: '操作', minWidth: 160, useSlot: true }]
const issueFields = computed(() => { const row = record.value; if (!row) return []; return [['单号', row.no], ['申请人', row.creatorName], ['申请时间', row.createdAt], ['状态', stateName(row.status)], ['物资／规格', row.snapshot?.name + ' · ' + row.snapshot?.spec], ['申请数量', formatScaled(row.qtyM) + ' ' + row.snapshot?.unit], ['区域／仓库', row.snapshot?.regionName + ' / ' + warehouseName(row.warehouse)], ['批次／有效期', (row.batch || '未填') + ' / ' + (row.expiryDate || '未填')], ['位置', row.location], ['用途', row.purpose], ['办理人／时间', (row.processorName || '待办理') + ' / ' + (row.processedAt || '')], ['办理原因', row.reason], ...(cap('viewAmount') ? [['金额', row.status === 'issued' ? money(row.amountCents) : '未记账']] : [])] })
interface Field { key: string; label: string; required?: boolean; wide?: boolean; type?: string; max?: number; decimal?: boolean; disabled?: boolean; options?: { value: string | number; label: string }[] }
const options = (rows: MaterialRecord[]) => rows.map(row => ({ value: row.id, label: row.name }))
const catalogOptions = computed(() => catalogs.value.map(row => ({ value: row.id, label: `${row.name} · ${row.spec} · ${row.unit}` })))
const newCatalogFields = computed<Field[]>(() => [ { key: 'newName', label: '物资名称', required: true }, { key: 'newSpec', label: '规格', required: true }, { key: 'newUnit', label: '基本单位', required: true }, { key: 'newCategoryId', label: '分类', required: true, options: options(categories.value) }, { key: 'newTrackingMode', label: '管理方式', options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '数量管理' }] }, { key: 'newRemark', label: '档案备注' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' } ])
const editorTitle = computed(() => ({ item: editor.value?.item ? '编辑申报物资' : '连续填报物资', header: '标题与说明', catalog: '建档并关联申报', submit: '复核整单', 'cancel-request': '作废申报单', 'delete-request': '删除整单草稿', 'delete-item': '删除明细', close: '差缺结案', reverse: '整笔冲正', attachment: '上传附件', 'remove-attachment': '移除附件', 'issue-create': '申请领用', issue: '实际发放', reject: '驳回申请', cancel: '取消申请' })[editor.value?.mode as string] || '录入')
const editorFields = computed<Field[]>(() => {
  const context = editor.value; if (!context) return []
  const reason = { key: 'reason', label: '操作原因', required: true, wide: true, type: 'textarea' }
  if (context.mode === 'header') return [{ key: 'title', label: '申报主题', required: true, wide: true }, { key: 'description', label: '说明', type: 'textarea', wide: true, max: 5000 }, ...(record.value?.status === 'submitted' ? [reason] : [])]
  if (context.mode === 'item' || context.mode === 'catalog') { const protectedIdentity = Boolean(context.item?.identityLocked || context.item?.hasEvents || context.item?.acceptedQtyM || context.item?.closedQtyM), linked = Boolean(context.data.catalogId)
    return [...(context.mode === 'item' ? [{ key: 'catalogId', label: '已有物资（可不关联）', wide: true, disabled: protectedIdentity, options: catalogOptions.value }] : []),
      { key: 'name', label: '物资名称', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) }, { key: 'spec', label: '规格', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity) },
      { key: 'unit', label: '单位', required: true, disabled: context.mode === 'item' && (linked || protectedIdentity), max: 30 }, { key: 'categoryId', label: '分类', required: true, options: options(categories.value) },
      ...(context.mode === 'catalog' ? [{ key: 'trackingMode', label: '管理方式', required: true, options: [{ value: 'unit', label: '逐件管理' }, { value: 'quantity', label: '按数量管理' }] }, { key: 'remark', label: '档案备注', type: 'textarea' }, { key: 'casNumber', label: 'CAS' }, { key: 'purity', label: '纯度／浓度' }, { key: 'storageConditions', label: '储存条件' }, { key: 'sdsUrl', label: 'SDS链接' }, reason] : [
        { key: 'regionId', label: '归属区域', required: true, disabled: protectedIdentity, options: options(regions.value) }, { key: 'warehouse', label: '仓库', required: true, disabled: protectedIdentity, options: meta.value?.warehouses.map(row => ({ value: row.code, label: row.name })) || [] },
        { key: 'quantity', label: '申报数量', required: true, decimal: true }, { key: 'manufacturer', label: '申报厂家' }, { key: 'purpose', label: '用途', type: 'textarea', wide: true }, ...(record.value?.status === 'submitted' ? [reason] : [])])]
  }
  if (context.mode === 'issue-create') return [{ key: 'quantity', label: '申请数量', required: true, decimal: true }, { key: 'purpose', label: '领用用途', required: true, type: 'textarea' }]
  if (context.mode === 'issue') return record.value?.trackingMode === 'unit' ? [{ key: 'unitCodes', label: '本次实际发放的单件编号（空白或换行分隔）', required: true, type: 'textarea' }] : []
  if (context.mode === 'attachment') return context.attachmentKind === 'receipt' || record.value?.status === 'submitted' ? [reason] : []
  if (context.mode === 'submit' || context.mode === 'delete-item') return []
  return [reason]
})

async function load() {
  const current = ++loadTicket; loading.value = true; error.value = ''; message.value = ''; refreshError.value = ''; record.value = null; editor.value = null; eventDetail.value = null; revisionDetail.value = null; arrivalData.value = null; arrivalFiles.value = []; arrivalReason.value = ''; attachmentFile.value = null; selectedBatchKey.value = ''; scannerVisible.value = false; dirty.value = false; tab.value = 'items'; conflict.value = false
  Object.keys(drafts).forEach(key => delete drafts[key])
  try {
    const [newMeta, categoryData, regionData, catalogData] = await Promise.all([getMeta(), allRows<MaterialRecord>('/api/materials/categories'), allRows<MaterialRecord>('/api/materials/regions'), request<MaterialRecord>('/api/materials/catalog?pageSize=200')])
    if (!alive || current !== loadTicket) return
    meta.value = newMeta; categories.value = categoryData; regions.value = regionData; catalogs.value = catalogData.items
    if (isNew.value) {
      if (issueMode.value) {
        if (!cap('createIssue')) throw new Error('没有领用申请权限。')
        await searchBatches('', true); if (!alive || current !== loadTicket) return
        editor.value = { mode: 'issue-create', data: { quantity: '', purpose: '' } }
      } else editor.value = { mode: 'new-request', data: { title: '', description: '' } }
    } else {
      const id = materialId(route.params.id), data = await request<MaterialRecord>(`/api/materials/${issueMode.value ? 'issues' : 'requests'}/${id}`)
      if (!alive || current !== loadTicket) return
      record.value = issueMode.value ? data.issue : data; syncDrafts()
      prefillAcceptance()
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
async function downloadOriginal() { try { await materialDownload(originalPath(record.value!.id, record.value!.revision, true), `申报原单-${record.value!.id}-r${record.value!.revision}.xlsx`) } catch (caught) { report(caught) } }
async function downloadReport(version: string) {
  if (locked.value || !record.value || !cap('export')) return
  if (version === 'snapshot') { await downloadOriginal(); return }
  if (!['current', 'original'].includes(version) || version === 'original' && !record.value.revision) return
  try { await materialDownload(materialReportPath('requests', { requestId: record.value.id, version }), `申报${version === 'original' ? '原提交' : '当前'}完整报表-${record.value.id}.xlsx`) } catch (caught) { report(caught) }
}
function units(query: Record<string, number>) { router.push({ path: '/materials/tools', query: { mode: 'units', ...query } }) }
function canBuildCatalog(item: MaterialRecord) { return cap('manageCatalog') && item.canEdit && !item.catalogId && !item.identityLocked && !item.hasEvents && !item.acceptedQtyM && !item.closedQtyM }
function report(caught: unknown) { error.value = caught instanceof Error ? caught.message : '操作失败。' }
function closeDetails() { eventDetail.value = null; revisionDetail.value = null }
function reverseSelectedEvent() {
  const source = eventDetail.value, item = record.value?.items.find((row: MaterialRecord) => row.id === source?.itemId)
  if (locked.value || !source || source.type !== 'acceptance' || source.reversed || !cap('reverseReceipt') || !item) return
  eventDetail.value = null; openEditor('reverse', item, source)
}
function confirmDiscard() { return !hasDirty.value || window.confirm('有未保存的输入，确定放弃这些输入？') }
function closeEditor() { if (locked.value || !confirmDiscard()) return; editor.value = null; attachmentFile.value = null; dirty.value = false }
function openEditor(kind: string, item?: MaterialRecord, source?: MaterialRecord) {
  if (locked.value || editor.value && !confirmDiscard()) return
  const row = record.value, data: MaterialRecord = kind === 'header' ? { title: row?.title, description: row?.description, reason: '' }
    : kind === 'item' || kind === 'catalog' ? { catalogId: item?.catalogId || '', code: item?.code || '', name: item?.name || '', spec: item?.spec || '', unit: item?.unit || '', categoryId: item?.categoryId || '', regionId: item?.regionId || defaults.regionId, warehouse: item?.warehouse || defaults.warehouse, quantity: item ? formatScaled(item.qtyM) : '', manufacturer: item?.manufacturer || '', purpose: item?.purpose || '', reason: '', trackingMode: item?.trackingMode || 'unit', remark: '', casNumber: '', purity: '', storageConditions: '', sdsUrl: '' }
    : { reason: '', unitCodes: '' }
  editor.value = { mode: kind, item, source, requestVersion: row?.version, itemVersion: item?.version, data,
    ...(kind === 'attachment' ? { attachmentKind: attachmentKind.value, attachmentOwner: attachmentOwner.value } : {}) }
  attachmentFile.value = null
  error.value = ''; dirty.value = false
}
function editorChanged(key: string) {
  dirty.value = true
  const context = editor.value
  if (!context) return
  if (key === 'catalogId') { const master = catalogs.value.find(row => row.id === context.data.catalogId); if (master) Object.assign(context.data, { code: master.code, name: master.name, spec: master.spec, unit: master.unit, categoryId: master.categoryId }) }
}
async function searchCatalog(q: string) { const current = ++catalogTicket; try { const data = await request<MaterialRecord>('/api/materials/catalog?' + queryString({ q, pageSize: 200 })); if (alive && current === catalogTicket) catalogs.value = data.items } catch (caught) { if (alive && current === catalogTicket) report(caught) } }
async function searchBatches(q: string, fromRoute = false) {
  const current = ++batchTicket, query: MaterialRecord = { q, pageSize: 200 }
  try {
    if (fromRoute && route.query.catalogId !== undefined) {
      query.catalogId = materialId(route.query.catalogId)
      if (route.query.regionId && route.query.warehouse) Object.assign(query, { regionId: materialId(route.query.regionId), warehouse: requiredText(route.query.warehouse, '仓库', 50), batch: String(route.query.batch || ''), expiryDate: String(route.query.expiryDate || '') })
    }
    const data = await request<MaterialRecord>('/api/materials/stock/batches?' + queryString(query))
    if (!alive || current !== batchTicket) return
    batches.value = data.items.filter((row: MaterialRecord) => row.qtyM > 0)
    if (fromRoute) { const match = query.catalogId && query.regionId && query.warehouse ? batches.value.find(row => Object.entries(query).filter(([key]) => !['q', 'pageSize', 'detail'].includes(key)).every(([key, value]) => String(row[key] ?? '') === String(value))) : undefined; selectedBatchKey.value = match ? stockIdentityKey(match) : '' }
  } catch (caught) { if (alive && current === batchTicket) { report(caught); if (fromRoute) throw caught } }
}
function openIssueScanner() { if (locked.value || conflict.value || editor.value?.mode !== 'issue' || record.value?.trackingMode !== 'unit') return; scannerEditor = editor.value; scannerVisible.value = true }
async function scanIssueUnit(code: string) {
  const context = scannerEditor, issue = record.value
  if (locked.value || conflict.value || !context || context !== editor.value || context.mode !== 'issue' || issue?.trackingMode !== 'unit') return
  preparing.value = true
  try {
    const identity = stockIdentityKey(issue), result = await request<MaterialRecord>('/api/materials/scan/resolve', { method: 'POST', body: JSON.stringify({ code }) })
    const currentIssue = record.value
    if (!alive || context !== editor.value || !currentIssue || currentIssue.id !== issue.id || stockIdentityKey(currentIssue) !== identity) return
    if (result.kind !== 'unit' || result.unit?.status !== 'in_stock') throw new Error('请扫描在库的独立单件码，包装码或批次码不能指定实物。')
    if (stockIdentityKey(result.unit) !== identity) throw new Error('该单件的物资、区域、仓库、批次或有效期与本次领用不一致。')
    const codes = String(context.data.unitCodes || '').trim().split(/\s+/).filter(Boolean)
    if (codes.includes(result.unit.code)) throw new Error('该单件已添加，请勿重复扫描。')
    if (codes.length >= Math.min(1000, issue.qtyM / 1000)) throw new Error('已达到本次申请件数，请核对已选单件。')
    context.data.unitCodes = [...codes, result.unit.code].join('\n'); dirty.value = true
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
function chooseBatch() { dirty.value = true }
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
async function saveEditor(continueAdding: boolean) {
  if (locked.value || conflict.value || !editor.value) return
  preparing.value = true
  const context = editor.value, row = record.value, data = context.data, kind = context.mode
  try {
    let path = '', method = 'POST', idempotent = false, body: MaterialRecord = {}, rootPath = row ? `/api/materials/requests/${materialId(row.id)}` : ''
    const tokens = { requestVersion: context.requestVersion, ...(context.item ? { version: context.itemVersion } : {}) }
    if (kind === 'new-request') { path = '/api/materials/requests'; body = { title: requiredText(data.title, '申报主题'), description: data.description } }
    else if (kind === 'header') { path = rootPath; method = 'PATCH'; body = { ...tokens, title: requiredText(data.title, '申报主题'), description: data.description, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '修订原因', 2000) } : {}) } }
    else if (kind === 'item' || kind === 'catalog') {
      body = { ...tokens, catalogId: data.catalogId ? Number(data.catalogId) : null, code: data.code, name: requiredText(data.name, '物资名称'), spec: requiredText(data.spec, '规格'), unit: requiredText(data.unit, '单位', 30), categoryId: Number(materialId(data.categoryId)) }
      if (kind === 'catalog') { path = `${rootPath}/items/${materialId(context.item.id)}/catalog`; idempotent = true; body = { ...body, itemVersion: context.itemVersion, trackingMode: data.trackingMode, remark: data.remark, casNumber: data.casNumber, purity: data.purity, storageConditions: data.storageConditions, sdsUrl: data.sdsUrl, reason: requiredText(data.reason, '建档原因', 1000) } }
      else { scaledDecimal(data.quantity, 3, '申报数量'); Object.assign(body, { regionId: Number(materialId(data.regionId)), warehouse: requiredText(data.warehouse, '仓库', 50), quantity: data.quantity, manufacturer: data.manufacturer, purpose: data.purpose }); if (row?.status === 'submitted') body.reason = requiredText(data.reason, '修订原因', 2000); path = `${rootPath}/items${context.item ? '/' + materialId(context.item.id) : ''}`; method = context.item ? 'PATCH' : 'POST' }
    } else if (kind === 'submit') { path = rootPath + '/submit'; body = tokens }
    else if (kind === 'delete-request' || kind === 'cancel-request') { path = rootPath + (kind === 'cancel-request' ? '/cancel' : ''); method = kind === 'delete-request' ? 'DELETE' : 'POST'; body = { ...tokens, reason: requiredText(data.reason, '操作原因', 1000) } }
    else if (kind === 'delete-item') { path = rootPath + '/items/' + materialId(context.item.id); method = 'DELETE'; body = tokens }
    else if (kind === 'close' || kind === 'reverse') { idempotent = true; path = kind === 'close' ? `${rootPath}/items/${materialId(context.item.id)}/close` : `/api/materials/receipts/${materialId(context.source.id)}/reverse`; body = { ...tokens, reason: requiredText(data.reason, '操作原因', 1000), ...(kind === 'close' ? receiptCatalog(context.item, drafts[context.item.id]) : {}) } }
    else if (kind === 'issue-create') { if (!selectedBatch.value) throw new Error('请选择真实库存批次。'); const quantity = scaledDecimal(data.quantity, 3, '申请数量'); if (quantity > selectedBatch.value.qtyM) throw new Error('数量超过显示的批次余额。'); path = '/api/materials/issues'; idempotent = true; body = { ...stockIdentity(selectedBatch.value), quantity: data.quantity, purpose: requiredText(data.purpose, '领用用途', 1000) } }
    else if (['issue', 'reject', 'cancel'].includes(kind)) { path = `/api/materials/issues/${materialId(row!.id)}/${kind}`; idempotent = true; body = { version: context.requestVersion, ...(kind === 'issue' ? row!.trackingMode === 'unit' ? { unitCodes: issueUnitCodes(data.unitCodes, row!.qtyM) } : {} : { reason: requiredText(data.reason, '办理原因', 1000) }) } }
    else if (kind === 'attachment') { if (!attachmentFile.value) throw new Error('请选择附件。'); body = { ...await materialFile(attachmentFile.value), ...(context.attachmentKind === 'request' ? { requestVersion: context.requestVersion } : {}), ...(context.attachmentKind === 'receipt' || row?.status === 'submitted' ? { reason: requiredText(data.reason, '附件说明／修改原因', 2000) } : {}) }; path = `/api/materials/${context.attachmentKind === 'request' ? 'requests' : 'receipts'}/${materialId(context.attachmentOwner)}/attachments` }
    else if (kind === 'remove-attachment') { path = '/api/materials/attachments/' + materialId(context.source.id); method = 'DELETE'; body = { requestVersion: context.requestVersion, ...(row?.status === 'submitted' ? { reason: requiredText(data.reason, '移除原因', 2000) } : {}) } }
    if (!path) throw new Error('未知操作。')
    const operation = workOperation(path, body, idempotent, method)
    preparing.value = false
    await execute(operation, async result => {
      dirty.value = false; attachmentFile.value = null; editor.value = null
      if (kind === 'new-request') { record.value = result; syncDrafts(); await router.replace({ path: `/materials/requests/${materialId(result.id)}/workbench`, query: { ...route.query, addItem: '1' } }); return }
      if (kind === 'delete-request') { await router.push('/materials/requests'); return }
      if (kind === 'issue-create') { record.value = result.issue; await router.replace(`/materials/issues/${materialId(result.issue.id)}/workbench`); return }
      if (['issue', 'reject', 'cancel'].includes(kind)) { record.value = result.issue; message.value = kind === 'issue' ? '实际发放已成功记账。' : '领用申请已办理，未扣库存。'; return }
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
  const data = await request<MaterialRecord>('/api/materials/stock/batches?' + queryString({ ...identity, pageSize: 200 }))
  if (!alive || orderId !== record.value?.id || current !== row.positionRead || key !== stockIdentityKey({ ...item, ...row, catalogId: item.catalogId || row.catalogId })) throw new Error('批次已变化，请重新读取位置。')
  const batch = data.items.find((entry: MaterialRecord) => stockIdentityKey(entry) === key)
  row.position = { key, location: batch?.location || '', locationVersion: batch?.locationVersion || 0 }
  if (!row.location || !cap('manageLocation')) row.location = row.position.location
  return row.position
}
async function receiveSelected() {
  if (locked.value || conflict.value || !receivable.value || !record.value || !selectedItems.value.length) return
  if (arrivalFiles.value.length || arrivalReason.value.trim()) { error.value = '上次到货仍有待上传资料，请先上传或明确放弃，再开始下一次到货。'; return }
  preparing.value = true; error.value = ''; fieldErrors.value = []
  try {
    const items: MaterialRecord[] = []
    for (const item of selectedItems.value) { try { const body = receiptBody(item, drafts[item.id], catalogs.value), position = await readPosition(item); body.locationVersion = position.locationVersion; if (!body.location || !cap('manageLocation')) body.location = position.location; items.push(body) } catch (caught) { drafts[item.id].expanded = true; fieldErrors.value.push({ itemId: item.id, message: item.name + '：' + (caught instanceof Error ? caught.message : '输入错误') }) } }
    if (fieldErrors.value.length) { error.value = '本次未提交，请处理所列问题。'; return }
    const operation = workOperation(`/api/materials/requests/${materialId(record.value.id)}/receipts/batch`, { version: record.value.version, items }, true)
    preparing.value = false
    await execute(operation, async result => {
      record.value = result.request; for (const body of items) delete drafts[body.itemId]; syncDrafts(); dirty.value = false; arrivalData.value = null
      message.value = `本次到货已成功入账${result.arrivalId ? '，到货 #' + result.arrivalId + ' 的资料可在下方补传' : ''}。`
      if (result.arrivalId && cap('viewAmount')) await openArrival(result.arrivalId)
    })
  } catch (caught) { report(caught) } finally { preparing.value = false }
}
async function readCurrentRequest() { if (!record.value || issueMode.value) return; const id = record.value.id; const data = await request<MaterialRecord>(`/api/materials/requests/${materialId(id)}`); if (alive && record.value?.id === id) { record.value = data; syncDrafts() } }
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
  arrivalData.value = data; arrivalFiles.value = []; arrivalReason.value = ''; arrivalConflict.value = false; fileInputKey.value++
}
function closeArrival() { if (locked.value || (arrivalFiles.value.length || arrivalReason.value) && !window.confirm('放弃本次尚未上传的资料？')) return; arrivalData.value = null; arrivalFiles.value = []; arrivalReason.value = ''; arrivalTicket++ }
function chooseArrivalFiles(event: Event) { if (locked.value) return; const files = [...arrivalFiles.value, ...Array.from((event.target as HTMLInputElement).files || [])]; try { validateArrivalFiles(files); arrivalFiles.value = files } catch (caught) { report(caught) } }
async function reloadArrival() { if (locked.value || !arrivalData.value) return; const id = arrivalData.value.arrival.id, orderId = record.value!.id, current = ++arrivalTicket; const data = await request<MaterialRecord>(`/api/materials/arrivals/${materialId(id)}/documents`); if (alive && current === arrivalTicket && arrivalData.value?.arrival.id === id && data.arrival?.id === id && data.arrival.requestId === orderId) { arrivalData.value = data; arrivalConflict.value = false; refreshError.value = '已读取最新资料版本，待上传文件和原因保留；请核对后再确认。' } }
async function saveArrival() {
  if (locked.value || !arrivalData.value || !cap('receive') || !cap('viewAmount') || arrivalConflict.value) return
  preparing.value = true
  try { validateArrivalFiles(arrivalFiles.value); const id = arrivalData.value.arrival.id, reason = arrivalData.value.version ? requiredText(arrivalReason.value, '替换原因', 1000) : '', files = []; for (const file of arrivalFiles.value) files.push(await materialFile(file)); const operation = workOperation(`/api/materials/arrivals/${materialId(id)}/documents`, { version: arrivalData.value.version, reason, files }, true); preparing.value = false; await execute(operation, result => { if (result.arrival?.id !== id || result.arrival?.requestId !== record.value?.id) throw new Error('返回资料归属不一致，请重新查询。'); arrivalData.value = result; arrivalFiles.value = []; arrivalReason.value = ''; fileInputKey.value++; message.value = `到货 #${id} 资料 v${result.version} 已保存，库存未重复记账。` }); if (conflict.value) { arrivalConflict.value = true; conflict.value = false } }
  catch (caught) { report(caught) } finally { preparing.value = false }
}
const attachmentUrl = (id: unknown) => `/api/materials/attachments/${materialId(id)}/download`
async function openAttachments(kind: 'request' | 'receipt', id: number) { if (locked.value) return; attachmentKind.value = kind; attachmentOwner.value = id; tab.value = 'attachments'; try { await readAttachments() } catch (caught) { report(caught) } }
async function readAttachments() { const kind = attachmentKind.value, id = attachmentOwner.value, current = ++readTicket, data = await request<MaterialRecord>(`/api/materials/${kind === 'request' ? 'requests' : 'receipts'}/${materialId(id)}/attachments`); if (alive && current === readTicket && attachmentKind.value === kind && attachmentOwner.value === id) attachments.value = data.items }
function chooseAttachment(event: Event) { if (locked.value) return; attachmentFile.value = (event.target as HTMLInputElement).files?.[0] || null; dirty.value = true }
function focusError(entry: MaterialRecord) { if (drafts[entry.itemId]) drafts[entry.itemId].expanded = true; requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-receipt-item="${Number(entry.itemId)}"]`)?.scrollIntoView({ block: 'nearest' })) }
watch([() => route.path, () => route.query.itemId, () => route.query.catalogId, () => route.query.regionId, () => route.query.warehouse, () => route.query.batch, () => route.query.expiryDate, () => route.query.eventId, () => route.query.eventItemId], load, { immediate: true })
onBeforeUnmount(() => { alive = false; loadTicket++; readTicket++; catalogTicket++; batchTicket++; arrivalTicket++ })
</script>

<style scoped>
.native-workbench{font-size:14px;letter-spacing:0;min-width:0}.workbench-heading,.workbench-title,.workbench-actions,.workbench-section-heading,.workbench-submitbar{display:flex;align-items:center;gap:12px}.workbench-heading,.workbench-section-heading,.workbench-submitbar{justify-content:space-between;flex-wrap:wrap}.workbench-title{min-width:0}.workbench-title>div{min-width:0}.workbench-title h1{font-size:22px;line-height:1.4;margin:0;overflow-wrap:anywhere}.workbench-title p{margin:4px 0;color:var(--el-text-color-secondary);font-size:13px}.workbench-actions{flex-wrap:wrap}.workbench-actions :deep(.el-button+.el-button){margin-left:0}.workbench-tabs{padding:16px 0;border-bottom:1px solid var(--el-border-color)}.workbench-commandbar{padding:16px 0}.workbench-description{white-space:pre-wrap;overflow-wrap:anywhere;color:var(--el-text-color-secondary)}.workbench-editor,.workbench-receipt-detail,.workbench-attachments,.workbench-revisions{padding:20px 0;border-block:1px solid var(--el-border-color);margin-top:16px}.workbench-editor h2,.workbench-receipt-detail h2,.workbench-attachments h2,.workbench-revisions h2{font-size:18px;line-height:1.4;margin:0 0 16px}.workbench-form{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 16px}.workbench-form .field-wide{grid-column:1/-1}.workbench-form :deep(.el-select){width:100%}.workbench-form :deep(.el-form-item){min-width:0}.workbench-date{display:flex;align-items:center;gap:8px;font-size:13px}.workbench-date :deep(.el-input){width:160px}.workbench-submitbar{padding:16px 0;border-top:1px solid var(--el-border-color)}.workbench-notice{margin-top:12px}.workbench-summary{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px;padding:16px 0}.workbench-summary>div{min-width:0}.workbench-summary dt{font-size:13px;color:var(--el-text-color-secondary)}.workbench-summary dd{margin:4px 0 0;white-space:pre-wrap;overflow-wrap:anywhere}.workbench-document-version{padding:12px 0;border-bottom:1px solid var(--el-border-color)}.workbench-document-version a{display:block;overflow-wrap:anywhere;color:var(--el-color-primary)}.workbench-revisions>section{padding:16px 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px}input[type=file]{max-width:100%}.native-workbench :deep(.el-alert){margin:12px 0}.native-workbench :deep(.el-table .el-input){margin:4px 0}.native-workbench :deep(.el-table .el-input input){min-width:0}.native-workbench :deep(.el-table .cell){overflow-wrap:anywhere}
.workbench-defaults{padding:0 0 16px;align-items:flex-end}.workbench-defaults>label{display:grid;gap:6px;flex:0 1 240px;min-width:0;max-width:100%;font-size:13px}.workbench-defaults :deep(.el-select){width:100%}
@media(max-width:1000px){.workbench-form,.workbench-summary{grid-template-columns:repeat(2,minmax(0,1fr))}}
@media(max-width:767px){.workbench-heading{align-items:flex-start}.workbench-form,.workbench-summary{grid-template-columns:minmax(0,1fr)}.workbench-title h1{font-size:22px}.workbench-actions{gap:8px}.workbench-submitbar>.el-button{width:100%;min-height:44px}.native-workbench :deep(.el-input__inner),.native-workbench :deep(.el-textarea__inner){font-size:16px}.workbench-date{flex-wrap:wrap}.workbench-date :deep(.el-input){width:100%}.workbench-date{width:100%}}
</style>
