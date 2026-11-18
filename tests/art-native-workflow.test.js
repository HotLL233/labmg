'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');
const root = path.resolve(__dirname, '..');
const clientSource = stripTypeScriptTypes(fs.readFileSync(path.join(root, 'frontend/src/api/labos-client.ts'), 'utf8'));
const clientUrl = 'data:text/javascript;base64,' + Buffer.from(clientSource).toString('base64');
const source = fs.readFileSync(path.join(root, 'frontend/src/api/material-workbench.ts'), 'utf8');
const adapter = import('data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source).replace("'./labos-client'", JSON.stringify(clientUrl))).toString('base64'));
const item = () => ({ id: 11, catalogId: 5, name: '合成试剂', spec: '500 mL', unit: '瓶', categoryId: 2, regionId: 3,
  warehouse: 'MAIN', manufacturer: '合成厂家', trackingMode: 'unit', qtyM: 10000, remainingQtyM: 10000, version: 7 });
const order = (items = [item()]) => ({ id: 101, no: 'SYNTHETIC-101', title: '合成申报', status: 'submitted', version: 4,
  revision: 1, items, canAddItem: true, canEditHeader: true, canSubmit: true });
const capabilities = Object.fromEntries(['createRequest', 'submitRequest', 'receive', 'closeReceipt', 'reverseReceipt',
  'manageCatalog', 'manageLocation', 'createIssue', 'issueStock', 'viewAmount', 'export'].map(key => [key, true]));
let compiledWorkbench;
function evaluate(code, mocks) {
  const ts = require('../frontend/node_modules/typescript');
  const module = { exports: {} }, js = ts.transpileModule(code, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  new Function('require', 'module', 'exports', js)(name => {
    if (Object.hasOwn(mocks, name)) return mocks[name];
    throw new Error(`未覆盖的模块：${name}`);
  }, module, module.exports);
  return module.exports;
}
async function mountWorkbench({ pathname = '/materials/acceptance/101/workbench', query = {}, record = order(), handle } = {}) {
  const vue = require('../frontend/node_modules/vue');
  const { parse, compileScript } = require('../frontend/node_modules/@vue/compiler-sfc');
  const route = vue.reactive({ path: pathname, query, params: { id: pathname.split('/')[3] } }), calls = [], navigations = [], downloads = [];
  const request = async (url, options = {}) => {
    const call = { url, ...options, json: options.body ? JSON.parse(options.body) : null }; calls.push(call);
    const result = await handle?.(call);
    if (result !== undefined) return result;
    if (url === '/api/materials/meta') return { capabilities, warehouses: [{ code: 'MAIN', name: '合成主仓' }] };
    if (url.startsWith('/api/materials/categories?')) return { items: [{ id: 2, name: '合成分类' }], total: 1 };
    if (url.startsWith('/api/materials/regions?')) return { items: [{ id: 3, name: '合成区域' }], total: 1 };
    if (url.startsWith('/api/materials/catalog?')) return { items: [{ ...item(), id: 5 }], total: 1 };
    if (options.method === undefined && url === '/api/materials/requests/101') return structuredClone(record);
    throw new Error(`未覆盖的合成API：${options.method || 'GET'} ${url}`);
  };
  const client = { request, formatScaled: (await import(clientUrl)).formatScaled };
  const materials = evaluate(fs.readFileSync(path.join(root, 'frontend/src/api/materials.ts'), 'utf8'), { './labos-client': client });
  const helpers = await adapter;
  if (!compiledWorkbench) {
    const filename = path.join(root, 'frontend/src/views/materials/workbench.vue');
    compiledWorkbench = compileScript(parse(fs.readFileSync(filename, 'utf8'), { filename }).descriptor, { id: 'workflow-harness' }).content;
  }
  function navigate(target) {
    const value = typeof target === 'string' ? { path: target } : target; navigations.push(value);
    route.params = { id: value.path.split('/')[3] }; route.query = value.query || {}; route.path = value.path;
    return Promise.resolve();
  }
  let guard;
  const component = evaluate(compiledWorkbench, {
    vue: { ...vue, onBeforeUnmount: () => {} }, 'vue-router': { useRoute: () => route, useRouter: () => ({ push: navigate, replace: navigate }) },
    '@element-plus/icons-vue': {}, '@/components/core/tables/art-table/index.vue': {}, '@/components/labos/MaterialScanner.vue': {},
    '@/api/labos-client': client, '@/api/materials': materials,
    '@/api/material-workbench': { ...helpers, sendWorkOperation: operation => helpers.sendWorkOperation(operation, request),
      materialDownload: async (path, name) => { downloads.push({ path, name }); },
      materialFile: async file => ({ name: file.name, mimeType: file.type, content: 'c3ludGhldGlj' }) },
    '@/composables/useUnsavedChanges': { useUnsavedChanges: state => { guard = state; } }
  }).default;
  const previous = { window: global.window, frame: global.requestAnimationFrame };
  global.window = { confirm: () => true }; global.requestAnimationFrame = () => 0;
  const scope = vue.effectScope(), state = scope.run(() => component.setup({}, { expose: () => {} }));
  const settle = async () => { for (let i = 0; i < 30; i++) { await new Promise(resolve => setImmediate(resolve)); if (!state.loading.value) return; } throw new Error('合成组件读取未结束。'); };
  await settle();
  return { state, route, calls, navigations, downloads, guard, settle, stop() { scope.stop(); global.window = previous.window; global.requestAnimationFrame = previous.frame; } };
}

async function mountWorkflow({ kind = 'requests', query = {}, handle } = {}) {
  const vue = require('../frontend/node_modules/vue'), { parse, compileScript } = require('../frontend/node_modules/@vue/compiler-sfc');
  const names = { requests: 'RequestList', acceptance: 'AcceptanceList', issues: 'IssueList' };
  const route = vue.reactive({ path: '/materials/' + kind, name: names[kind], query, params: {}, fullPath: '' });
  const calls = [], navigations = [], downloads = [];
  const resolve = target => ({ fullPath: target.path + '?' + new URLSearchParams(target.query || {}) });
  route.fullPath = resolve(route).fullPath;
  const request = async url => { calls.push(url); return await handle?.(url) ?? { items: [], total: 0 }; };
  const navigate = target => { navigations.push(target); if (target.path === route.path) { route.query = target.query || {}; route.fullPath = resolve(target).fullPath; } return Promise.resolve(); };
  const filename = path.join(root, 'frontend/src/views/materials/workflow.vue');
  const script = compileScript(parse(fs.readFileSync(filename, 'utf8'), { filename }).descriptor, { id: 'workflow-list-harness' }).content;
  const querySource = fs.readFileSync(path.join(root, 'frontend/src/api/workflow-query.ts'), 'utf8');
  const component = evaluate(script, {
    vue: { ...vue, onBeforeUnmount: () => {} }, 'vue-router': { useRoute: () => route, useRouter: () => ({ push: navigate, resolve }) },
    '@element-plus/icons-vue': {}, '@/components/core/tables/art-table/index.vue': {}, '@/components/core/forms/art-search-bar/index.vue': {},
    '@/api/labos-client': { request, formatScaled: (await import(clientUrl)).formatScaled },
    '@/api/materials': { getMeta: async () => ({ capabilities, warehouses: [] }) },
    '@/api/workflow-query': evaluate(querySource, {}),
    '@/api/material-workbench': { ...await adapter, materialDownload: async (path, name) => { downloads.push({ path, name }); } }
  }).default;
  const scope = vue.effectScope(), state = scope.run(() => component.setup({}, { expose: () => {} }));
  const settle = async () => { for (let i = 0; i < 30; i++) { await new Promise(resolve => setImmediate(resolve)); if (!state.loading.value) return; } throw new Error('合成列表读取未结束。'); };
  await settle();
  return { state, route, calls, navigations, downloads, settle, stop() { scope.stop(); } };
}

test('native workflow identifiers and scaled facts reject traversal, overflow and rounding', async () => {
  const { materialId, scaledDecimal, originalPath } = await adapter;
  assert.equal(materialId('12'), '12');
  for (const value of ['0', '-1', '../1', '1/2', '9007199254740992', '1e2', '01']) assert.throws(() => materialId(value));
  assert.equal(scaledDecimal('0.001', 3, '数量'), 1);
  assert.equal(scaledDecimal('2.50', 2, '金额'), 250);
  assert.equal(scaledDecimal('0', 2, '金额', true), 0);
  assert.equal(scaledDecimal('90071992547409.91', 2, '金额'), Number.MAX_SAFE_INTEGER);
  assert.equal(scaledDecimal('9007199254740.991', 3, '数量'), Number.MAX_SAFE_INTEGER);
  assert.equal(scaledDecimal('9007199254740.989', 3, '数量'), Number.MAX_SAFE_INTEGER - 2);
  for (const [value, digits] of [['90071992547409.92', 2], ['9007199254740.992', 3], ['9007199254740.993', 3]]) {
    assert.throws(() => scaledDecimal(value, digits, '合成边界'));
  }
  for (const value of ['-1', '1.0001', '0', '', '9007199254740992']) assert.throws(() => scaledDecimal(value, 3, '数量'));
  assert.equal(originalPath('8', '2'), '/api/materials/requests/8/snapshot?revision=2');
  assert.equal(originalPath(8, 1, true), '/api/materials/requests/8/snapshot/export.xlsx?revision=1');
});

test('native batches start unselected and detect unsaved values independently of accepted rows', async () => {
  const { receiptDraft, receiptDraftChanged } = await adapter;
  const first = receiptDraft(item(), '2026-11-14'), second = receiptDraft({ ...item(), id: 12 }, '2026-11-14');
  assert.equal(first.selected, false); assert.equal(first.quantity, '10'); assert.equal(first.manufacturer, '合成厂家');
  assert.equal(receiptDraftChanged(first), false);
  second.amount = '2.50';
  assert.equal(receiptDraftChanged(second), true);
  assert.equal(receiptDraftChanged(receiptDraft(item(), '2026-11-14')), false);
  first.selected = true; assert.equal(receiptDraftChanged(first), true);
});

test('native complete report URLs keep accounting history scope and never limit export to a display page', async () => {
  const { materialReportPath } = await adapter;
  const path = materialReportPath('requests', { requestId: 101, version: 'original', page: '3', pageSize: '10', ignored: 'private' });
  assert.equal(path, '/api/materials/export.xlsx?type=requests&version=original&requestId=101');
  assert.throws(() => materialReportPath('requests', { requestId: '../1' }), /编号/);
  assert.throws(() => materialReportPath('requests', { version: 'latest' }), /版本/);
  assert.throws(() => materialReportPath('stock'), /类型/);
});

test('native workbench keeps complete current draft and original reports distinct from fixed snapshot Excel', async () => {
  const saved = order([]); saved.status = 'draft'; saved.revision = 0;
  const harness = await mountWorkbench({ pathname: '/materials/requests/101/workbench', record: saved });
  try {
    await harness.state.downloadReport('current'); await harness.state.downloadReport('original');
    assert.equal(harness.downloads.length, 1, 'current full workbook is available even before submission');
    assert.equal(harness.downloads[0].path, '/api/materials/export.xlsx?type=requests&version=current&requestId=101');
    harness.state.record.value.revision = 2;
    await harness.state.downloadReport('original'); await harness.state.downloadReport('snapshot');
    assert.equal(harness.downloads[1].path, '/api/materials/export.xlsx?type=requests&version=original&requestId=101');
    assert.equal(harness.downloads[2].path, '/api/materials/requests/101/snapshot/export.xlsx?revision=2');
  } finally { harness.stop(); }
});

test('native list export uses applied route filters rather than unsubmitted search fields', async () => {
  const harness = await mountWorkflow({ kind: 'acceptance', query: { q: '合成已查询', status: 'partial', from: '2026-11-01', to: '2026-11-14', page: '2', pageSize: '20' } });
  try {
    harness.state.form.q = '合成未查询输入'; harness.state.form.status = 'done';
    await harness.state.exportList();
    const url = new URL(harness.downloads[0].path, 'http://labos.invalid');
    assert.equal(url.pathname, '/api/materials/export.xlsx'); assert.equal(url.searchParams.get('type'), 'requests');
    assert.equal(url.searchParams.get('q'), '合成已查询'); assert.equal(url.searchParams.get('status'), 'submitted');
    assert.equal(url.searchParams.get('acceptanceStatus'), 'partial'); assert.equal(url.searchParams.get('from'), '2026-11-01');
    assert.equal(url.searchParams.get('to'), '2026-11-14'); assert.equal(url.searchParams.has('page'), false); assert.equal(url.searchParams.has('pageSize'), false);
  } finally { harness.stop(); }
});

test('native global acceptance history uses real server pages and carries exact event context to its source workbench', async () => {
  const event = { id: 71, requestId: 101, itemId: 11, requestRevision: 1, type: 'acceptance', qtyM: 1000, snapshot: { name: '合成物资' } };
  const harness = await mountWorkflow({ kind: 'acceptance', query: { view: 'events', page: '2', pageSize: '20', q: '不支持的条件' },
    handle: url => url.startsWith('/api/materials/receipts?') ? { items: [event], total: 45 } : undefined });
  try {
    assert.equal(harness.calls[0], '/api/materials/receipts?page=2&pageSize=20');
    assert.equal(harness.state.eventsMode.value, true); assert.equal(harness.state.rows.value[0].id, 71); assert.equal(harness.state.total.value, 45);
    harness.state.changePage(3); await harness.settle();
    assert.equal(harness.calls.at(-1), '/api/materials/receipts?page=3&pageSize=20');
    await harness.state.exportList(); assert.equal(harness.downloads.length, 0, 'unsupported global event filtering/export is not invented');
    harness.state.openEventWorkbench(event);
    assert.deepEqual(harness.navigations.at(-1), { path: '/materials/acceptance/101/workbench', query: { view: 'events', page: '3', pageSize: '20', eventId: '71', eventItemId: '11' } });
  } finally { harness.stop(); }
});

test('native history deep link re-reads the exact source event before offering an explicit reversal', async () => {
  const event = { id: 71, requestId: 101, itemId: 11, type: 'acceptance', qtyM: 1000, reversed: false };
  const harness = await mountWorkbench({ query: { view: 'events', eventId: '71', eventItemId: '11' }, handle: ({ url }) => {
    if (url.startsWith('/api/materials/receipts?')) return { items: [event], total: 1 };
  } });
  try {
    assert.equal(harness.state.eventDetail.value.id, 71); assert.equal(harness.state.tab.value, 'events'); assert.equal(harness.state.editor.value, null);
    assert.ok(harness.calls.some(call => call.url.includes('requestId=101&itemId=11&page=1&pageSize=200')));
    harness.state.reverseSelectedEvent();
    assert.equal(harness.state.editor.value.mode, 'reverse'); assert.equal(harness.state.editor.value.source.id, 71);
    assert.equal(harness.state.editor.value.requestVersion, 4); assert.equal(harness.state.editor.value.itemVersion, 7);
    assert.equal(harness.calls.filter(call => call.method === 'POST').length, 0, 'visiting history or choosing reversal never writes without the reason/confirmation step');
  } finally { harness.stop(); }
});

test('native receipt mapping retains versions, partial quantity, manufacturers, reasons and catalog identity', async () => {
  const { receiptDraft, receiptBody } = await adapter;
  const row = receiptDraft(item(), '2026-11-14'); Object.assign(row, { quantity: '6', amount: '25.55', rejectedQuantity: '1', rejectedReason: '合成破损', batch: 'LOT-A', expiryDate: '2028-01-01', location: '柜A' });
  const body = receiptBody(item(), row);
  assert.equal(body.itemId, 11); assert.equal(body.itemVersion, 7); assert.equal(body.quantity, '6'); assert.equal(body.amount, '25.55');
  assert.equal(body.rejectedQuantity, '1'); assert.equal(body.rejectedReason, '合成破损'); assert.equal(body.date, '2026-11-14');
  assert.equal(body.manufacturer, '合成厂家'); assert.equal(body.location, '柜A'); assert.equal(body.batch, 'LOT-A');
  assert.equal(Object.hasOwn(body, 'catalogId'), false, 'already-linked material identity is not reassigned');
  assert.throws(() => receiptBody({ ...item(), warehouse: 'OTHER' }, row), /身份/);
});

test('native receipts enforce zero amount, rejection and real manufacturer requirements', async () => {
  const { receiptDraft, receiptBody } = await adapter;
  const row = receiptDraft(item()); row.amount = '0';
  assert.throws(() => receiptBody(item(), row), /零金额/); row.zeroAmountReason = '合成赠送';
  row.manufacturer = '另一厂家'; assert.throws(() => receiptBody(item(), row), /厂家差异/); row.differenceReason = '合成替代';
  assert.equal(receiptBody(item(), row).differenceReason, '合成替代');
  row.manufacturerStatus = 'unknown'; assert.throws(() => receiptBody(item(), row), /未标明/); row.manufacturerReason = '合成标签缺失';
  assert.equal(receiptBody(item(), row).manufacturer, '');
  Object.assign(row, { quantity: '0', rejectedQuantity: '2', rejectedReason: '' }); assert.throws(() => receiptBody(item(), row), /拒收原因/);
  row.rejectedReason = '合成破损'; row.amount = '1'; assert.throws(() => receiptBody(item(), row), /仅拒收/);
  row.amount = '0'; assert.equal(receiptBody(item(), row).quantity, '0');
  row.quantity = '9'; assert.throws(() => receiptBody(item(), row), /剩余/);
});

test('native acceptance supports in-transaction new catalog without inventing an author', async () => {
  const { receiptDraft, receiptBody } = await adapter;
  const unlinked = { ...item(), catalogId: null }, row = receiptDraft(unlinked); Object.assign(row, { catalogId: 'new', amount: '20' });
  const body = receiptBody(unlinked, row);
  assert.equal(body.newCatalog.name, unlinked.name); assert.equal(body.newCatalog.trackingMode, 'unit');
  assert.equal(body.newCatalog.categoryId, 2); assert.equal(Object.hasOwn(body, 'authorId'), false);
  row.quantity = '1.5'; assert.throws(() => receiptBody(unlinked, row), /整数/);
  row.newTrackingMode = 'quantity'; assert.equal(receiptBody(unlinked, row).quantity, '1.5');
});

test('native batch and issue retries preserve exact serialized body and idempotency key', async () => {
  const { workOperation, sendWorkOperation } = await adapter;
  const original = { version: 3, items: [{ itemId: 11, itemVersion: 7, quantity: '2', amount: '3.10', locationVersion: 4 }] };
  const operation = workOperation('/api/materials/requests/1/receipts/batch', original, true), calls = [];
  const send = async (url, options) => { calls.push({ url, ...options }); if (calls.length === 1) throw Object.assign(new Error('合成响应丢失'), { uncertain: true }); return { arrivalId: 71 }; };
  await assert.rejects(sendWorkOperation(operation, send)); assert.equal(operation.uncertain, true); assert.equal(operation.busy, false);
  original.items[0].amount = '999';
  assert.deepEqual(await sendWorkOperation(operation, send), { arrivalId: 71 });
  assert.equal(calls[0].body, calls[1].body); const body = JSON.parse(calls[1].body);
  assert.ok(body.requestIdempotencyKey); assert.equal(body.items[0].amount, '3.10'); assert.equal(body.items[0].locationVersion, 4);
  assert.equal(operation.uncertain, false);
});

test('native non-idempotent create and attachment results cannot be blindly resubmitted', async () => {
  const { workOperation, sendWorkOperation } = await adapter;
  for (const route of ['/api/materials/requests', '/api/materials/requests/1/items', '/api/materials/requests/1/attachments']) {
    let calls = 0; const operation = workOperation(route, { title: '合成' });
    const send = async () => { calls++; throw Object.assign(new Error('合成未知结果'), { uncertain: true }); };
    await assert.rejects(sendWorkOperation(operation, send));
    await assert.rejects(sendWorkOperation(operation, send), /不能重复提交/); assert.equal(calls, 1);
    assert.equal(Object.hasOwn(JSON.parse(operation.body), 'requestIdempotencyKey'), false);
  }
});

test('native operation lock covers repeated submission before the first response', async () => {
  const { workOperation, sendWorkOperation } = await adapter;
  let release, calls = 0; const operation = workOperation('/api/materials/issues/1/issue', { version: 3, unitCodes: ['S1'] }, true);
  const send = () => { calls++; return new Promise(resolve => { release = resolve; }); };
  const pending = sendWorkOperation(operation, send);
  await assert.rejects(sendWorkOperation(operation, send), /提交中/); assert.equal(calls, 1);
  release({ issue: { id: 1, status: 'issued' } }); await pending; assert.equal(operation.busy, false);
});

test('native unit issue requires exact nonduplicated physical pieces and complete batch identity', async () => {
  const { issueUnitCodes, stockIdentity, stockIdentityKey } = await adapter;
  assert.deepEqual(issueUnitCodes('S1\nS2', 2000), ['S1', 'S2']);
  assert.throws(() => issueUnitCodes('S1 S1', 2000), /重复/); assert.throws(() => issueUnitCodes('S1', 2000), /申请数量/);
  const identity = stockIdentity({ catalogId: '5', regionId: '3', warehouse: 'MAIN', batch: 'LOT-A', expiryDate: '2028-01-01' });
  assert.deepEqual(identity, { catalogId: 5, regionId: 3, warehouse: 'MAIN', batch: 'LOT-A', expiryDate: '2028-01-01' });
  assert.notEqual(stockIdentityKey(identity), stockIdentityKey({ ...identity, expiryDate: '2029-01-01' }));
});

test('native arrival files preserve per-file and group format and size contracts', async () => {
  const { validateArrivalFiles } = await adapter;
  const pdf = { name: '合成清单.pdf', type: 'application/pdf', size: 1024 };
  assert.doesNotThrow(() => validateArrivalFiles([pdf]));
  assert.throws(() => validateArrivalFiles([])); assert.throws(() => validateArrivalFiles(Array.from({ length: 11 }, () => pdf)));
  assert.throws(() => validateArrivalFiles([{ ...pdf, type: 'image/png' }]));
  assert.throws(() => validateArrivalFiles([{ ...pdf, size: 6 * 1024 * 1024 }]));
  assert.throws(() => validateArrivalFiles(Array.from({ length: 4 }, () => ({ ...pdf, size: 4 * 1024 * 1024 }))));
});

test('native workflow Vue templates compile without embedding or loading the legacy application', () => {
  const { parse, compileTemplate, compileScript } = require('../frontend/node_modules/@vue/compiler-sfc');
  for (const filename of ['workbench.vue', 'request-original.vue', 'workflow.vue']) {
    const file = path.join(root, 'frontend/src/views/materials', filename), content = fs.readFileSync(file, 'utf8');
    const parsed = parse(content, { filename: file }); assert.deepEqual(parsed.errors, []);
    const compiled = compileTemplate({ source: parsed.descriptor.template.content, filename: file, id: 'native-workflow', compilerOptions: { expressionPlugins: ['typescript'] } });
    assert.deepEqual(compiled.errors, []); assert.ok(compileScript(parsed.descriptor, { id: 'native-workflow' }).content);
    assert.doesNotMatch(content, /<iframe|MaterialWorkflow|MaterialOriginal\.|window\.MaterialScanner|src=["'][^"']*(?:app|material)\.js|innerHTML/);
  }
});

test('native acceptance scanner deep link prefills only its line without silently selecting it', async () => {
  const harness = await mountWorkbench({ query: { itemId: '12', batch: 'SYNTHETIC-LOT', expiryDate: '2028-01-01' },
    record: order([item(), { ...item(), id: 12 }]), handle: ({ url }) => {
      if (url.startsWith('/api/materials/categories?')) {
        const page = Number(new URL(url, 'http://test.local').searchParams.get('page'));
        return { items: page === 1 ? Array.from({ length: 200 }, (_, i) => ({ id: i + 1, name: '合成分类' })) : [{ id: 201, name: '合成末分类' }], total: 201 };
      }
    } });
  try {
    const { state } = harness;
    assert.equal(state.error.value, ''); assert.equal(state.categories.value.length, 201);
    assert.equal(state.drafts[11].batch, ''); assert.equal(state.drafts[12].batch, 'SYNTHETIC-LOT');
    assert.equal(state.drafts[12].expiryDate, '2028-01-01'); assert.equal(state.drafts[12].expanded, true);
    assert.equal(state.selectedItems.value.length, 0); assert.equal(harness.guard.dirty.value, true);
  } finally { harness.stop(); }
});

test('native request creation reopens continuous editing after loading and clears facts for the next line', async () => {
  const saved = order([]); saved.status = 'draft'; saved.version = 1; saved.revision = 0;
  const harness = await mountWorkbench({ pathname: '/materials/requests/new/workbench', record: saved, handle: ({ url, method, json }) => {
    if (url === '/api/materials/requests' && method === 'POST') return structuredClone(saved);
    if (url === '/api/materials/requests/101/items' && method === 'POST') { saved.items.push({ ...item(), name: json.name }); saved.version++; return structuredClone(saved); }
  } });
  try {
    const { state } = harness;
    Object.assign(state.editor.value.data, { title: '合成新单', description: '合成说明' }); state.dirty.value = true;
    await state.saveEditor(false); await harness.settle();
    assert.equal(state.editor.value?.mode, 'item', 'creation reaches the first row editor after the route load lock is released');
    assert.equal(harness.route.query.addItem, undefined, 'the new-workbench intent is consumed, not replayed by later refreshes');
    Object.assign(state.defaults, { regionId: 3, warehouse: 'MAIN' });
    Object.assign(state.editor.value.data, { name: '合成新增物资', spec: '250 mL', unit: '瓶', categoryId: 2, regionId: 3, warehouse: 'MAIN', quantity: '2', manufacturer: '合成厂家', purpose: '合成用途' });
    await state.saveEditor(true);
    const write = harness.calls.find(call => call.url.endsWith('/items') && call.method === 'POST');
    assert.equal(write.json.requestVersion, 1); assert.equal(write.json.quantity, '2'); assert.equal(Object.hasOwn(write.json, 'authorId'), false);
    assert.equal(state.editor.value.mode, 'item'); assert.equal(state.editor.value.requestVersion, 2);
    for (const key of ['name', 'spec', 'unit', 'quantity', 'manufacturer', 'purpose', 'catalogId']) assert.equal(state.editor.value.data[key], '');
    assert.equal(state.editor.value.data.regionId, 3); assert.equal(state.editor.value.data.warehouse, 'MAIN');
  } finally { harness.stop(); }
});

test('native continuous editing survives the shell replacing a path-keyed workbench instance', async () => {
  const saved = order([]); saved.status = 'draft'; saved.version = 1; saved.revision = 0;
  const harness = await mountWorkbench({ pathname: '/materials/requests/101/workbench', query: { status: 'draft', addItem: '1' }, record: saved });
  try {
    assert.equal(harness.state.editor.value?.mode, 'item', 'a fresh component reads the one-time route intent without the old instance');
    assert.deepEqual(harness.route.query, { status: 'draft' }, 'consuming the intent preserves the return-list filters');
    await harness.state.load();
    assert.equal(harness.state.editor.value, null, 'ordinary reload does not unexpectedly reopen the first-row editor');
  } finally { harness.stop(); }
});

test('native acceptance submits selected rows once and secondary arrival read failure remains a saved success', async () => {
  const saved = order([item(), { ...item(), id: 12 }]);
  const harness = await mountWorkbench({ record: saved, handle: ({ url, method, json }) => {
    if (url.startsWith('/api/materials/stock/batches?')) return { items: [{ ...item(), batch: 'LOT-A', expiryDate: '2028-01-01', location: '合成柜A', locationVersion: 9 }] };
    if (url.endsWith('/receipts/batch') && method === 'POST') { saved.items[0].remainingQtyM -= 4000; saved.version++; return { request: structuredClone(saved), arrivalId: 71 }; }
    if (url === '/api/materials/arrivals/71/documents') throw new Error('合成后续GET失败');
  } });
  try {
    const { state } = harness;
    Object.assign(state.drafts[11], { selected: true, quantity: '4', amount: '12.34', batch: 'LOT-A', expiryDate: '2028-01-01' });
    state.drafts[12].amount = '99';
    await state.receiveSelected();
    const writes = harness.calls.filter(call => call.url.endsWith('/receipts/batch'));
    assert.equal(writes.length, 1); assert.equal(writes[0].json.version, 4); assert.equal(writes[0].json.items.length, 1);
    assert.equal(writes[0].json.items[0].itemVersion, 7); assert.equal(writes[0].json.items[0].locationVersion, 9);
    assert.equal(writes[0].json.items[0].location, '合成柜A'); assert.ok(writes[0].json.requestIdempotencyKey);
    assert.equal(state.uncertain.value, false); assert.equal(state.error.value, ''); assert.match(state.message.value, /成功入账/);
    assert.match(state.refreshError.value, /操作已保存.*读取失败/); assert.equal(state.drafts[12].amount, '99');
    assert.equal(harness.guard.dirty.value, true, 'another unsubmitted edited row remains dirty after the selected batch succeeds');
  } finally { harness.stop(); }
});

test('native workbench unknown acceptance freezes alternate saves and retries exact original facts', async () => {
  let writes = 0;
  const harness = await mountWorkbench({ handle: ({ url, method }) => {
    if (url.startsWith('/api/materials/stock/batches?')) return { items: [{ ...item(), locationVersion: 3 }] };
    if (url.endsWith('/receipts/batch') && method === 'POST') { if (++writes === 1) throw Object.assign(new Error('合成响应丢失'), { uncertain: true }); return { request: order() }; }
  } });
  try {
    const { state } = harness;
    Object.assign(state.drafts[11], { selected: true, quantity: '2', amount: '5.25' });
    await state.receiveSelected(); assert.equal(harness.guard.uncertain.value, true);
    state.openEditor('close', state.record.value.items[0]); assert.equal(state.editor.value, null);
    await state.receiveSelected(); assert.equal(writes, 1);
    state.drafts[11].amount = '88'; await state.retry();
    const calls = harness.calls.filter(call => call.url.endsWith('/receipts/batch'));
    assert.equal(calls[0].body, calls[1].body); assert.equal(calls[1].json.items[0].amount, '5.25'); assert.equal(state.uncertain.value, false);
  } finally { harness.stop(); }
});

test('native attachment editor freezes its actual receipt owner and unknown non-idempotent writes cannot recur', async () => {
  for (const unknown of [false, true]) {
    const harness = await mountWorkbench({ handle: ({ url, method }) => {
      if (/\/attachments$/.test(url) && !method) return { items: [] };
      if (url === '/api/materials/receipts/90/attachments' && method === 'POST') {
        if (unknown) throw Object.assign(new Error('合成附件响应丢失'), { uncertain: true });
        return { attachment: { id: 1 } };
      }
    } });
    try {
      const { state } = harness;
      await state.openAttachments('receipt', 90); state.openEditor('attachment');
      state.editor.value.data.reason = '合成验收附件'; state.attachmentFile.value = { name: '合成附件.pdf', type: 'application/pdf', size: 100 };
      await state.openAttachments('request', 101); await state.saveEditor(false);
      const write = harness.calls.find(call => call.method === 'POST');
      assert.equal(write.url, '/api/materials/receipts/90/attachments'); assert.equal(write.json.reason, '合成验收附件');
      assert.equal(Object.hasOwn(write.json, 'requestVersion'), false); assert.equal(Object.hasOwn(write.json, 'requestIdempotencyKey'), false);
      if (unknown) {
        assert.equal(state.uncertain.value, true); await state.saveEditor(false); await state.retry(); state.openEditor('header');
        assert.equal(state.editor.value.mode, 'attachment'); assert.equal(harness.calls.filter(call => call.method === 'POST').length, 1);
      } else assert.equal(state.editor.value, null);
    } finally { harness.stop(); }
  }
});

test('native arrival documents retain pending files on same-arrival reopen and bind upload to the chosen arrival', async () => {
  const harness = await mountWorkbench({ handle: ({ url, method }) => {
    const id = /^\/api\/materials\/arrivals\/(\d+)\/documents$/.exec(url)?.[1];
    if (id) return { arrival: { id: Number(id), requestId: 101 }, version: method === 'POST' ? 2 : Number(id) === 71 ? 1 : 0, versions: [] };
  } });
  try {
    const { state } = harness, file = { name: '合成清单.pdf', type: 'application/pdf', size: 100 };
    await state.openArrival(71); state.arrivalFiles.value = [file]; state.arrivalReason.value = '合成替换原因';
    await state.openArrival(71); assert.equal(state.arrivalFiles.value[0].name, file.name); assert.equal(state.arrivalReason.value, '合成替换原因');
    global.window.confirm = () => false; await state.openArrival(72); assert.equal(state.arrivalData.value.arrival.id, 71);
    global.window.confirm = () => true; await state.openArrival(72); assert.equal(state.arrivalFiles.value.length, 0);
    state.arrivalFiles.value = [file]; await state.saveArrival();
    const write = harness.calls.find(call => call.method === 'POST');
    assert.equal(write.url, '/api/materials/arrivals/72/documents'); assert.equal(write.json.version, 0); assert.equal(write.json.reason, '');
    assert.equal(write.json.files[0].name, file.name); assert.equal(state.arrivalFiles.value.length, 0); assert.match(state.message.value, /库存未重复记账/);
  } finally { harness.stop(); }
});

test('native piece scanner rejects duplicate and wrong-batch pieces before exact actual issue submission', async () => {
  const issue = { ...item(), id: 77, qtyM: 2000, version: 3, status: 'pending', batch: 'LOT-A', expiryDate: '2028-01-01', canIssue: true };
  let code = 'S1', expiry = issue.expiryDate;
  const harness = await mountWorkbench({ pathname: '/materials/issues/77/workbench', handle: ({ url, method }) => {
    if (url === '/api/materials/issues/77' && !method) return { issue: structuredClone(issue) };
    if (url === '/api/materials/scan/resolve') return { kind: 'unit', unit: { ...issue, code, expiryDate: expiry, status: 'in_stock' } };
    if (url === '/api/materials/issues/77/issue') return { issue: { ...issue, status: 'issued' } };
  } });
  try {
    const { state } = harness;
    state.openEditor('issue'); state.openIssueScanner(); await state.scanIssueUnit('S1'); assert.equal(state.editor.value.data.unitCodes, 'S1');
    state.openIssueScanner(); await state.scanIssueUnit('S1'); assert.match(state.error.value, /重复扫描/);
    code = 'S2'; expiry = '2029-01-01'; state.openIssueScanner(); await state.scanIssueUnit('S2'); assert.match(state.error.value, /有效期.*不一致/);
    assert.equal(state.editor.value.data.unitCodes, 'S1');
    expiry = issue.expiryDate; state.openIssueScanner(); await state.scanIssueUnit('S2'); await state.saveEditor(false);
    const write = harness.calls.find(call => call.url === '/api/materials/issues/77/issue');
    assert.deepEqual(write.json.unitCodes, ['S1', 'S2']); assert.equal(write.json.version, 3); assert.ok(write.json.requestIdempotencyKey);
    assert.equal(state.record.value.status, 'issued'); assert.match(state.message.value, /实际发放已成功记账/);
  } finally { harness.stop(); }
});

test('native issue application uses canonical whole-batch balance rather than manufacturer fragments', async () => {
  const batch = { ...item(), catalogId: 5, qtyM: 6000, batch: 'LOT-A', expiryDate: '2028-01-01' };
  const identity = { catalogId: '5', regionId: '3', warehouse: 'MAIN', batch: 'LOT-A', expiryDate: '2028-01-01' };
  const harness = await mountWorkbench({ pathname: '/materials/issues/new/workbench', query: identity, handle: ({ url, method, json }) => {
    if (url.startsWith('/api/materials/stock/batches?')) {
      const params = new URL(url, 'http://test.local').searchParams;
      assert.equal(params.has('detail'), false, 'detail=1 returns manufacturer fragments and must not drive whole-batch issuing');
      for (const [key, value] of Object.entries(identity)) assert.equal(params.get(key), value, 'a complete batch route preserves ' + key);
      return { items: [batch], total: 1 };
    }
    if (url === '/api/materials/issues' && method === 'POST') return { issue: { ...batch, id: 77, qtyM: 5000, status: 'pending' } };
    if (url === '/api/materials/issues/77') return { issue: { ...batch, id: 77, qtyM: 5000, status: 'pending' } };
  } });
  try {
    const { state } = harness;
    assert.equal(state.batches.value.length, 1); assert.equal(state.selectedBatch.value.qtyM, 6000);
    Object.assign(state.editor.value.data, { quantity: '5', purpose: '合成跨厂家批次领用' });
    await state.saveEditor(false); await harness.settle();
    const write = harness.calls.find(call => call.url === '/api/materials/issues' && call.method === 'POST');
    assert.equal(write.json.quantity, '5'); assert.equal(write.json.catalogId, 5); assert.equal(write.json.batch, 'LOT-A');
    assert.equal(Object.hasOwn(write.json, 'manufacturer'), false); assert.equal(Object.hasOwn(write.json, 'unitCodes'), false);
  } finally { harness.stop(); }
});

test('native catalog-code issue route filters to its catalog but requires choosing the actual physical batch', async () => {
  const batches = [{ ...item(), qtyM: 2000, batch: 'LOT-A', expiryDate: '2028-01-01' }, { ...item(), qtyM: 3000, regionId: 4, batch: 'LOT-B', expiryDate: '2029-01-01' }];
  const harness = await mountWorkbench({ pathname: '/materials/issues/new/workbench', query: { catalogId: '5' }, handle: ({ url }) => {
    if (url.startsWith('/api/materials/stock/batches?')) {
      const params = new URL(url, 'http://test.local').searchParams;
      assert.equal(params.get('catalogId'), '5');
      for (const key of ['regionId', 'warehouse', 'batch', 'expiryDate', 'detail']) assert.equal(params.has(key), false);
      return { items: [...batches, { ...batches[0], qtyM: 0 }], total: 3 };
    }
  } });
  try {
    assert.equal(harness.state.batches.value.length, 2); assert.equal(harness.state.editor.value.mode, 'issue-create');
    assert.equal(harness.state.selectedBatch.value, undefined, 'a catalog barcode does not identify one of its regions or batches');
    Object.assign(harness.state.editor.value.data, { quantity: '1', purpose: '合成目录码领用' });
    await harness.state.saveEditor(false);
    assert.match(harness.state.error.value, /请选择真实库存批次/);
    assert.equal(harness.calls.filter(call => call.method === 'POST').length, 0);
  } finally { harness.stop(); }
});

test('native catalog-code issue route rejects invalid catalog IDs before querying stock', async () => {
  const harness = await mountWorkbench({ pathname: '/materials/issues/new/workbench', query: { catalogId: '../5' } });
  try {
    assert.match(harness.state.error.value, /业务编号无效/);
    assert.equal(harness.calls.some(call => call.url.startsWith('/api/materials/stock/batches?')), false);
  } finally { harness.stop(); }
});
