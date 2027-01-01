<template>
  <section class="labos-workspace records-workspace" :class="{ 'wz-multi-card': module === 'assets' && !selected && !editorOpen }" :aria-busy="loading || busy" :data-record-module="module">
    <ElAlert v-if="error" :title="error" type="error" :closable="false" show-icon />
    <ElAlert v-if="notice" :title="notice" type="success" :closable="false" show-icon />
    <ElAlert v-if="uncertain" title="本次操作结果待确认。输入与所选文件已保留，请先核对记录，勿重复提交。" type="warning" :closable="false" show-icon>
      <ElButton :icon="Refresh" :loading="checking" @click="checkLatest">核对最新记录</ElButton>
      <ul v-if="latest.length" class="records-latest"><li v-for="row in latest" :key="row.id">#{{ row.id }} {{ row.title }} · {{ row.code || '未编号' }} · {{ row.updated_at }} · v{{ row.version }}</li></ul>
    </ElAlert>

    <template v-if="validModule">
    <template v-if="editorOpen">
      <div class="labos-detail-toolbar">
        <ElButton :icon="ArrowLeft" :disabled="busy || uncertain" @click="closeEditor">返回{{ selected ? '详情' : '列表' }}</ElButton>
        <h2>{{ editing ? '编辑' : '新建' }}{{ config.title }}</h2>
      </div>
      <ElForm class="records-editor" label-position="top" :disabled="busy || uncertain" @submit.prevent="save">
        <div class="records-form-grid">
          <ElFormItem label="名称" required class="records-wide"><ElInput v-model="editForm.title" name="title" required /></ElFormItem>
          <ElFormItem label="编号"><ElInput v-model="editForm.code" name="code" /></ElFormItem>
          <ElFormItem :label="config.category"><ElInput v-model="editForm.category" name="category" /></ElFormItem>
          <ElFormItem label="状态"><ElInput v-model="editForm.status" name="status" /></ElFormItem>
          <ElFormItem label="负责人"><ElInput v-model="editForm.owner" name="owner" /></ElFormItem>
          <ElFormItem label="日期 / 有效期"><ElInput v-model="editForm.due_date" name="due_date" type="date" /></ElFormItem>
          <ElFormItem v-if="module === 'finance' || module === 'assets'" :label="module === 'assets' ? '原值（元）' : '金额（元）'"><ElInput v-model="editForm.amount" name="amount" type="number" step="any" /></ElFormItem>
          <ElFormItem v-if="module === 'assets'" label="数量"><ElInput v-model="editForm.quantity" name="quantity" type="number" step="any" /></ElFormItem>
          <template v-if="module === 'assets'">
            <ElFormItem label="维护周期（天）"><ElInput v-model="editForm.maintenance_cycle_days" name="maintenance_cycle_days" type="number" min="1" placeholder="如 90" /></ElFormItem>
            <ElFormItem label="提前预警（天）"><ElInput v-model="editForm.maintenance_warn_days" name="maintenance_warn_days" type="number" min="1" placeholder="默认 15" /></ElFormItem>
            <ElFormItem label="上次维护日期"><ElInput v-model="editForm.last_maintenance_on" name="last_maintenance_on" type="date" /></ElFormItem>
            <ElFormItem label="下次维护日期"><ElInput v-model="editForm.next_maintenance_on" name="next_maintenance_on" type="date" /></ElFormItem>
            <ElFormItem label="绑定 LabFlow 仪器编号"><ElInput v-model="editForm.labflow_instrument_code" name="labflow_instrument_code" placeholder="如 INS-001" /></ElFormItem>
          </template>
          <ElFormItem v-for="field in config.fields" :key="field.key" :label="field.label" :class="{ 'records-wide': field.type === 'textarea' }">
            <ElSelect v-if="field.type === 'select'" v-model="editForm.data[field.key]" :name="'data_' + field.key" clearable>
              <ElOption v-for="option in fieldOptions(field)" :key="option[0]" :label="option[1]" :value="option[0]" />
            </ElSelect>
            <ElInput v-else v-model="editForm.data[field.key]" :name="'data_' + field.key" :type="field.type || 'text'" :readonly="field.key === 'calibration_due' && (editing?.calibration?.source === 'history' || editing?.calibration?.status === 'hidden')" :rows="3" :step="field.type === 'number' ? 'any' : undefined" />
          </ElFormItem>
        </div>
        <p v-if="formError" class="labos-search-error" role="alert">{{ formError }}</p>
        <div class="records-form-actions">
          <ElButton type="primary" :icon="Check" native-type="submit" :loading="busy" :disabled="uncertain">保存</ElButton>
          <ElButton :disabled="busy || uncertain" @click="closeEditor">取消</ElButton>
          <ElButton v-if="conflict" :icon="Refresh" :disabled="busy || uncertain" @click="reloadEditing">放弃输入并重新加载</ElButton>
        </div>
      </ElForm>
    </template>

    <template v-else-if="selected">
      <div class="labos-detail-toolbar">
        <ElButton :icon="ArrowLeft" :disabled="busy || uncertain" @click="back">返回列表</ElButton>
        <div class="records-actions">
          <ElButton v-if="allowed(selected, 'write')" :icon="Edit" :disabled="busy || uncertain" @click="openEditor(selected)">编辑</ElButton>
          <LabosRowMenu v-if="module === 'assets'" :disabled="busy || uncertain">
            <ElDropdownItem :icon="Printer" :disabled="loading" @click="printSelected">打印设备档案</ElDropdownItem>
            <ElDropdownItem v-if="allowed(selected, 'delete')" :icon="Delete" class="labos-danger-action" @click="remove(selected!)">移入回收站</ElDropdownItem>
          </LabosRowMenu>
          <template v-else>
            <ElButton :icon="Printer" :disabled="busy" @click="printSelected">打印</ElButton>
            <ElButton v-if="allowed(selected, 'delete')" type="danger" plain :icon="Delete" :disabled="busy || uncertain" @click="remove(selected)">删除</ElButton>
          </template>
        </div>
      </div>
      <div class="labos-detail-title">
        <h2>{{ selected.title }}</h2>
        <span>{{ (module === 'assets' ? assetNumber(selected) : selected.code) || '未设置编号' }}</span>
        <ElTag type="info">{{ selected.status || '未设置状态' }}</ElTag>
        <ElTag v-if="module === 'assets' && selected.labflow_instrument_code" type="primary">LabFlow 关联编号：{{ selected.labflow_instrument_code }}</ElTag>
      </div>
      <template v-if="module === 'assets'">
        <div class="records-card">
          <div class="records-card-head">
            <div class="records-calibration-summary" style="border-block:none;padding:0">
              <span>校准到期</span><strong>{{ calibrationText(selected) }}</strong>
              <span class="records-sep">｜</span>
              <span>下次维护</span><strong>{{ selected.next_maintenance_on || '未设置周期' }}</strong>
              <ElTag v-if="selected.maintenance_state === 'overdue'" type="danger" size="small">维护已超期</ElTag>
              <ElTag v-else-if="selected.maintenance_state === 'due_soon'" type="warning" size="small">临近维护</ElTag>
              <ElTag v-else-if="selected.maintenance_state === 'normal'" type="success" size="small">维护正常</ElTag>
            </div>
            <div v-if="allowed(selected, 'write')" class="records-inline-cycle">
              <span class="records-muted">自定义维护周期：</span>
              <ElInput v-model="inlineCycleDays" type="number" min="1" size="small" style="width:76px" placeholder="90" />
              <span class="records-muted">天（提前</span>
              <ElInput v-model="inlineWarnDays" type="number" min="1" size="small" style="width:68px" placeholder="15" />
              <span class="records-muted">天预警）</span>
              <ElButton size="small" :loading="cycleSaving" @click="saveInlineCycle">保存周期</ElButton>
              <ElButton size="small" link type="primary" @click="openCycleDialog(selected)">高级设置</ElButton>
            </div>
          </div>

          <div class="wz-tabs" role="tablist">
            <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'labflow' }" @click="switchAssetTab('labflow')">LabFlow 仪器使用情况</button>
            <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'maintenance' }" @click="switchAssetTab('maintenance')">维护履历</button>
            <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'repair' }" @click="switchAssetTab('repair')">维修履历</button>
            <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'calibration' }" @click="switchAssetTab('calibration')">校准履历</button>
          </div>

          <div v-if="assetDetailTab === 'labflow'" class="records-usage-panel" style="padding-top:4px">
            <div class="records-usage-controls">
              <ElRadioGroup v-model="usageQuery.granularity" size="small" @change="loadLabflowUsage">
                <ElRadioButton label="按日统计" value="day" />
                <ElRadioButton label="按周统计" value="week" />
                <ElRadioButton label="按月统计" value="month" />
              </ElRadioGroup>
              <span class="records-muted">日期范围：</span>
              <ElInput v-model="usageQuery.from" type="date" size="small" style="width:140px" aria-label="开始日期" />
              <span>至</span>
              <ElInput v-model="usageQuery.to" type="date" size="small" style="width:140px" aria-label="结束日期" />
              <ElButton size="small" type="primary" plain :loading="usageLoading" @click="loadLabflowUsage">筛选</ElButton>
              <span class="records-muted" style="margin-left:auto">数据实时来自 LabFlow 工作记录</span>
            </div>
            <p v-if="usageError" class="labos-search-error">{{ usageError }}</p>
            <p v-else-if="usageData?.message" class="records-muted">{{ usageData.message }}</p>
            <template v-else-if="usageData">
              <div class="records-usage-kpis wz-kpi-4">
                <div><span>区间检测总次数</span><strong>{{ usageData.summary?.total_records ?? 0 }} 次</strong></div>
                <div><span>区间检测样品 / 工作量</span><strong>{{ usageData.summary?.total_quantity ?? 0 }}</strong></div>
                <div><span>活跃检测天数</span><strong>{{ usageData.summary?.active_days ?? 0 }} 天</strong></div>
                <div><span>主要检测方法</span><strong class="wz-kpi-method">{{ usageData.methods?.[0]?.method_name || '—' }}</strong></div>
              </div>
              <div v-if="usageData.series?.length" class="wz-two-col">
                <div>
                  <div class="wz-chart-title">{{ usageQuery.granularity === 'day' ? '按日检测量趋势' : usageQuery.granularity === 'week' ? '按周检测量趋势' : '按月检测量趋势' }}</div>
                  <div class="wz-chart-box">
                    <div v-for="pt in usageData.series" :key="pt.period" class="wz-bar-col">
                      <span class="wz-bar-val">{{ pt.total_quantity }}</span>
                      <div class="wz-bar-fill" :style="{ height: barHeight(pt.total_quantity) }"></div>
                      <span class="wz-bar-lbl">{{ pt.period.slice(-5) }}</span>
                    </div>
                  </div>
                </div>
                <ElTable :data="usageData.series" size="small" border max-height="220">
                  <ElTableColumn prop="period" label="时段" min-width="110" />
                  <ElTableColumn prop="record_count" label="记录条数" width="90" align="right" />
                  <ElTableColumn prop="total_quantity" label="检测量" width="90" align="right" />
                </ElTable>
              </div>
              <p v-else class="records-muted">所选时间范围内暂无 LabFlow 检测记录。</p>
            </template>
          </div>

          <AssetServiceTimeline v-else :key="`${selected.id}-${assetDetailTab}`" :asset="selected" :locked="busy || uncertain" :forced-kind="assetDetailTab" @updated="selected = $event" />
        </div>
      </template>
      <details v-if="module === 'assets'" class="records-fold">
        <summary>设备基本资料</summary>
        <dl class="labos-fields"><div v-for="field in detailFields" :key="field[0]" :class="{ 'labos-field-wide': field[1].length > 60 || field[1].includes('\n') }"><dt>{{ field[0] }}</dt><dd>{{ field[1] || '—' }}</dd></div></dl>
      </details>

      <section v-if="module === 'templates' && templateFields.length" class="records-section">
        <h3>在线填写模板</h3>
        <div class="records-form-grid"><ElFormItem v-for="(field, index) in templateFields" :key="index" :label="field" label-position="top"><ElInput v-model="filled[index]" :aria-label="field" :disabled="busy || uncertain" /></ElFormItem></div>
        <ElButton :icon="Printer" @click="printSelected">打印填写内容</ElButton>
      </section>

      <details v-if="module === 'assets'" class="records-fold">
        <summary>阶段历史</summary>
        <p v-if="historyError" class="labos-error" role="alert">{{ historyError }}</p>
        <div class="labos-table"><ArtTable :data="assetEvents" :columns="eventColumns" :show-pagination="false" row-key="id" column-settings-key="asset-lifecycle" /></div>
      </details>
      <component :is="module === 'assets' ? 'details' : 'section'" :class="module === 'assets' ? 'records-fold' : 'records-section'">
        <summary v-if="module === 'assets'">设备档案附件（未关联履历）</summary>
        <div class="records-section-head"><h3 v-if="module !== 'assets'">附件</h3><ElButton :icon="Refresh" :loading="filesLoading" @click="loadFiles">刷新附件</ElButton></div>
        <p v-if="fileError" role="alert" class="labos-search-error">{{ fileError }}</p>
        <p v-if="fileNotice" role="status">{{ fileNotice }}</p>
        <p v-if="filesLoading" role="status">正在读取附件…</p>
        <ul v-else-if="files.length" class="records-files"><li v-for="file in files" :key="file.id"><div><strong>{{ file.original_name }}</strong><small>{{ file.created_at }} · {{ (file.size / 1024).toFixed(1) }} KB</small></div><ElButton tag="a" :href="fileHref(file.id)" :icon="Download">下载</ElButton></li></ul>
        <ElEmpty v-else-if="!fileError" description="暂无附件" :image-size="64" />
        <div v-if="allowed(selected, 'write')" class="records-upload">
          <LabosFilePicker label="选择附件" :file-name="pickedFile?.name" :disabled="busy || uncertain" @change="chooseFile" />
          <ElButton :icon="Upload" :disabled="!pickedFile || busy || uncertain" :loading="busy" @click="upload">上传附件</ElButton>
        </div>
      </component>
      <details v-if="module !== 'assets'" class="records-fold">
        <summary>模板档案信息</summary>
        <dl class="labos-fields"><div v-for="field in detailFields" :key="field[0]" :class="{ 'labos-field-wide': field[1].length > 60 || field[1].includes('\n') }"><dt>{{ field[0] }}</dt><dd>{{ field[1] || '—' }}</dd></div></dl>
      </details>
    </template>

    <template v-else>
      <div v-if="module === 'assets' && maintenanceAlerts" class="wz-alert-banner" :class="{ 'wz-alert-ok': maintenanceAlerts.overdue === 0 && maintenanceAlerts.due_soon === 0 }">
        <div>
          <template v-if="maintenanceAlerts.overdue > 0 || maintenanceAlerts.due_soon > 0">
            <strong>临近维护周期提醒：</strong>
            当前有 <strong>{{ maintenanceAlerts.overdue }} 台设备已逾期</strong>、<strong>{{ maintenanceAlerts.due_soon }} 台设备临近维护周期</strong>
            <span v-if="maintenanceAlerts.items.length">（{{ maintenanceAlerts.items.slice(0, 3).map(i => i.title).join('、') }}）</span>
          </template>
          <template v-else>
            <strong>维护周期状态：</strong>当前所有设备均在维护周期内，可在下方选择设备自定义维护周期或查看履历。
          </template>
        </div>
        <div class="records-alert-bar" style="margin-top:0">
          <ElButton size="small" :type="maintFilter ? 'primary' : undefined" :plain="maintFilter" @click="maintFilter = true">仅看临近/逾期设备</ElButton>
          <ElButton size="small" :type="!maintFilter ? 'primary' : undefined" :plain="!maintFilter" @click="maintFilter = false">显示全部设备</ElButton>
        </div>
      </div>
      <div :class="{ 'records-card': module === 'assets' }">
      <ElForm class="records-search" label-position="top" @submit.prevent="search">
        <ElFormItem :label="module === 'assets' ? '搜索设备' : '搜索记录'" class="records-search-keyword"><ElInput v-model="filters.q" :placeholder="module === 'assets' ? '搜索设备名称、编号、责任人' : '搜索名称、编号、负责人、类别'" clearable /></ElFormItem>
        <template v-if="module !== 'assets'">
          <ElFormItem label="开始日期" class="records-inline-date"><ElInput v-model="filters.from" type="date" /></ElFormItem>
          <ElFormItem label="结束日期" class="records-inline-date"><ElInput v-model="filters.to" type="date" /></ElFormItem>
        </template>
        <div class="records-search-actions">
          <ElButton :icon="Search" type="primary" plain native-type="submit" :loading="loading">查询</ElButton>
          <ElButton :icon="RefreshLeft" :disabled="loading" @click="reset">重置</ElButton>
          <ElButton v-if="module === 'assets'" :type="dateFiltersOpen || filters.from || filters.to ? 'primary' : undefined" :plain="dateFiltersOpen || Boolean(filters.from || filters.to)" @click="dateFiltersOpen = !dateFiltersOpen">建档日期{{ filters.from || filters.to ? ' · 已选' : '' }}</ElButton>
        </div>
        <div v-if="module === 'assets' && dateFiltersOpen" class="records-date-range">
          <ElFormItem label="开始日期" class="records-inline-date"><ElInput v-model="filters.from" type="date" /></ElFormItem>
          <ElFormItem label="结束日期" class="records-inline-date"><ElInput v-model="filters.to" type="date" /></ElFormItem>
        </div>
      </ElForm>
      <div class="records-toolbar">
        <ElSelect :model-value="section" aria-label="记录分区" class="records-section-select" @update:model-value="changeSection">
          <ElOption label="全部分区" value="all" /><ElOption v-for="entry in config.sections" :key="entry[0]" :label="entry[1] + '（' + sectionCount(entry[0]) + '）'" :value="entry[0]" />
          <ElOption v-if="section !== 'all' && !config.sections.some(entry => entry[0] === section)" :value="section" :label="section" />
        </ElSelect>
        <span role="status">{{ visible.length }} 条记录</span>
        <div class="records-actions">
          <ElButton v-if="canCreate" :icon="Plus" type="primary" :disabled="busy || uncertain" @click="openEditor(undefined, module === 'contracts' ? '合同' : undefined)">{{ module === 'assets' ? '新增设备' : '新建' + (config.title === '委托单位与合同' ? '合同' : config.title) }}</ElButton>
          <ElButton v-if="module === 'contracts' && canCreate" :icon="Plus" :disabled="busy || uncertain" @click="openEditor(undefined, '委托单位')">新建委托单位</ElButton>
          <LabosRowMenu v-if="module === 'assets' && ((canCreate && can('templates.read')) || can('export.read'))" :disabled="loading || busy || uncertain">
            <ElDropdownItem v-if="canCreate && can('templates.read')" :icon="DocumentCopy" @click="openAssetImport">从电子模板导入</ElDropdownItem>
            <ElDropdownItem v-if="can('export.read')" :icon="Download" @click="exportCsv">导出清单</ElDropdownItem>
          </LabosRowMenu>
          <ElButton v-else-if="can('export.read')" :icon="Download" :disabled="loading || busy" @click="exportCsv">导出清单</ElButton>
          <ElButton :icon="Refresh" circle title="刷新记录" aria-label="刷新记录" :loading="loading" :disabled="busy || uncertain" @click="load" />
        </div>
      </div>
      <div v-if="module === 'assets' && canCalibration" class="records-summary" role="group" aria-label="校准到期筛选">
        <ElButton v-for="[key, label] in dueOptions" :key="key" plain :type="dueFilter === key ? 'primary' : undefined" :aria-pressed="dueFilter === key" @click="navigate({ due: key === 'all' ? undefined : key, page: '1' })">{{ label }} {{ dueCounts[key] || 0 }}</ElButton>
      </div>
      <p v-if="appliedSummary" class="labos-active-filters">{{ appliedSummary }}</p>
      <p v-if="!can(module + '.read')" role="alert">当前账号没有本模块读取权限。</p>
      <div v-else class="labos-table labos-record-table"><ArtTable :data="pageRows" :columns="columns" :loading="loading" :pagination="pagination" :pagination-options="paginationOptions" row-key="id" :column-settings-key="`records-${module}`" :empty-text="appliedSummary || section !== 'all' || dueFilter !== 'all' ? '没有匹配的记录' : '暂无记录'" @pagination:current-change="changePage" @pagination:size-change="changeSize">
        <template #title="{ row }"><ElButton link type="primary" class="labos-name" @click="open(row)">{{ row.title }}</ElButton></template>
        <template #section="{ row }">{{ displaySection(row) }}</template>
        <template #client="{ row }">{{ row.data.client_name || (row.category === '委托单位' ? row.title : '—') }}</template>
        <template #roles="{ row }">{{ row.data.access_roles || 'ADMIN' }}</template>
        <template #status="{ row }"><ElTag type="info">{{ row.status || '—' }}</ElTag></template>
        <template #calibration="{ row }"><span :class="{ 'records-overdue': row.calibration?.status === 'overdue' }">{{ calibrationText(row) }}</span></template>
        <template #maintenance="{ row }">
          <span v-if="row.next_maintenance_on" :class="{ 'records-overdue': row.maintenance_state === 'overdue' }">
            {{ row.next_maintenance_on }}
            <ElTag v-if="row.maintenance_state === 'overdue'" type="danger" size="small">超期</ElTag>
            <ElTag v-else-if="row.maintenance_state === 'due_soon'" type="warning" size="small">临近</ElTag>
          </span>
          <span v-else class="records-muted">—</span>
        </template>
        <template #amount="{ row }">{{ money(row.amount) }}</template>
        <template #current="{ row }"><ElTag v-if="row.data.is_current === '是'" type="success">当前显示</ElTag><span v-else>{{ row.data.is_current || '—' }}</span></template>
        <template #actions="{ row }"><div class="records-row-actions"><ElButton v-if="module === 'assets'" link type="primary" @click="selectPreviewAsset(row)">查看履历</ElButton><ElButton v-else :icon="View" circle title="查看记录" aria-label="查看记录" @click="open(row)" /><ElButton v-if="allowed(row, 'write')" :icon="Edit" circle title="编辑记录" aria-label="编辑记录" :disabled="busy || uncertain" @click="openEditor(row)" /><template v-if="allowed(row, 'delete')"><LabosRowMenu v-if="module === 'assets'" :disabled="busy || uncertain"><ElDropdownItem :icon="Delete" class="labos-danger-action" @click="remove(row)">移入回收站</ElDropdownItem></LabosRowMenu><ElButton v-else :icon="Delete" circle type="danger" plain title="删除记录" aria-label="删除记录" :disabled="busy || uncertain" @click="remove(row)" /></template></div></template>
      </ArtTable></div>
      </div>
      <div v-if="module === 'assets' && previewAsset" class="records-card" style="margin-top:14px">
        <div class="records-card-head">
          <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
            <h3 style="margin:0;font-size:16px">{{ previewAsset.title }}（{{ assetNumber(previewAsset) || '未编号' }}）</h3>
            <ElTag v-if="previewAsset.labflow_instrument_code" type="primary">LabFlow 关联编号：{{ previewAsset.labflow_instrument_code }}</ElTag>
            <ElTag v-else type="info">未绑定 LabFlow 仪器</ElTag>
            <ElButton size="small" link type="primary" @click="open(previewAsset)">完整档案 / 附件</ElButton>
          </div>
          <div v-if="allowed(previewAsset, 'write')" class="records-inline-cycle">
            <span class="records-muted">自定义维护周期：</span>
            <ElInput v-model="inlineCycleDays" type="number" min="1" size="small" style="width:76px" placeholder="90" />
            <span class="records-muted">天（提前</span>
            <ElInput v-model="inlineWarnDays" type="number" min="1" size="small" style="width:68px" placeholder="15" />
            <span class="records-muted">天预警）</span>
            <ElButton size="small" :loading="cycleSaving" @click="saveInlineCycle">保存周期</ElButton>
            <ElButton size="small" link type="primary" @click="openCycleDialog(previewAsset)">高级设置</ElButton>
          </div>
        </div>
        <div class="wz-tabs" role="tablist">
          <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'labflow' }" @click="switchAssetTab('labflow')">LabFlow 仪器使用情况</button>
          <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'maintenance' }" @click="switchAssetTab('maintenance')">维护履历</button>
          <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'repair' }" @click="switchAssetTab('repair')">维修履历</button>
          <button type="button" class="wz-tab" :class="{ active: assetDetailTab === 'calibration' }" @click="switchAssetTab('calibration')">校准履历</button>
        </div>
        <div v-if="assetDetailTab === 'labflow'" class="records-usage-panel" style="padding-top:4px">
          <div class="records-usage-controls">
            <ElRadioGroup v-model="usageQuery.granularity" size="small" @change="loadLabflowUsage">
              <ElRadioButton label="按日统计" value="day" />
              <ElRadioButton label="按周统计" value="week" />
              <ElRadioButton label="按月统计" value="month" />
            </ElRadioGroup>
            <span class="records-muted">日期范围：</span>
            <ElInput v-model="usageQuery.from" type="date" size="small" style="width:140px" aria-label="开始日期" />
            <span>至</span>
            <ElInput v-model="usageQuery.to" type="date" size="small" style="width:140px" aria-label="结束日期" />
            <ElButton size="small" type="primary" plain :loading="usageLoading" @click="loadLabflowUsage">筛选</ElButton>
            <span class="records-muted" style="margin-left:auto">数据实时来自 LabFlow 工作记录</span>
          </div>
          <p v-if="usageError" class="labos-search-error">{{ usageError }}</p>
          <p v-else-if="usageData?.message" class="records-muted">{{ usageData.message }}</p>
          <template v-else-if="usageData">
            <div class="records-usage-kpis wz-kpi-4">
              <div><span>区间检测总次数</span><strong>{{ usageData.summary?.total_records ?? 0 }} 次</strong></div>
              <div><span>区间检测样品 / 工作量</span><strong>{{ usageData.summary?.total_quantity ?? 0 }}</strong></div>
              <div><span>活跃检测天数</span><strong>{{ usageData.summary?.active_days ?? 0 }} 天</strong></div>
              <div><span>主要检测方法</span><strong class="wz-kpi-method">{{ usageData.methods?.[0]?.method_name || '—' }}</strong></div>
            </div>
            <div v-if="usageData.series?.length" class="wz-two-col">
              <div>
                <div class="wz-chart-title">{{ usageQuery.granularity === 'day' ? '按日检测量趋势' : usageQuery.granularity === 'week' ? '按周检测量趋势' : '按月检测量趋势' }}</div>
                <div class="wz-chart-box">
                  <div v-for="pt in usageData.series" :key="pt.period" class="wz-bar-col">
                    <span class="wz-bar-val">{{ pt.total_quantity }}</span>
                    <div class="wz-bar-fill" :style="{ height: barHeight(pt.total_quantity) }"></div>
                    <span class="wz-bar-lbl">{{ pt.period.slice(-5) }}</span>
                  </div>
                </div>
              </div>
              <ElTable :data="usageData.series" size="small" border max-height="220">
                <ElTableColumn prop="period" label="时段" min-width="110" />
                <ElTableColumn prop="record_count" label="记录条数" width="90" align="right" />
                <ElTableColumn prop="total_quantity" label="检测量" width="90" align="right" />
              </ElTable>
            </div>
            <p v-else class="records-muted">所选时间范围内暂无 LabFlow 检测记录。</p>
          </template>
        </div>
        <AssetServiceTimeline v-else :key="`${previewAsset.id}-${assetDetailTab}`" :asset="previewAsset" :locked="busy || uncertain" :forced-kind="assetDetailTab" @updated="onPreviewAssetUpdated" />
      </div>
    </template>

    <ElDialog v-model="importOpen" title="从电子模板导入设备档案" width="min(560px, calc(100vw - 24px))" :close-on-click-modal="false" :close-on-press-escape="!busy && !uncertain" :show-close="!busy && !uncertain" :before-close="closeImport">
      <ElForm label-position="top" @submit.prevent="importAsset"><ElFormItem label="电子模板记录编号（ID）"><ElInput v-model="templateId" inputmode="numeric" :disabled="busy || uncertain" /></ElFormItem><p v-if="importError" role="alert" class="labos-search-error">{{ importError }}</p><ElButton type="primary" :icon="DocumentCopy" native-type="submit" :loading="busy" :disabled="uncertain">导入设备档案</ElButton></ElForm>
      <div v-if="uncertain"><ElButton :icon="Refresh" :loading="checking" @click="checkLatest">核对最新记录</ElButton><ul v-if="latest.length" class="records-latest"><li v-for="row in latest" :key="row.id">#{{ row.id }} {{ row.title }} · {{ row.updated_at }} · v{{ row.version }}</li></ul></div>
    </ElDialog>
    <ElDialog v-model="cycleDialogOpen" title="设置设备维护周期与关联仪器" width="min(520px, calc(100vw - 24px))" append-to-body>
      <ElForm label-position="top" @submit.prevent="saveCycleDialog">
        <div class="records-form-grid">
          <ElFormItem label="维护周期（天）"><ElInput v-model="cycleForm.maintenance_cycle_days" type="number" min="1" placeholder="如 90" /></ElFormItem>
          <ElFormItem label="提前预警（天）"><ElInput v-model="cycleForm.maintenance_warn_days" type="number" min="1" placeholder="默认 15" /></ElFormItem>
          <ElFormItem label="上次维护日期"><ElInput v-model="cycleForm.last_maintenance_on" type="date" /></ElFormItem>
          <ElFormItem label="下次维护日期"><ElInput v-model="cycleForm.next_maintenance_on" type="date" /></ElFormItem>
          <ElFormItem label="绑定 LabFlow 仪器编号" class="records-wide"><ElInput v-model="cycleForm.labflow_instrument_code" placeholder="如 INS-001" /></ElFormItem>
        </div>
        <div class="records-form-actions">
          <ElButton type="primary" native-type="submit" :loading="cycleSaving">保存设置</ElButton>
          <ElButton @click="cycleDialogOpen = false">取消</ElButton>
        </div>
      </ElForm>
    </ElDialog>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { ArrowLeft, Check, Delete, DocumentCopy, Download, Edit, Plus, Printer, Refresh, RefreshLeft, Search, Upload, View } from '@element-plus/icons-vue'
