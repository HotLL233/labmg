'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { createRequire, stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');
const root = path.resolve(__dirname, '..');
const read = relative => fs.readFileSync(path.join(root, relative), 'utf8');
const moduleUrl = code => 'data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(code)).toString('base64');
const clientUrl = moduleUrl(read('frontend/src/api/labos-client.ts'));
const materialsUrl = moduleUrl(read('frontend/src/api/materials.ts').replace(/(['"])\.\/labos-client\1/g, JSON.stringify(clientUrl)));
const tools = import(moduleUrl(read('frontend/src/api/material-tools.ts').replace(/(['"])\.\/labos-client\1/g, JSON.stringify(clientUrl)).replace(/(['"])\.\/materials\1/g, JSON.stringify(materialsUrl))));
const labels = import(moduleUrl(read('frontend/src/utils/material-labels.ts')));
const legacy = require('../src/public/material-labels');
const clone = value => JSON.parse(JSON.stringify(value));
const requireFrontend = createRequire(path.join(root, 'frontend/package.json'));
const syntheticCatalog = { id: 5, code: 'SYN-005', name: 'Synthetic material', spec: '500 mL', unit: 'bottle', active: true, categoryId: 2, trackingMode: 'unit', version: 2 };
const syntheticCapabilities = Object.fromEntries(['manageCatalog', 'manageCategories', 'manageRegions', 'manageLocation', 'initialize', 'adjustStock', 'viewAmount', 'export', 'createIssue', 'receive'].map(key => [key, true]));
let compiledTools;

function deferred() {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

async function mountTools({ mode = 'catalog', capabilities = syntheticCapabilities, handle, prepareFile } = {}) {
  const vue = requireFrontend('vue');
  const ts = requireFrontend('typescript');
  const { parse, compileScript } = requireFrontend('@vue/compiler-sfc');
  const route = vue.reactive({ path: '/materials/tools', fullPath: `/materials/tools?mode=${mode}`, query: { mode }, params: {} });
  const calls = [], unmounts = [], navigations = [];
  const request = async (url, options = {}) => {
    const call = { url, ...options, json: options.body ? JSON.parse(options.body) : null }; calls.push(call);
    const overridden = await handle?.(call);
    if (overridden !== undefined) return overridden;
    const pathname = url.split('?')[0];
    if (pathname === '/api/materials/meta') return { capabilities, warehouses: [{ code: 'MAIN', name: 'Synthetic warehouse' }] };
    if (pathname === '/api/materials/categories') return { items: [{ id: 2, name: 'Synthetic category' }], total: 1 };
    if (pathname === '/api/materials/regions') return { items: [{ id: 3, name: 'Synthetic region' }], total: 1 };
    if (pathname === '/api/materials/catalog') return { items: [clone(syntheticCatalog)], total: 1 };
    if (pathname === '/api/materials/storage-places') return { items: [], total: 0 };
    if (['/api/materials/stock/batches', '/api/materials/stock/units', '/api/materials/stock/movements'].includes(pathname)) return { items: [], total: 0 };
    throw new Error(`Uncovered synthetic API: ${options.method || 'GET'} ${url}`);
  };
  function evaluate(code, mocks) {
    const module = { exports: {} };
    const js = ts.transpileModule(code, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
    new Function('require', 'module', 'exports', js)(name => {
      if (Object.hasOwn(mocks, name)) return mocks[name];
      throw new Error(`Uncovered module: ${name}`);
    }, module, module.exports);
    return module.exports;
  }
  const originalClient = await import(clientUrl);
  const client = { ...originalClient, request };
  const materials = evaluate(read('frontend/src/api/materials.ts'), { './labos-client': client });
  const helpers = evaluate(read('frontend/src/api/material-tools.ts'), { './labos-client': client, './materials': materials });
  if (!compiledTools) {
    const filename = path.join(root, 'frontend/src/views/materials/tools.vue');
    compiledTools = compileScript(parse(read('frontend/src/views/materials/tools.vue'), { filename }).descriptor, { id: 'tools-harness' }).content;
  }
  function navigate(target) { navigations.push(target); return Promise.resolve(); }
  let guard;
  const component = evaluate(compiledTools, {
    vue: { ...vue, onBeforeUnmount: callback => unmounts.push(callback) },
    'vue-router': { useRoute: () => route, useRouter: () => ({ push: navigate, replace: navigate }) },
    '@element-plus/icons-vue': {}, '@/components/core/tables/art-table/index.vue': {}, '@/components/labos/MaterialScanner.vue': {}, '@/components/labos/MaterialLabels.vue': {},
    '@/api/labos-client': client, '@/api/materials': materials,
    '@/api/material-tools': { ...helpers, ...(prepareFile ? { materialFile: prepareFile } : {}) },
    '@/composables/useUnsavedChanges': { useUnsavedChanges: state => { guard = state; return { canLeave: () => !state.busy.value && !state.uncertain.value }; } }
  }).default;
  const previousWindow = globalThis.window;
  globalThis.window = { confirm: () => true };
  const scope = vue.effectScope(), state = scope.run(() => component.setup({}, { expose: () => {} }));
  const settle = async () => {
    for (let i = 0; i < 30; i++) { await new Promise(resolve => setImmediate(resolve)); if (!state.loading.value) return; }
    throw new Error('Synthetic tools read did not settle.');
  };
  await settle();
  return { state, route, calls, guard, navigations, settle, unmount() { unmounts.forEach(callback => callback()); }, stop() { unmounts.forEach(callback => callback()); scope.stop(); if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; } };
}

test('native label defaults and archived physical templates preserve old calibration geometry', async () => {
  const { defaultLabel, validateLabel } = await labels;
  assert.deepEqual(defaultLabel, legacy.defaults);
  for (const rotation of [0, 90]) {
    const template = JSON.parse(read(`config/label-templates/label-38.5x30.5-${rotation}deg.json`));
    assert.deepEqual(validateLabel(template), legacy.validate(template));
    assert.equal(validateLabel(template).width, 38.5);
    assert.equal(validateLabel(template).height, 30.5);
  }
});

test('label migration removes the old 1D code and adds only a hidden unit field', async () => {
  const { defaultLabel, validateLabel, labelKey } = await labels;
  const template = clone(defaultLabel);
  delete template.rotation;
  template.offsetX = 1;
  template.elements = template.elements.filter(element => element.field !== 'unit');
  template.elements.push({ field: 'barcode', x: 2, y: 15, w: 44, h: 12, font: 8, show: true });
  const migrated = validateLabel(template);
  assert.deepEqual(migrated, legacy.validate(template));
  assert.equal(migrated.rotation, 0);
  assert.equal(migrated.offsetX, 1);
  assert.equal(migrated.elements.find(element => element.field === 'unit').show, false);
  assert.ok(!migrated.elements.some(element => element.field === 'barcode'));
  assert.equal(labelKey, 'labos.material-label.v1');
  template.elements.push(clone(template.elements.at(-1)));
  assert.throws(() => validateLabel(template), /重复/);
});

test('label validation rejects unsafe numbers, duplicate fields, clipping and undersize QR', async () => {
  const { defaultLabel, validateLabel } = await labels;
  for (const mutate of [
    value => { value.width = NaN; }, value => { value.height = Infinity; }, value => { value.offsetX = '0'; },
    value => { value.rotation = '90'; }, value => { value.rotation = 45; },
    value => { value.elements[0].field = '__proto__'; }, value => { value.elements[0].show = 'true'; },
    value => { value.elements[0].x = 59; }, value => { value.elements[0].font = 49; },
    value => { value.elements[0].field = value.elements[1].field; },
    value => { value.elements.find(element => element.field === 'qr').w = 11.9; }
  ]) { const value = clone(defaultLabel); mutate(value); assert.throws(() => validateLabel(value)); }
  const oldSmallQr = clone(defaultLabel);
  oldSmallQr.elements.find(element => element.field === 'qr').w = 11;
  assert.doesNotThrow(() => validateLabel(oldSmallQr, false));
  assert.throws(() => validateLabel(oldSmallQr), /至少12/);
});

test('resizing and paper-axis moves match old layouts at 0 and 90 degrees without changing source', async () => {
  const { defaultLabel, resizeLabel, moveLabel } = await labels;
  for (const [width, height] of [[60, 40], [38.5, 30.5], [40, 60]]) for (const rotation of [0, 90]) {
    const template = resizeLabel(clone(defaultLabel), width, height, rotation);
    assert.deepEqual(template, legacy.resize(clone(defaultLabel), width, height, rotation));
    const original = clone(template);
    for (const [offsetX, offsetY] of [[0, 0], [.5, -.5], [-.5, .5]]) {
      const calibrated = { ...clone(template), offsetX, offsetY };
      for (const [dx, dy] of [[.5, -.5], [1000, 1000], [-1000, -1000], [1000, -1000], [-1000, 1000]]) {
        assert.deepEqual(moveLabel(calibrated, 'qr', dx, dy), legacy.moveElement(calibrated, 'qr', dx, dy));
      }
    }
    assert.deepEqual(template, original);
  }
  assert.throws(() => moveLabel(defaultLabel, 'qr', Infinity, 0));
});

test('label batches retain original fixed codes and reject empty, repeated or oversized selections', async () => {
  const { labelRows } = await labels;
  const rows = [{ code: '000001', qrPayload: 'labos:unit:000001' }, { code: '000002', qrPayload: 'labos:unit:000002' }];
  assert.equal(labelRows(rows), rows);
  assert.equal(rows[0].code, '000001');
  for (const value of [[], [{ code: '' }], [{ code: '1' }, { code: '1' }], Array.from({ length: 1001 }, (_, index) => ({ code: String(index) }))]) assert.throws(() => labelRows(value));
});

test('material quantities use exact scaled integers up to the backend safe boundary', async () => {
  const { decimalInput, quantityMilli } = await tools;
  assert.equal(decimalInput('9007199254740.991', 3, 'quantity'), '9007199254740.991');
  assert.equal(quantityMilli('9007199254740.991'), BigInt(Number.MAX_SAFE_INTEGER));
  assert.equal(quantityMilli('1.001'), 1001n);
  assert.equal(quantityMilli('0001.01'), 1010n);
  assert.equal(decimalInput('0', 2, 'amount', true), '0');
  for (const value of ['9007199254740.992', '0', '-1', '1.0001', '1e3', 'Infinity', '', null]) assert.throws(() => decimalInput(value, 3, 'quantity'));
  assert.throws(() => decimalInput('90071992547409.92', 2, 'amount', true));
});

test('copying a reactive material row strips Proxy layers and retains version snapshots', async () => {
  const { copyMaterial, batchIdentity } = await tools;
  const requireFrontend = createRequire(path.join(root, 'frontend/package.json'));
  const { reactive } = requireFrontend('vue');
  const row = reactive({ id: 8, version: 7, rule: { template: 'UNIT-{SEQ}', version: 3 }, catalogId: 3, regionId: 4, warehouse: 'main', batch: '', expiryDate: '' });
  const copied = copyMaterial(row);
  assert.deepEqual(copied, JSON.parse(JSON.stringify(row)));
  copied.rule.version = 9;
  assert.equal(row.rule.version, 3);
  assert.equal(copied.version, 7);
  assert.deepEqual(batchIdentity(row), { catalogId: 3, regionId: 4, warehouse: 'main', batch: '', expiryDate: '' });
});

test('material writes retain the exact original idempotency body and never auto retry', async t => {
  const { writeMaterial } = await tools;
  const operation = { path: '/stock/adjustments', method: 'POST', body: { quantity: '1.001', requestIdempotencyKey: 'synthetic-fixed-key' }, idempotent: true };
  const calls = [];
  t.mock.method(globalThis, 'fetch', async (url, options) => { calls.push({ url, options }); throw Error('synthetic unknown response'); });
  await assert.rejects(writeMaterial(operation), error => error.uncertain === true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, '/api/materials/stock/adjustments');
  assert.deepEqual(JSON.parse(calls[0].options.body), operation.body);
});

test('native tools lock Excel preparation, keep files, and do not submit after unmount', async t => {
  const preparing = deferred(); let reads = 0;
  const mounted = await mountTools({ prepareFile: () => { reads++; return preparing.promise; } });
  t.after(() => mounted.stop());
  const { state, calls } = mounted;
  state.openImport(false); state.file.value = { name: 'synthetic.xlsx', size: 10 };
  const first = state.save();
  assert.equal(state.preparing.value, true); assert.equal(state.blocked.value, true); assert.equal(mounted.guard.busy.value, true);
  await state.save(); assert.equal(reads, 1); assert.equal(state.file.value.name, 'synthetic.xlsx');
  mounted.unmount(); preparing.resolve({ name: 'synthetic.xlsx', content: 'c3ludGhldGlj' }); await first;
  assert.equal(calls.filter(call => call.method === 'POST').length, 0);
});

test('native tools retain unknown adjustment body and retry only its original key', async t => {
  const { LabosError } = await import(clientUrl);
  let writes = 0;
  const mounted = await mountTools({ handle(call) {
    if (call.url === '/api/materials/stock/adjustments') {
      writes++;
      if (writes === 1) throw new LabosError('Synthetic network lost', 0, { uncertain: true });
      return { movement: { id: 19 } };
    }
  } });
  t.after(() => mounted.stop());
  const { state, calls } = mounted;
  state.openForm('adjustment', { catalogId: 5, regionId: 3, warehouse: 'MAIN', direction: 'increase', quantity: '2', amount: '10', date: '2026-11-14', reason: 'Synthetic correction', unitCodes: '' }, 'Synthetic adjustment');
  mounted.calls.length = 0;
  const operation = { path: '/stock/adjustments', method: 'POST', body: { quantity: '2', amount: '10', requestIdempotencyKey: 'synthetic-original-key' }, idempotent: true };
  await state.execute(operation);
  assert.equal(writes, 1);
  assert.equal(calls.length, 1);
  assert.equal(state.uncertain.value, true);
  assert.equal(state.formKind.value, 'adjustment'); assert.equal(state.form.quantity, '2');
  assert.deepEqual(clone(state.pending.value), operation);
  await state.save(); assert.equal(writes, 1);
  await state.retry(); assert.equal(writes, 2);
  const submissions = calls.filter(call => call.url === '/api/materials/stock/adjustments');
  assert.deepEqual(submissions[1].json, submissions[0].json);
  assert.equal(state.uncertain.value, false); assert.equal(state.formKind.value, '');
  assert.match(state.notice.value, /已保存/);
});

test('native tools hide amount columns and write actions from read-only capabilities', async t => {
  const mounted = await mountTools({ mode: 'batches', capabilities: {} }); t.after(() => mounted.stop());
  assert.equal(!!mounted.state.canCreate.value, false);
  assert.equal(!!mounted.state.documentWritable.value, false);
  assert.ok(!mounted.state.columns.value.some(column => column.prop === 'amountCents'));
  assert.equal(mounted.state.cap('manageCatalog'), false); assert.equal(mounted.state.cap('adjustStock'), false);
});

test('late location reads cannot overwrite a replacement opening-item form', async t => {
  const waiting = deferred();
  const mounted = await mountTools({ handle(call) {
    if (call.url.startsWith('/api/materials/stock/batches?')) return waiting.promise;
  } }); t.after(() => mounted.stop());
  const { state } = mounted;
  state.openingItem({ catalogId: 5, regionId: 3, warehouse: 'MAIN', batch: 'A', location: 'Old A' });
  const reading = state.readLocation();
  state.closeForm();
  state.openingItem({ catalogId: 6, regionId: 3, warehouse: 'MAIN', batch: 'B', location: 'New B' });
  waiting.resolve({ items: [{ batch: 'A', expiryDate: '', location: 'Fetched A', locationVersion: 7 }], total: 1 });
  await reading;
  assert.equal(state.form.catalogId, 6); assert.equal(state.form.location, 'New B');
  assert.notEqual(state.form.locationVersion, 7);
});

test('out-of-order barcode replies keep the newest code and catalog together', async t => {
  const first = deferred(), second = deferred();
  const mounted = await mountTools({ mode: 'scan', handle(call) {
    if (call.url === '/api/materials/scan/resolve') return call.json.code === 'A' ? first.promise : second.promise;
  } }); t.after(() => mounted.stop());
  const { state } = mounted;
  const a = state.resolve('A'), b = state.resolve('B');
  second.resolve({ kind: 'catalog', catalog: { id: 6, name: 'Newest B' } }); await b;
  first.resolve({ kind: 'catalog', catalog: { id: 5, name: 'Stale A' } }); await a;
  assert.equal(state.code.value, 'B'); assert.equal(state.scanResult.value.catalog.id, 6);
});

test('late all-label results do not print a superseded query group', async t => {
  const waiting = deferred(); let capture = false;
  const mounted = await mountTools({ mode: 'units', handle(call) {
    if (capture && call.url.startsWith('/api/materials/stock/units?')) return waiting.promise;
  } }); t.after(() => mounted.stop());
  const { state } = mounted;
  capture = true; const reading = state.allLabels(); capture = false;
  state.query.value = 'Newest group'; state.search(); await mounted.settle();
  waiting.resolve({ items: [{ id: 91, code: 'STALE-UNIT' }], total: 1 }); await reading;
  assert.equal(state.labelVisible.value, false); assert.equal(state.labelSelection.value.length, 0);
});

test('native scans preserve unit context and forbid repeated acceptance or issued-unit applications', async t => {
  const mounted = await mountTools({ mode: 'scan' }); t.after(() => mounted.stop());
  const { state, calls, navigations } = mounted;
  const unit = { code: '000001', status: 'in_stock', catalogId: 5, regionId: 3, warehouse: 'MAIN', batch: 'B', expiryDate: '2027-01-01', location: 'Shelf A' };
  state.scanResult.value = { kind: 'unit', catalog: syntheticCatalog, unit: clone(unit), batch: { ...unit, qtyM: 1000 } };
  calls.length = 0;
  await state.scanAcceptance();
  assert.equal(calls.length, 0); assert.match(state.error.value, /不能再次验收/);
  assert.equal(state.canScanIssue.value, true); state.scanIssue();
  assert.deepEqual(navigations.at(-1), { path: '/materials/issues/new/workbench', query: { catalogId: '5', regionId: '3', warehouse: 'MAIN', batch: 'B', expiryDate: '2027-01-01', unitCode: '000001' } });
  assert.ok(state.scanFacts.value.some(([key, value]) => key === '存放位置' && value === 'Shelf A'));
  for (const status of ['issued', 'void']) {
    state.scanResult.value.unit.status = status; const count = navigations.length;
    assert.equal(state.canScanIssue.value, false); state.scanIssue(); assert.equal(navigations.length, count);
  }
  state.scanResult.value = { kind: 'catalog', catalog: syntheticCatalog };
  state.scanIssue();
  assert.deepEqual(navigations.at(-1), { path: '/materials/issues/new/workbench', query: { catalogId: '5' } });
  state.scanResult.value = { kind: 'stock', catalog: syntheticCatalog, batch: { ...unit, qtyM: 0 } };
  assert.equal(state.canScanIssue.value, false);
});

test('native unit adjustment preserves all 1000 maximum-length codes and rejects a 1001st scan', async t => {
  const mounted = await mountTools(); t.after(() => mounted.stop());
  const { state } = mounted;
  const codes = Array.from({ length: 1000 }, (_, index) => String(index).padStart(128, '0'));
  state.openForm('adjustment', { catalogId: 5, regionId: 3, warehouse: 'MAIN', direction: 'decrease', quantity: '1000', amount: '0', date: '2026-11-14', reason: 'Synthetic correction', unitCodes: codes.join('\n') }, 'Synthetic adjustment');
  assert.equal(state.form.unitCodes.length, 128999);
  assert.equal(state.fields.value.find(field => field.key === 'unitCodes').max, 128999);
  const operation = await state.operation(); assert.deepEqual(operation.body.unitCodes, codes);
  state.unitScanning.value = true; await state.scanned('NEW-CODE-1001');
  assert.equal(state.form.unitCodes.split('\n').length, 1000); assert.match(state.formError.value, /1000/);
  state.form.unitCodes += '\nNEW-CODE-1001'; state.form.quantity = '1001';
  await assert.rejects(state.operation(), /1000/);
});

test('native label actions apply pending paper, reject invalid output and preserve print range', async t => {
  const vue = requireFrontend('vue'), ts = requireFrontend('typescript');
  const { parse, compileScript } = requireFrontend('@vue/compiler-sfc');
  const source = compileScript(parse(read('frontend/src/components/labos/MaterialLabels.vue')).descriptor, { id: 'label-guard-harness' }).content;
  const module = { exports: {} }; let guard;
  const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const helpers = await labels;
  new Function('require', 'module', 'exports', js)(name => ({
    vue: { ...vue, onBeforeUnmount: () => {} }, '@element-plus/icons-vue': {}, 'qrcode.vue': {},
    '@/utils/material-labels': helpers, '@/composables/useUnsavedChanges': { useUnsavedChanges: value => { guard = value; } }
  })[name], module, module.exports);
  const previousWindow = globalThis.window, previousStorage = globalThis.localStorage, previousDocument = globalThis.document;
  const saved = new Map(), exported = []; let opens = 0, downloads = 0;
  globalThis.window = { confirm: () => false, open: () => { opens++; return null; } };
  globalThis.localStorage = { getItem: key => saved.get(key) || null, setItem: (key, value) => saved.set(key, value) };
  globalThis.document = { createElement: () => ({ click: () => { downloads++; } }) };
  t.mock.method(URL, 'createObjectURL', blob => { exported.push(blob); return 'blob:synthetic-label'; });
  t.mock.method(URL, 'revokeObjectURL', () => {});
  t.mock.method(globalThis, 'setTimeout', () => 0);
  const scope = vue.effectScope();
  t.after(() => { scope.stop(); if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; if (previousStorage === undefined) delete globalThis.localStorage; else globalThis.localStorage = previousStorage; if (previousDocument === undefined) delete globalThis.document; else globalThis.document = previousDocument; });
  let exposed;
  const state = scope.run(() => module.exports.default.setup({ rows: [{ code: 'A' }, { code: 'B' }, { code: 'C' }] }, { expose: value => { exposed = value; } }));
  assert.equal(state.from.value, 1); assert.equal(state.to.value, 3); assert.equal(exposed.confirmClose(), true);
  state.from.value = 2;
  state.paper.width = 61; assert.equal(guard.dirty.value, true); assert.equal(exposed.confirmClose(), false);
  state.save(); assert.equal(guard.dirty.value, false); assert.equal(exposed.confirmClose(), true);
  assert.equal(JSON.parse(saved.get(helpers.labelKey)).width, 61);
  state.paper.offsetX = 1; state.exportTemplate();
  assert.equal(downloads, 1); assert.equal(JSON.parse(await exported[0].text()).offsetX, 1);
  assert.equal(state.template.value.offsetX, 1); assert.equal(guard.dirty.value, true);
  const stored = saved.get(helpers.labelKey);
  state.paper.width = 0;
  state.save(); assert.ok(state.error.value); assert.equal(saved.get(helpers.labelKey), stored); assert.equal(state.paper.width, 0);
  state.exportTemplate(); assert.ok(state.error.value); assert.equal(downloads, 1); assert.equal(state.paper.width, 0);
  await state.print(false); assert.ok(state.error.value); assert.equal(opens, 0); assert.equal(state.paper.width, 0);
  state.paper.width = 61; state.paper.height = 41;
  await state.print(false); assert.equal(opens, 1); assert.equal(state.template.value.height, 41);
  assert.deepEqual([state.from.value, state.to.value], [2, 3]);
  state.printing.value = true; assert.equal(exposed.confirmClose(), false); assert.equal(guard.busy.value, true);
});

test('native decoder rejects invalid, error, non-string and oversized barcode results', async t => {
  const scanner = await import(moduleUrl(read('frontend/src/utils/material-scanner.ts')));
  const maximum = 'X'.repeat(4096);
  const previousWindow = globalThis.window;
  globalThis.window = { ZXingWASM: {
    prepareZXingModule: async () => {},
    readBarcodes: async () => [
      { text: 'VALID' }, { text: 'VALID', isValid: true }, { text: ' padded ' }, { text: maximum },
      { text: 'INVALID', isValid: false }, { text: 'CHECKSUM-ERROR', error: 'checksum' },
      { text: '' }, { text: '   ' }, { text: 123 }, { text: null }, { text: maximum + 'X' }
    ]
  } };
  t.after(() => { if (previousWindow === undefined) delete globalThis.window; else globalThis.window = previousWindow; });
  const canvas = { width: 1, height: 1, getContext: () => ({ getImageData: () => ({}) }) };
  assert.deepEqual(await scanner.decodeCanvasCodes(canvas), ['VALID', ' padded ', maximum]);
  assert.equal(await scanner.decodeCanvas(canvas), 'VALID');
});

test('native material SDS keeps its text field and links only HTTP or HTTPS with safe window attributes', () => {
  const { parse, compileScript, compileTemplate } = requireFrontend('@vue/compiler-sfc');
  const filename = path.join(root, 'frontend/src/views/materials/detail.vue');
  const content = read('frontend/src/views/materials/detail.vue');
  const { descriptor, errors } = parse(content, { filename });
  assert.deepEqual(errors, []);
  assert.doesNotThrow(() => compileScript(descriptor, { id: 'sds-link' }));
  const compiled = compileTemplate({ source: descriptor.template.content, filename, id: 'sds-link' });
  assert.deepEqual(compiled.errors, []);
  const nodes = [];
  function visit(node) { nodes.push(node); for (const child of node.children || []) visit(child); }
  visit(descriptor.template.ast);
  const link = nodes.find(node => node.type === 1 && ['a', 'ElLink'].includes(node.tag) && node.props.some(prop => prop.type === 7 && prop.name === 'bind' && prop.arg.content === 'href' && prop.exp.content === 'field[1]'));
  assert.ok(link, 'The SDS field retains its own clickable document URL');
  const condition = link.props.find(prop => prop.type === 7 && prop.name === 'if').exp.content;
  const visible = value => new Function('field', `return Boolean(${condition})`)(['SDS链接', value]);
  for (const value of ['http://synthetic.invalid/sds.pdf', 'https://synthetic.invalid/sds.pdf', 'HTTPS://synthetic.invalid/sds.pdf']) assert.equal(visible(value), true, value);
  for (const value of ['javascript:alert(1)', 'data:text/html,x', 'file:///C:/sds.pdf', '//synthetic.invalid/sds.pdf', '', undefined]) assert.equal(visible(value), false, String(value));
  assert.equal(new Function('field', `return Boolean(${condition})`)(['普通字段', 'https://synthetic.invalid']), false);
  const attribute = name => link.props.find(prop => prop.type === 6 && prop.name === name)?.value.content;
  assert.equal(attribute('target'), '_blank');
  assert.ok(attribute('rel').split(/\s+/).includes('noopener'));
  assert.ok(attribute('rel').split(/\s+/).includes('noreferrer'));
  assert.ok(link.children.some(node => node.type === 5 && node.content.content === 'field[1]'));
  assert.ok(nodes.some(node => node.type === 1 && node.tag === 'template' && node.props.some(prop => prop.type === 7 && prop.name === 'else') && node.children.some(child => child.type === 5 && child.content.content.includes('field[1]'))));
});