import ArtTable from '@/components/core/tables/art-table/index.vue'
import { useUserStore } from '@/store/modules/user'
import { useUnsavedChanges } from '@/composables/useUnsavedChanges'
import LabosFilePicker from '@/components/labos/LabosFilePicker.vue'
import LabosRowMenu from '@/components/labos/LabosRowMenu.vue'
import AssetServiceTimeline from './AssetServiceTimeline.vue'
import { LabosError, request } from '@/api/labos-client'
import {
  assetNumber, calibrationText, downloadBlob, fileContent, getAssetLabflowUsage, getMaintenanceAlerts, getRecord,
  listRecords, recordAllowed, recordConfigs, recordCsv, recordFiles, recordId, recordModule, saveRecord,
  sectionOf, sectionValue, updateMaintenanceCycle, uploadRecordFile,
  type LabflowUsageResponse, type LabRecord, type MaintenanceAlertsResponse, type RecordField, type RecordFile
} from '@/api/records'
import type { ColumnOption } from '@/types/component'

const route = useRoute(), router = useRouter(), user = useUserStore()
const validModule = computed(() => typeof route.params.module === 'string' && Object.hasOwn(recordConfigs, route.params.module))
const module = computed(() => validModule.value ? recordModule(route.params.module) : 'archives')
const config = computed(() => recordConfigs[module.value])
const rows = ref<LabRecord[]>([]), selected = ref<LabRecord | null>(null), previewAsset = ref<LabRecord | null>(null), editing = ref<LabRecord | null>(null)
const loading = ref(false), busy = ref(false), uncertain = ref(false), checking = ref(false)
const error = ref(''), notice = ref(''), latest = ref<LabRecord[]>([])
const editorOpen = ref(false), formError = ref(''), conflict = ref(false), baseline = ref('')
const editForm = reactive<Record<string, any>>({
  title: '', code: '', category: '', status: '草稿', owner: '', due_date: '', amount: 0, quantity: 0,
  maintenance_cycle_days: '', maintenance_warn_days: 15, last_maintenance_on: '', next_maintenance_on: '', labflow_instrument_code: '',
  data: {}
})
const maintenanceAlerts = ref<MaintenanceAlertsResponse | null>(null)
const maintFilter = ref(false)
const cycleDialogOpen = ref(false), cycleSaving = ref(false)
const cycleForm = reactive({ maintenance_cycle_days: '', maintenance_warn_days: '15', last_maintenance_on: '', next_maintenance_on: '', labflow_instrument_code: '' })
const usageQuery = reactive<{ granularity: 'day' | 'week' | 'month'; from: string; to: string }>({ granularity: 'day', from: '', to: '' })
const usageLoading = ref(false), usageError = ref(''), usageData = ref<LabflowUsageResponse | null>(null)
const assetDetailTab = ref<'labflow' | 'maintenance' | 'repair' | 'calibration'>('labflow')
const inlineCycleDays = ref(''), inlineWarnDays = ref('15')
const filters = reactive({ q: '', from: '', to: '' })
const dateFiltersOpen = ref(false)
const files = ref<RecordFile[]>([]), filesLoading = ref(false), fileError = ref(''), fileNotice = ref('')
const pickedFile = ref<File | null>(null)
const filled = reactive<Record<number, string>>({})
const importOpen = ref(false), templateId = ref(''), importError = ref('')
const history = ref<{ id: number; stage: string; created_at: string; note: string; actor: string }[]>([]), historyError = ref('')
let ticket = 0, fileTicket = 0, usageTicket = 0, alive = true
const can = (permission: string) => Boolean(user.info.buttons?.includes('*') || user.info.buttons?.includes(permission))
const allowed = (row: LabRecord, action: 'read' | 'write' | 'delete') => recordAllowed(user.info.buttons || [], row, action, user.info.roles || [])
const canCreate = computed(() => can(module.value + '.write') && can(module.value + '.read'))
const dirty = computed(() => (editorOpen.value && JSON.stringify(editForm) !== baseline.value) || Boolean(pickedFile.value) || Object.values(filled).some(Boolean) || (importOpen.value && Boolean(templateId.value)))
const { canLeave } = useUnsavedChanges({ dirty, busy, uncertain, onBlocked: message => { error.value = message } })
const section = computed(() => typeof route.query.section === 'string' ? route.query.section : 'all')
const displaySection = (row: LabRecord) => {
  const key = sectionOf(row)
  return config.value.sections.find(entry => entry[0] === key)?.[1] || (module.value === 'assets' ? '建档' : module.value === 'archives' ? row.category || '体系文件档案' : key || '未分类')
}
const groupSection = (row: LabRecord) => config.value.sections.find(entry => entry[1] === displaySection(row))?.[0] || sectionOf(row)
const scopedRows = computed(() => section.value === 'all' ? rows.value : rows.value.filter(row => groupSection(row) === section.value || displaySection(row) === section.value))
const dueOptions = [['all', '全部'], ['overdue', '已逾期'], ['upcoming', '30日内到期'], ['missing', '未登记'], ['attention', '待处理']] as const
const dueFilter = computed(() => module.value === 'assets' && dueOptions.some(([key]) => key === route.query.due) ? route.query.due : 'all')
const canCalibration = computed(() => recordAllowed(user.info.buttons || [], { module: 'assets', category: '', data: { asset_stage: 'calibration' } }, 'read', user.info.roles || []))
const dueCounts = computed(() => scopedRows.value.reduce<Record<string, number>>((counts, row) => {
  const status = row.calibration?.status
  if (status) counts[status] = (counts[status] || 0) + 1
  return counts
}, { all: scopedRows.value.length }))
const visible = computed(() => {
  const base = dueFilter.value === 'all' || !canCalibration.value ? scopedRows.value : scopedRows.value.filter(row => row.calibration?.status === dueFilter.value)
  if (module.value === 'assets' && maintFilter.value) {
    return base.filter(row => row.maintenance_state === 'overdue' || row.maintenance_state === 'due_soon')
  }
  return base
})
const pageSize = computed(() => [10, 20, 50].includes(Number(route.query.pageSize)) ? Number(route.query.pageSize) : 10)
const page = computed(() => Math.min(Math.max(1, Number.isSafeInteger(Number(route.query.page)) ? Number(route.query.page) : 1), Math.max(1, Math.ceil(visible.value.length / pageSize.value))))
const pagination = computed(() => ({ current: page.value, size: pageSize.value, total: visible.value.length }))
const pageRows = computed(() => visible.value.slice((page.value - 1) * pageSize.value, page.value * pageSize.value))
const paginationOptions = { align: 'right' as const, layout: 'total, prev, pager, next, sizes', pageSizes: [10, 20, 50], pagerCount: 5 }
const appliedSummary = computed(() => ['q', 'from', 'to'].filter(key => typeof route.query[key] === 'string' && route.query[key]).map(key => ({ q: '关键词', from: '开始日期', to: '结束日期' })[key] + '：' + route.query[key]).join(' · '))
const money = (value: unknown) => Number.isFinite(Number(value)) ? Number(value).toLocaleString('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) + ' 元' : '—'
const text = (value: unknown) => Array.isArray(value) ? value.join('、') : String(value ?? '')
const detailFields = computed(() => selected.value ? [
  ['模块', config.value.title], [config.value.category, selected.value.category], ['状态', selected.value.status], ['负责人', selected.value.owner], ['日期 / 有效期', selected.value.due_date],
  ...(module.value === 'finance' || module.value === 'assets' ? [['金额 / 原值', money(selected.value.amount)]] : []),
  ...(module.value === 'assets' ? [['数量', text(selected.value.quantity)], ['校准到期', calibrationText(selected.value)]] : []),
  ...config.value.fields.filter(field => field.key !== 'calibration_due').map(field => [field.label, text(selected.value!.data[field.key])]),
  ['记录版本', text(selected.value.version)], ['建档时间', selected.value.created_at], ['更新时间', selected.value.updated_at]
] : [])
const templateFields = computed<string[]>(() => module.value === 'templates' && Array.isArray(selected.value?.data.fields) ? selected.value!.data.fields.map(String) : [])
const assetEvents = computed(() => history.value.map(event => ({ ...event, stage: config.value.sections.find(([key]) => key === event.stage)?.[1] || event.stage, date: event.created_at })))
const eventColumns: ColumnOption[] = [{ prop: 'stage', label: '阶段', minWidth: 125 }, { prop: 'date', label: '记录时间', minWidth: 190 }, { prop: 'actor', label: '操作人', minWidth: 100 }, { prop: 'note', label: '说明', minWidth: 180 }]
async function loadHistory(id: number) {
  const current = ticket
  historyError.value = ''
  try {
    const events = await request<typeof history.value>(`/api/lab/records/${id}/history`)
    if (alive && current === ticket) history.value = events
  } catch (caught) { if (alive && current === ticket) historyError.value = message(caught) }
}
const columns = computed<ColumnOption[]>(() => {
  const title: ColumnOption = { prop: 'title', label: '名称', minWidth: 132, useSlot: true, className: 'labos-name-cell' }
  const code: ColumnOption = { prop: 'code', label: '编号', minWidth: 104, formatter: row => row.data.asset_no || row.data.contract_no || row.code || '—' }
  const actions: ColumnOption = { prop: 'actions', label: '操作', width: 150, useSlot: true, className: 'labos-action-cell' }
  const status: ColumnOption = { prop: 'status', label: '状态', width: 100, useSlot: true }
  if (module.value === 'assets') return [
    { ...title, label: '设备名称', minWidth: 130, disabled: true },
    { ...code, minWidth: 92 },
    { prop: 'data.model', label: '型号', minWidth: 88, formatter: row => row.data?.model || '—' },
    { prop: 'section', label: '阶段', width: 72, useSlot: true },
    { ...status, width: 84 },
    { prop: 'custodian', label: '责任人', width: 76, formatter: row => row.data?.custodian || row.owner || '—' },
    { prop: 'data.location', label: '地点', minWidth: 84, formatter: row => row.data?.location || '—' },
    { prop: 'calibration', label: '校准到期', minWidth: 112, useSlot: true },
    { prop: 'maintenance', label: '下次维护', minWidth: 116, useSlot: true },
    { ...actions, width: 152 }
  ]
  if (module.value === 'quality') return [title, code, { prop: 'section', label: '二级板块', minWidth: 108, useSlot: true }, { prop: 'data.version', label: '版本', width: 76 }, { prop: 'current', label: '显示版本', width: 96, useSlot: true }, { prop: 'data.approver', label: '批准人', minWidth: 84 }, status, actions]
  if (module.value === 'contracts') return [title, code, { prop: 'category', label: '类别', width: 76 }, { prop: 'client', label: '委托单位', minWidth: 110, useSlot: true }, { prop: 'data.contract_type', label: '合同类型', minWidth: 82 }, { prop: 'data.project_name', label: '关联项目', minWidth: 110 }, { prop: 'data.settlement_status', label: '结算状态', width: 82 }, status, actions]
  return [title, code, ...(module.value === 'archives' ? [{ prop: 'section', label: '档案分区', minWidth: 100, useSlot: true }] : [{ prop: 'category', label: config.value.category, minWidth: 90 }, { prop: 'section', label: '分区', minWidth: 90, useSlot: true }]),
    ...(module.value === 'archives' ? [{ prop: 'roles', label: '可查看角色', minWidth: 140, useSlot: true }] : []), status,
    { prop: 'owner', label: '负责人', width: 120 }, ...(module.value === 'finance' ? [{ prop: 'amount', label: '金额', width: 150, useSlot: true }] : []),
    { prop: 'due_date', label: '日期 / 有效期', width: 140 }, actions]
})
let lastServerKey = ''
let listAbortCtrl: AbortController | undefined
const sectionCounts = computed(() => {
  const counts = new Map<string, number>()
  for (const row of rows.value) {
    const key = groupSection(row)
    counts.set(key, (counts.get(key) || 0) + 1)
  }
  return counts
})
function sectionCount(key: string) { return sectionCounts.value.get(key) || 0 }
function fieldOptions(field: RecordField) {
  const options = field.options || config.value.sections.map(entry => [sectionValue(module.value, entry[0]), entry[1]])
  const current = text(editForm.data[field.key])
  return current && !options.some(entry => entry[0] === current) ? [...options, [current, current]] : options
}
function query(patch: Record<string, string | undefined> = {}) {
  const current = Object.fromEntries(['q', 'from', 'to', 'section', 'page', 'pageSize', 'record', 'due'].filter(key => typeof route.query[key] === 'string').map(key => [key, String(route.query[key])]))
  return { ...current, ...patch }
}
function navigate(patch: Record<string, string | undefined>) {
  const target = { path: route.path, query: query(patch) }
  if (router.resolve(target).fullPath === route.fullPath) { lastServerKey = ''; load() }
  else router.push(target)
}
function changeSection(value: unknown) { navigate({ section: String(value), page: '1' }) }
function changePage(value: number) { navigate({ page: String(value) }) }
function changeSize(value: number) { navigate({ pageSize: String(value), page: '1' }) }
function search() {
  if (filters.from && filters.to && filters.from > filters.to) { error.value = '结束日期不能早于开始日期。'; return }
  navigate({ ...filters, page: '1', record: undefined })
}
function reset() { dateFiltersOpen.value = false; navigate({ q: undefined, from: undefined, to: undefined, section: undefined, page: '1', record: undefined, due: undefined }) }
function clearLocal() {
  selected.value = null; previewAsset.value = null; editorOpen.value = false; editing.value = null; pickedFile.value = null
  history.value = []; historyError.value = ''
  for (const key of Object.keys(filled)) delete filled[Number(key)]
  files.value = []; filesLoading.value = false; fileError.value = ''; fileNotice.value = ''; fileTicket++
  usageData.value = null; usageLoading.value = false; usageError.value = ''; usageTicket++
}
async function load() {
  if (busy.value || uncertain.value) return
  const current = ++ticket
  Object.assign(filters, { q: '', from: '', to: '' }, Object.fromEntries(['q', 'from', 'to'].filter(key => typeof route.query[key] === 'string').map(key => [key, String(route.query[key])])))
  if (filters.from || filters.to) dateFiltersOpen.value = true
  if (!validModule.value) { clearLocal(); rows.value = []; lastServerKey = ''; error.value = '记录模块不存在，请从导航选择有效模块。'; return }
  if (!can(module.value + '.read')) { clearLocal(); rows.value = []; lastServerKey = ''; return }
  const detailId = route.query.record === undefined ? undefined : recordId(route.query.record)
  const serverKey = `${module.value}|${filters.q}|${filters.from}|${filters.to}|${detailId ?? ''}`
  // Skip refetching when only client-side section/due/page/pageSize changed.
  if (!detailId && !selected.value && serverKey === lastServerKey && rows.value.length > 0) return
  listAbortCtrl?.abort()
  const ctrl = new AbortController()
  listAbortCtrl = ctrl
  loading.value = true; error.value = ''; clearLocal()
  try {
    if (detailId) {
      const [record] = await Promise.all([
        getRecord(module.value, detailId),
        loadFilesForId(detailId),
        ...(module.value === 'assets' ? [loadHistory(detailId)] : [])
      ])
      if (!alive || current !== ticket) return
      selected.value = record
      if (module.value === 'assets') {
        inlineCycleDays.value = record.maintenance_cycle_days ? String(record.maintenance_cycle_days) : ''
        inlineWarnDays.value = String(record.maintenance_warn_days || 15)
        assetDetailTab.value = 'labflow'
        usageData.value = null
        void loadLabflowUsage()
      }
      lastServerKey = serverKey
    } else {
      const [result, alerts] = await Promise.all([
        listRecords(module.value, query()),
        module.value === 'assets' ? getMaintenanceAlerts().catch(() => null) : Promise.resolve(null)
      ])
      if (alive && current === ticket) {
        rows.value = result
        lastServerKey = serverKey
        maintenanceAlerts.value = alerts
        if (module.value === 'assets' && result.length) {
          selectPreviewAsset(result[0])
        } else {
          previewAsset.value = null
        }
      }
    }
  } catch (caught) { if (alive && current === ticket && !ctrl.signal.aborted) error.value = message(caught) }
  finally {
    if (listAbortCtrl === ctrl) listAbortCtrl = undefined
    if (alive && current === ticket) loading.value = false
  }
}
function open(row: LabRecord) { if (!busy.value && !uncertain.value) navigate({ record: String(row.id) }) }
function back() { navigate({ record: undefined }) }
function openEditor(row?: LabRecord, category?: string) {
  if (busy.value || uncertain.value || !canLeave()) return
  pickedFile.value = null
  for (const key of Object.keys(filled)) delete filled[Number(key)]
  editing.value = row || null; formError.value = ''; conflict.value = false; notice.value = ''
  const data = { ...(row?.data || {}) }
  if (!row && module.value === 'archives') data.access_roles = (user.info.roles || []).join(',')
  if (!row && section.value !== 'all' && config.value.sectionKey !== 'category') data[config.value.sectionKey] = sectionValue(module.value, section.value)
  if (!row && module.value === 'assets' && !data.asset_stage) data.asset_stage = '建档'
  if (!row && module.value === 'quality') data.is_current = '是'
  for (const field of config.value.fields) data[field.key] = Array.isArray(data[field.key]) ? data[field.key].join(',') : data[field.key] ?? ''
  Object.assign(editForm, {
    title: row?.title || '', code: row?.code || '', category: row?.category || category || (module.value === 'contracts' ? sectionValue(module.value, section.value) || '合同' : ''),
    status: row?.status || '草稿', owner: row?.owner || '', due_date: row?.due_date || '', amount: row?.amount ?? 0, quantity: row?.quantity ?? 0,
    maintenance_cycle_days: row?.maintenance_cycle_days ?? '', maintenance_warn_days: row?.maintenance_warn_days ?? 15,
    last_maintenance_on: row?.last_maintenance_on || '', next_maintenance_on: row?.next_maintenance_on || '',
    labflow_instrument_code: row?.labflow_instrument_code || '',
    data
  })
  editorOpen.value = true; baseline.value = JSON.stringify(editForm)
}
function closeEditor() { if (canLeave()) { editorOpen.value = false; editing.value = null; formError.value = '' } }
async function save() {
  if (busy.value || uncertain.value) return
  formError.value = ''; conflict.value = false; busy.value = true
  let result: LabRecord
  try { result = await saveRecord(module.value, editForm, editing.value) }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; conflict.value = caught instanceof LabosError && caught.status === 409; formError.value = conflict.value ? '记录已被其他用户修改，当前输入已保留。请核对后放弃输入并重新加载。' : message(caught); return }
  finally { busy.value = false }
  baseline.value = JSON.stringify(editForm); editorOpen.value = false; editing.value = null
  notice.value = '保存成功。'
  if (selected.value) { selected.value = result; if (module.value === 'assets') await loadHistory(result.id); return }
  try { rows.value = await listRecords(module.value, query()) }
  catch { error.value = '记录已保存成功，列表刷新失败。请刷新查询，勿重复新增。' }
}
async function reloadEditing() {
  const id = editing.value?.id
  if (!id || !canLeave()) return
  busy.value = true
  try {
    const current = await getRecord(module.value, id)
    baseline.value = JSON.stringify(editForm); editorOpen.value = false
    busy.value = false
    openEditor(current)
  } catch (caught) { formError.value = message(caught) }
  finally { busy.value = false }
}
async function remove(row: LabRecord) {
  if (busy.value || uncertain.value || !allowed(row, 'delete') || !canLeave()) return
  try { await ElMessageBox.confirm(`将“${row.title}”移入回收站？`, '删除记录', { type: 'warning', confirmButtonText: '移入回收站', cancelButtonText: '取消' }) } catch { return }
  if (busy.value || uncertain.value) return
  busy.value = true; error.value = ''; notice.value = ''
  try { await request(`/api/records/${recordId(row.id)}`, { method: 'DELETE' }) }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; error.value = message(caught); return }
  finally { busy.value = false }
  notice.value = '已移入回收站。'
  if (selected.value) { pickedFile.value = null; for (const key of Object.keys(filled)) delete filled[Number(key)]; navigate({ record: undefined }) }
  else { rows.value = rows.value.filter(item => item.id !== row.id) }
}
async function loadFilesForId(targetId: number) {
  const current = ++fileTicket
  filesLoading.value = true; fileError.value = ''
  try { const result = await recordFiles(targetId); if (alive && current === fileTicket && (!selected.value || selected.value.id === targetId)) files.value = result }
  catch (caught) { if (alive && current === fileTicket) fileError.value = message(caught) }
  finally { if (alive && current === fileTicket) filesLoading.value = false }
}
async function loadFiles() {
  const row = selected.value
  if (!row) return
  await loadFilesForId(row.id)
}
function chooseFile(event: Event) { pickedFile.value = (event.target as HTMLInputElement).files?.[0] || null; fileNotice.value = ''; fileError.value = '' }
const fileHref = (id: number) => `/api/files/${recordId(id)}/download`
async function upload() {
  const row = selected.value, file = pickedFile.value
  if (!row || !file || busy.value || uncertain.value || !allowed(row, 'write')) return
  busy.value = true; fileError.value = ''; fileNotice.value = ''
  try { const content = await fileContent(file); await uploadRecordFile(row.id, file, content) }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; fileError.value = uncertain.value ? '上传结果待确认，文件可能已保存。请核对附件，勿再次上传。' : message(caught); return }
  finally { busy.value = false }
  pickedFile.value = null
  fileNotice.value = '文件已上传成功。'; await loadFiles()
  if (fileError.value) fileError.value = '文件已上传成功，但附件列表刷新失败。请刷新附件，勿重复上传。'
}
function exportCsv() { downloadBlob(new Blob([recordCsv(module.value, visible.value)], { type: 'text/csv;charset=utf-8' }), config.value.title + '.csv') }
function openAssetImport() { if (busy.value || uncertain.value || !canLeave()) return; importError.value = ''; templateId.value = ''; importOpen.value = true }
function closeImport(done: () => void) { if (canLeave()) { templateId.value = ''; done() } }
async function importAsset() {
  if (busy.value || uncertain.value) return
  importError.value = ''; let id: number
  try { id = recordId(templateId.value) } catch (caught) { importError.value = message(caught); return }
  busy.value = true
  try {
    const result = await request<LabRecord>(`/api/templates/${id}/import-asset`, { method: 'POST', body: '{}' })
    if (!result || !Number.isSafeInteger(result.id) || result.id < 1 || result.module !== 'assets') throw new LabosError('导入响应无法核实，请核对设备档案，勿重复导入。', 0, { uncertain: true })
  }
  catch (caught) { uncertain.value = caught instanceof LabosError && caught.uncertain; importError.value = message(caught); return }
  finally { busy.value = false }
  templateId.value = ''; importOpen.value = false; notice.value = '设备档案已导入。'
  try { rows.value = await listRecords(module.value, query()) }
  catch { error.value = '设备档案已导入成功，列表刷新失败。请刷新查询，勿重复导入。' }
}
async function checkLatest() {
  if (checking.value) return
  checking.value = true
  try { latest.value = selected.value ? [await getRecord(module.value, selected.value.id)] : await listRecords(module.value); if (selected.value) await loadFiles() }
  catch (caught) { error.value = '核对未完成：' + message(caught) }
  finally { checking.value = false }
}
function escapeHtml(value: unknown) { return String(value ?? '').replace(/[&<>"']/g, character => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[character]!) }
function printSelected() {
  const row = selected.value
  if (!row) return
  const popup = window.open('', '_blank', 'width=1000,height=760')
  if (!popup) { error.value = '打印窗口被浏览器阻止，请允许本网站打开打印窗口。'; return }
  popup.opener = null
  const values = [...detailFields.value, ...templateFields.value.map((field, index) => [field, filled[index] || ''])]
  const lifecycle = module.value === 'assets' ? '<h2>生命周期记录</h2><table><tbody>' + assetEvents.value.map(event => '<tr><th>' + escapeHtml(event.stage) + '</th><td>' + escapeHtml(event.date) + '</td><td>' + escapeHtml(event.note) + '</td></tr>').join('') + '</tbody></table>' : ''
  const attachments = '<h2>附件</h2>' + (files.value.length ? '<table><tbody>' + files.value.map(file => '<tr><th>' + escapeHtml(file.original_name) + '</th><td>' + escapeHtml(file.created_at) + '</td><td>' + escapeHtml((file.size / 1024).toFixed(1)) + ' KB</td></tr>').join('') + '</tbody></table>' : '<p>' + (filesLoading.value ? '附件仍在读取中' : fileError.value ? '附件列表读取失败' : '暂无附件') + '</p>')
  popup.document.write('<!doctype html><html lang="zh-CN"><head><meta charset="UTF-8"><title>' + escapeHtml(row.title) + '</title><style>body{font:14px sans-serif;line-height:1.6;color:#111;margin:24px}h1{font-size:22px}h2{font-size:18px;margin-top:24px}table{border-collapse:collapse;width:100%;table-layout:fixed}th,td{border:1px solid #888;padding:8px;text-align:left;overflow-wrap:anywhere;white-space:pre-wrap}th{width:30%}@page{size:A4;margin:15mm}</style></head><body><h1>' + escapeHtml(row.title) + '</h1><p>' + escapeHtml(module.value === 'assets' ? assetNumber(row) : row.code) + '</p><table><tbody>' + values.map(field => '<tr><th>' + escapeHtml(field[0]) + '</th><td>' + escapeHtml(field[1]) + '</td></tr>').join('') + '</tbody></table>' + lifecycle + attachments + '</body></html>')
  popup.document.close(); popup.focus(); popup.print()
}
function message(caught: unknown) { return caught instanceof Error ? caught.message : '操作失败，请重试。' }
function openCycleDialog(row: LabRecord) {
  cycleForm.maintenance_cycle_days = row.maintenance_cycle_days ? String(row.maintenance_cycle_days) : ''
  cycleForm.maintenance_warn_days = String(row.maintenance_warn_days || 15)
  cycleForm.last_maintenance_on = row.last_maintenance_on || ''
  cycleForm.next_maintenance_on = row.next_maintenance_on || ''
  cycleForm.labflow_instrument_code = row.labflow_instrument_code || ''
  cycleDialogOpen.value = true
}
const activeAsset = computed(() => selected.value || previewAsset.value)
function selectPreviewAsset(row: LabRecord) {
  previewAsset.value = row
  inlineCycleDays.value = row.maintenance_cycle_days ? String(row.maintenance_cycle_days) : ''
  inlineWarnDays.value = String(row.maintenance_warn_days || 15)
  usageData.value = null
  usageError.value = ''
  usageTicket++
  usageLoading.value = false
  if (assetDetailTab.value === 'labflow') void loadLabflowUsage()
}
function onPreviewAssetUpdated(updated: LabRecord) {
  previewAsset.value = updated
  const idx = rows.value.findIndex(r => r.id === updated.id)
  if (idx >= 0) rows.value[idx] = updated
}
async function saveCycleDialog() {
  const target = activeAsset.value
  if (!target || cycleSaving.value) return
  cycleSaving.value = true
  try {
    const updated = await updateMaintenanceCycle(target.id, {
      maintenance_cycle_days: cycleForm.maintenance_cycle_days ? Number(cycleForm.maintenance_cycle_days) : null,
      maintenance_warn_days: cycleForm.maintenance_warn_days ? Number(cycleForm.maintenance_warn_days) : 15,
      last_maintenance_on: cycleForm.last_maintenance_on || null,
      next_maintenance_on: cycleForm.next_maintenance_on || null,
      labflow_instrument_code: cycleForm.labflow_instrument_code || null
    })
    if (selected.value?.id === updated.id) selected.value = updated
    onPreviewAssetUpdated(updated)
    cycleDialogOpen.value = false; notice.value = '维护周期与关联仪器已保存。'
  } catch (caught) { error.value = message(caught) }
  finally { cycleSaving.value = false }
}
function switchAssetTab(tab: 'labflow' | 'maintenance' | 'repair' | 'calibration') {
  assetDetailTab.value = tab
  if (tab === 'labflow' && !usageData.value && !usageLoading.value) {
    void loadLabflowUsage()
  }
}
async function saveInlineCycle() {
  const target = activeAsset.value
  if (!target || cycleSaving.value) return
  cycleSaving.value = true
  try {
    const updated = await updateMaintenanceCycle(target.id, {
      maintenance_cycle_days: inlineCycleDays.value ? Number(inlineCycleDays.value) : null,
      maintenance_warn_days: inlineWarnDays.value ? Number(inlineWarnDays.value) : 15,
      last_maintenance_on: target.last_maintenance_on || null,
      next_maintenance_on: target.next_maintenance_on || null,
      labflow_instrument_code: target.labflow_instrument_code || null
    })
    if (selected.value?.id === updated.id) selected.value = updated
    onPreviewAssetUpdated(updated)
    notice.value = '维护周期已保存。'
  } catch (caught) { error.value = message(caught) }
  finally { cycleSaving.value = false }
}
const maxSeriesQty = computed(() => {
  const series = usageData.value?.series || []
  let maxVal = 1
  for (const s of series) {
    const n = Number(s.total_quantity) || 0
    if (n > maxVal) maxVal = n
  }
  return maxVal
})
function barHeight(val: number) {
  return Math.max(8, Math.round((Number(val) / maxSeriesQty.value) * 120)) + 'px'
}
async function loadLabflowUsage() {
  const target = activeAsset.value
  if (!target) return
  const current = ++usageTicket
  usageLoading.value = true; usageError.value = ''
  try {
    const res = await getAssetLabflowUsage(target.id, usageQuery)
    if (!alive || current !== usageTicket || activeAsset.value?.id !== target.id) return
    usageData.value = res
  } catch (caught) {
    if (alive && current === usageTicket) usageError.value = message(caught)
  } finally {
    if (alive && current === usageTicket) usageLoading.value = false
  }
}
watch(() => route.fullPath, load, { immediate: true })
onBeforeUnmount(() => { alive = false; ticket++; fileTicket++; usageTicket++; listAbortCtrl?.abort() })
</script>

<style scoped>
.records-calibration-summary { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 12px; padding: 10px 0; border-block: 1px solid var(--el-border-color-lighter); }
.records-calibration-summary span { color: var(--el-text-color-secondary); }
.records-sep { margin-inline: 4px; }
.records-muted { color: var(--el-text-color-secondary); font-size: 13px; }
.records-alert-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; margin-top: 6px; }
.records-alert-chip { display: inline-flex; align-items: center; gap: 2px; font-size: 13px; }
.records-usage-panel { padding: 12px 0 16px; display: flex; flex-direction: column; gap: 12px; }
.records-usage-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.records-usage-controls :deep(.el-radio-group) { display: inline-flex; gap: 4px; }
.records-usage-controls :deep(.el-radio-button__inner) { border: 1px solid #dadce0 !important; border-radius: 9999px !important; padding: 6px 12px; font-size: 12px; background: #fff; color: var(--labos-text-regular); box-shadow: none !important; }
.records-usage-controls :deep(.el-radio-button.is-active .el-radio-button__inner) { background: var(--labos-primary-tonal) !important; border-color: transparent !important; color: var(--labos-primary-ink) !important; font-weight: 600; }
.records-usage-controls :deep(.el-input__wrapper),
.records-inline-cycle :deep(.el-input__wrapper) { border-radius: 9999px; background: var(--labos-surface-soft); }
.records-usage-kpis { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
.records-usage-kpis > div { padding: 10px 14px; border: 1px solid var(--el-border-color-lighter); border-radius: 8px; background: var(--el-fill-color-blank); }
.records-usage-kpis span { display: block; font-size: 12px; color: var(--el-text-color-secondary); }
.records-usage-kpis strong { font-size: 20px; }
.wz-alert-banner { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; padding: 10px 16px; border-radius: 14px; background: #fef7e0; border: 1px solid #fde293; color: #b06000; margin-bottom: 10px; font-size: 13.5px; }
.wz-alert-banner.wz-alert-ok { background: #e6f4ea; border-color: #ceead6; color: #137333; }
.wz-alert-banner.wz-alert-ok strong { color: #0d652d; }
.wz-alert-banner strong { color: #8c4f00; }
.records-card { background: var(--labos-surface); border: 1px solid var(--labos-border); border-radius: var(--labos-radius-card); padding: 14px 16px; margin-bottom: 10px; box-shadow: var(--labos-shadow-card); }
.records-card-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 8px; }
.records-inline-cycle { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.wz-tabs { display: flex; gap: 6px; border-bottom: 1px solid var(--labos-border-subtle); padding-bottom: 8px; margin-bottom: 12px; flex-wrap: wrap; }
.wz-tab { padding: 6px 14px; font-size: 13px; font-weight: 500; color: var(--labos-text-regular); background: var(--labos-surface-subtle); border: none; border-radius: 9999px; cursor: pointer; transition: background-color 0.15s ease, color 0.15s ease; }
.wz-tab:hover { background: #e4ebf5; color: var(--labos-text); }
.wz-tab.active { color: var(--labos-primary-ink); font-weight: 600; background: var(--labos-primary-tonal); }
.wz-kpi-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
.wz-kpi-method { font-size: 14px !important; padding-top: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.wz-two-col { display: grid; grid-template-columns: 1.15fr 1fr; gap: 14px; align-items: start; }
.wz-chart-title { font-weight: 600; font-size: 13px; margin-bottom: 8px; }
.wz-chart-box { display: flex; align-items: flex-end; gap: 10px; height: 180px; padding: 20px 12px 8px; border: 1px solid var(--el-border-color-lighter); border-radius: 6px; background: #fcfcfd; }
.wz-bar-col { flex: 1; display: flex; flex-direction: column; align-items: center; gap: 6px; height: 100%; justify-content: flex-end; }
.wz-bar-val { font-size: 11px; color: var(--el-text-color-secondary); }
.wz-bar-fill { width: 100%; max-width: 34px; border-radius: 4px 4px 0 0; background: linear-gradient(180deg, #409eff, #79bbff); transition: height .25s; }
.wz-bar-lbl { font-size: 11px; color: var(--el-text-color-regular); }
@media (max-width: 960px) { .wz-two-col, .wz-kpi-4 { grid-template-columns: 1fr; } }
.records-overdue { color: var(--el-color-danger-dark-2); }
.records-fold { margin-top: 12px; border-block-start: 1px solid var(--el-border-color-lighter); }
.records-fold > summary, .records-date-filters > summary { padding: 10px 0; cursor: pointer; }
.records-fold .records-section-head { justify-content: flex-end; }
.records-date-range { flex-basis: 100%; display: flex; flex-wrap: wrap; gap: 10px; align-items: center; padding-top: 2px; }
.records-date-range .el-form-item { width: auto; }
.records-summary .el-button { margin-left: 0; height: 30px !important; padding-inline: 12px; font-size: 12.5px; }
.records-workspace :deep(.el-form-item__content),.records-workspace :deep(.el-input){min-width:0;max-width:100%}.records-workspace :deep(.el-input__wrapper){min-width:0}.records-workspace :deep(.el-input__inner){width:100%;min-width:0}
.records-workspace{min-width:0;letter-spacing:0}.records-workspace>.el-alert{margin-bottom:10px}.records-workspace h2{font-size:20px;margin:0}.records-workspace h3{font-size:16px;margin:0}.records-toolbar,.records-actions,.records-section-head,.records-search-actions,.records-form-actions,.records-upload,.records-summary{display:flex;align-items:center;gap:8px;flex-wrap:wrap}.records-toolbar{margin:8px 0}.records-toolbar>.records-actions{margin-left:auto}.records-section-select{width:200px}.records-section-select :deep(.el-select__wrapper){border-radius:9999px;background:var(--labos-surface-soft)}.records-search{display:flex;gap:8px;align-items:center;flex-wrap:wrap;padding-bottom:8px;border-bottom:1px solid var(--labos-border-subtle)}.records-search .el-form-item{margin-bottom:0;width:auto}.records-search .records-search-keyword{flex:1 1 240px;max-width:380px}.records-search .records-search-keyword :deep(.el-form-item__label){position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip:rect(0,0,0,0);white-space:nowrap;border:0}.records-search .records-search-keyword :deep(.el-input__wrapper){border-radius:9999px;background:var(--labos-surface-subtle);box-shadow:0 0 0 1px transparent inset;padding-inline:14px}.records-search .records-search-keyword :deep(.el-input__wrapper:hover){background:#e9eef6}.records-search .records-search-keyword :deep(.el-input__wrapper.is-focus){background:#fff;box-shadow:0 0 0 1.5px var(--labos-primary) inset,0 1px 4px rgba(60,64,67,.14)}.records-search .records-inline-date{display:flex;flex-direction:row;align-items:center;gap:6px}.records-search .records-inline-date :deep(.el-form-item__label){margin-bottom:0;padding:0;flex:none;white-space:nowrap}.records-search .records-inline-date :deep(.el-input){width:146px}.records-search .records-inline-date :deep(.el-input__wrapper){border-radius:9999px;background:var(--labos-surface-soft)}.records-search-actions{padding-bottom:0}.records-form-grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:0 20px}.records-editor{max-width:1120px;margin:8px auto}.records-wide{grid-column:1/-1}.records-form-grid .el-select{width:100%}.records-form-actions{margin-top:12px;padding:12px 0;border-top:1px solid var(--labos-border-subtle)}.records-section{padding-top:16px;margin-top:16px;border-top:1px solid var(--labos-border-subtle);min-width:0}.records-section h3{margin-bottom:12px}.records-section-head{justify-content:space-between;margin-bottom:12px}.records-section-head h3{margin:0}.records-row-actions{display:flex;align-items:center;flex-wrap:nowrap;gap:8px;white-space:nowrap}.records-row-actions .el-button{flex:none;margin-left:0}.records-title-link{height:auto;white-space:normal;text-align:left;line-height:1.6;overflow-wrap:anywhere}.records-summary{padding:2px 0 8px;font-size:13px;border-bottom:none}.records-files{padding:0;list-style:none;margin:0 0 16px}.records-files li{display:flex;justify-content:space-between;align-items:center;gap:16px;padding:12px 0;border-bottom:1px solid var(--el-border-color)}.records-files li>div{min-width:0;overflow-wrap:anywhere}.records-files small{display:block;color:var(--el-text-color-secondary);font-size:12px}.records-upload{padding-top:16px}.records-upload input{max-width:100%}.records-latest{max-height:240px;overflow:auto;margin:12px 0;padding-left:20px}.records-form-grid .el-form-item{min-width:0}.records-workspace :deep(.el-input__inner){min-height:34px}.records-workspace :deep(.el-textarea__inner){overflow-wrap:anywhere}@media(max-width:1100px){.records-form-grid{grid-template-columns:repeat(2,minmax(0,1fr))}}@media(max-width:767px){.wz-alert-banner{padding:9px 12px;font-size:12.5px;gap:6px}.records-search{display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}.records-search .el-form-item{width:100%;min-width:0}.records-search .records-search-keyword,.records-search-actions{grid-column:1/-1}.records-toolbar{align-items:center}.records-toolbar>.records-actions{margin-left:0;width:100%}.records-section-select{width:calc(100% - 90px)}.records-summary{flex-wrap:nowrap;overflow-x:auto;scrollbar-width:none;padding-bottom:6px}.records-summary::-webkit-scrollbar{display:none}.records-summary .el-button{flex:none}.records-form-grid{grid-template-columns:minmax(0,1fr)}.records-actions .el-button,.records-search-actions .el-button,.records-form-actions .el-button{min-height:40px;margin:0}.records-workspace :deep(.el-input__inner){min-height:40px;font-size:16px}.records-workspace :deep(.el-select__wrapper){min-height:40px}.records-row-actions .el-button.is-circle{width:38px;height:38px;min-width:38px;min-height:38px}.records-row-actions .el-button.is-link{width:auto;min-height:34px;padding:4px 6px}.records-files li{align-items:flex-start}.records-upload{align-items:flex-start;flex-direction:column}.records-workspace .labos-detail-toolbar{align-items:flex-start;flex-wrap:wrap}}
</style>
