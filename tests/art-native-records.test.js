'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { createRequire, stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');

const root = path.resolve(__dirname, '..');
const source = fs.readFileSync(path.join(root, 'frontend/src/api/records.ts'), 'utf8');
const client = fs.readFileSync(path.join(root, 'frontend/src/api/labos-client.ts'), 'utf8');
const moduleUrl = code => 'data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(code)).toString('base64');
const records = import(moduleUrl(source.replace("'./labos-client'", JSON.stringify(moduleUrl(client)))));
const response = (value, status = 200) => new Response(JSON.stringify(value), { status, headers: { 'Content-Type': 'application/json' } });
const example = { id: 3, module: 'archives', title: 'Synthetic record', code: 'S-3', category: '体系文件', status: '草稿', owner: 'Synthetic', due_date: '', amount: 0, quantity: 0, data: { access_roles: 'ALL', unknown_preserved_key: 'synthetic existing value' }, version: 7, created_at: '', updated_at: '' };
const requireFrontend = createRequire(path.join(root, 'frontend/package.json'));

async function mountRecords(t, { name = 'contracts', section = 'client', request = async () => [], listRecords = async () => [] } = {}) {
  const vue = requireFrontend('vue'), ts = requireFrontend('typescript');
  const { parse, compileScript } = requireFrontend('@vue/compiler-sfc');
  const descriptor = parse(fs.readFileSync(path.join(root, 'frontend/src/views/records/index.vue'), 'utf8')).descriptor;
  const route = vue.reactive({ params: { module: name }, query: { section }, fullPath: `/records/${name}?section=${section}` });
  const module = { exports: {} };
  const mocks = {
    vue: { ...vue, onBeforeUnmount: () => {} },
    'vue-router': { useRoute: () => route, useRouter: () => ({ push: async () => {}, replace: async () => {} }) },
    'element-plus': { ElMessageBox: {} }, '@element-plus/icons-vue': {}, '@/components/core/tables/art-table/index.vue': {},
    '@/store/modules/user': { useUserStore: () => ({ info: { buttons: ['*'], roles: ['ADMIN'] } }) },
    '@/composables/useUnsavedChanges': { useUnsavedChanges: () => ({ canLeave: () => true }) },
    '@/api/labos-client': { ...await import(moduleUrl(client)), request },
    '@/api/records': { ...await records, listRecords }
  };
  const compiled = compileScript(descriptor, { id: 'records-actions' }).content;
  const js = ts.transpileModule(compiled, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  new Function('require', 'module', 'exports', js)(name => {
    assert.ok(Object.hasOwn(mocks, name), 'Uncovered records module: ' + name);
    return mocks[name];
  }, module, module.exports);
  const scope = vue.effectScope();
  t.after(() => scope.stop());
  const state = scope.run(() => module.exports.default.setup({}, { expose: () => {} }));
  const nodes = [];
  function visit(node) { nodes.push(node); for (const child of node.children || []) visit(child); }
  visit(descriptor.template.ast);
  return { state, route, nodes };
}

test('native records expose all real old module fields and sections', async () => {
  const { recordConfigs } = await records;
  assert.deepEqual(Object.keys(recordConfigs), ['archives', 'templates', 'finance', 'assets', 'quality', 'contracts', 'people']);
  const expected = {
    archives: ['version', 'keywords', 'archive_type', 'access_roles', 'archive_folder'],
    templates: ['section', 'fields'], finance: ['direction', 'account'],
    assets: ['model', 'location', 'asset_stage', 'asset_no', 'serial_no', 'manufacturer', 'supplier', 'purchase_date', 'acceptance_date', 'installation_date', 'calibration_due', 'custodian', 'maintenance_cycle', 'template_record_id', 'event_note'],
    quality: ['quality_section', 'version', 'is_current', 'approver'],
    contracts: ['client_name', 'contract_no', 'contract_type', 'project_name', 'contract_amount', 'start_date', 'end_date', 'settlement_status'],
    people: ['section', 'skills', 'certificate', 'training']
  };
  for (const [module, keys] of Object.entries(expected)) assert.deepEqual(recordConfigs[module].fields.map(field => field.key), keys);
  assert.equal(recordConfigs.archives.sections.length, 7);
  assert.equal(recordConfigs.assets.sections.length, 9);
  assert.equal(recordConfigs.people.sections.length, 5);
});

test('records API rejects arbitrary module and identifier paths and forwards only supported filters', async () => {
  const { recordModule, recordId, recordListPath } = await records;
  for (const value of ['../users', '__proto__', 'materials', null]) assert.throws(() => recordModule(value));
  for (const value of ['../3', '3/4', 0, '1.2', '9007199254740992']) assert.throws(() => recordId(value));
  assert.equal(recordId('3'), 3);
  const query = new URL(recordListPath('archives', { q: 'name & label', from: '2026-11-01', to: '2026-11-14', record: 5, section: 'quality', page: 4 }), 'http://synthetic.invalid').searchParams;
  assert.deepEqual([...query.keys()], ['module', 'q', 'from', 'to']);
  assert.equal(query.get('q'), 'name & label');
});

test('record editing retains unrelated data, old amounts and optimistic version', async t => {
  const { recordPayload, saveRecord } = await records;
  const form = { title: ' Updated ', code: '', status: '有效', data: { version: 'V2', access_roles: 'ALL' } };
  const payload = recordPayload('archives', form, example);
  assert.equal(payload.version, 7);
  assert.equal(payload.data.unknown_preserved_key, 'synthetic existing value');
  assert.equal(payload.title, 'Updated');
  assert.equal(payload.amount, 0);
  const calls = [];
  t.mock.method(globalThis, 'fetch', async (url, options) => { calls.push({ url, options }); return response({ ...example, ...payload, version: 8 }); });
  assert.equal((await saveRecord('archives', form, example)).version, 8);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, '/api/records/3');
  assert.equal(calls[0].options.method, 'PUT');
  assert.equal(JSON.parse(calls[0].options.body).version, 7);
  const template = recordPayload('templates', { title: 'Synthetic template', data: { fields: '设备, 人员, ,备注' } });
  assert.deepEqual(template.data.fields, ['设备', '人员', '备注']);
  assert.throws(() => recordPayload('finance', { title: 'Synthetic', amount: 'Infinity' }));
});

test('native record permissions preserve role ranges and partial section grants', async () => {
  const { recordAllowed } = await records;
  const restricted = { ...example, data: { archive_type: '体系文件档案', access_roles: 'QUALITY' } };
  assert.equal(recordAllowed(['*'], restricted, 'read', ['OTHER']), false);
  assert.equal(recordAllowed(['*'], restricted, 'write', ['ADMIN']), true);
  assert.equal(recordAllowed(['archives.read'], restricted, 'read', ['QUALITY']), true);
  assert.equal(recordAllowed(['archives.read', 'archives.write', 'archives.method.write'], restricted, 'write', ['QUALITY']), false);
  assert.equal(recordAllowed(['archives.read', 'archives.write', 'archives.quality.write'], restricted, 'write', ['QUALITY']), true);
  const contract = { module: 'contracts', category: '结算', data: {} };
  assert.equal(recordAllowed(['contracts.read', 'contracts.write', 'contracts.contract.write'], contract, 'write', ['CONTRACT']), false);
});

test('lost and malformed save responses stay uncertain and are never retried', async t => {
  const { saveRecord } = await records;
  const fetch = t.mock.method(globalThis, 'fetch', async () => { throw Error('synthetic loss'); });
  await assert.rejects(saveRecord('archives', { title: 'Synthetic', data: {} }), error => error.uncertain === true);
  assert.equal(fetch.mock.calls.length, 1);
  fetch.mock.mockImplementation(async () => response({}));
  await assert.rejects(saveRecord('archives', { title: 'Synthetic', data: {} }), error => error.uncertain === true);
  assert.equal(fetch.mock.calls.length, 2);
});

test('native records preserve specialized exports and spreadsheet injection protection', async () => {
  const { csvCell, recordCsv } = await records;
  assert.equal(csvCell('=SUM(A1)'), '"\t=SUM(A1)"');
  assert.equal(csvCell('  +formula'), '"\t  +formula"');
  assert.equal(csvCell(-12), '"-12"');
  assert.equal(csvCell('a"b'), '"a""b"');
  const csv = recordCsv('contracts', [{ ...example, module: 'contracts', data: { contract_amount: 123.45, settlement_status: '部分结算', project_name: 'Synthetic project' } }]);
  assert.ok(csv.startsWith('\uFEFF'));
  assert.match(csv, /合同金额/);
  assert.match(csv, /123\.45/);
  assert.match(csv, /部分结算/);
  assert.match(recordCsv('finance', [{ ...example, module: 'finance', amount: 123, data: { direction: '支出', account: 'Synthetic account' } }]), /Synthetic account/);
});

test('contract creation buttons preserve their explicit category independently of the active section', async t => {
  const { state, route, nodes } = await mountRecords(t);
  const buttons = nodes.filter(node => node.type === 1 && node.tag === 'ElButton');
  const contract = buttons.find(node => node.children.some(child => child.type === 5 && child.content.content.includes('config.title')));
  const client = buttons.find(node => node.children.some(child => child.type === 2 && child.content === '新建委托单位'));
  for (const section of ['client', 'contract', 'project', 'settlement', 'all']) {
    route.query.section = section;
    for (const [button, category] of [[contract, '合同'], [client, '委托单位']]) {
      assert.ok(button, 'Dedicated creation entry is present');
      const expression = button.props.find(prop => prop.type === 7 && prop.name === 'on' && prop.arg.content === 'click').exp.content;
      new Function('openEditor', 'module', expression)(state.openEditor, state.module.value);
      assert.equal(state.editForm.category, category, section);
      state.closeEditor();
    }
  }
});

test('uncertain asset import keeps a reachable read-only check inside its locked dialog', async t => {
  let writes = 0, reads = 0;
  const imported = { ...example, module: 'assets', title: 'Synthetic imported asset' };
  const { state, nodes } = await mountRecords(t, {
    name: 'assets', section: 'all',
    request: async () => { writes++; return {}; },
    listRecords: async () => { reads++; return [imported]; }
  });
  state.openAssetImport();
  state.templateId.value = '3';
  await state.importAsset();
  assert.equal(state.uncertain.value, true);
  assert.equal(state.importOpen.value, true);
  assert.equal(state.templateId.value, '3');
  const dialog = nodes.find(node => node.type === 1 && node.tag === 'ElDialog');
  const locked = dialog.children.find(node => node.type === 1 && node.props.some(prop => prop.type === 7 && prop.name === 'if' && prop.exp.content === 'uncertain'));
  const button = locked.children.find(node => node.type === 1 && node.tag === 'ElButton');
  const expression = button.props.find(prop => prop.type === 7 && prop.name === 'on' && prop.arg.content === 'click').exp.content;
  const before = reads;
  await new Function('checkLatest', `return (${expression})()`)(state.checkLatest);
  assert.equal(reads, before + 1);
  assert.equal(state.latest.value[0].id, imported.id);
  await state.importAsset();
  assert.equal(writes, 1);
  assert.equal(state.uncertain.value, true);
  assert.equal(state.templateId.value, '3');
});

test('native records and datahub Vue files compile without old page wrappers', () => {
  const requireFrontend = createRequire(path.join(root, 'frontend/package.json'));
  const { parse, compileScript, compileTemplate } = requireFrontend('@vue/compiler-sfc');
  for (const relative of ['frontend/src/views/records/index.vue', 'frontend/src/views/datahub/index.vue']) {
    const filename = path.join(root, relative), content = fs.readFileSync(filename, 'utf8');
    const parsed = parse(content, { filename });
    assert.deepEqual(parsed.errors, []);
    assert.doesNotThrow(() => compileScript(parsed.descriptor, { id: relative }));
    const rendered = compileTemplate({ source: parsed.descriptor.template.content, filename, id: relative, compilerOptions: { expressionPlugins: ['typescript'] } });
    assert.deepEqual(rendered.errors, []);
    assert.doesNotMatch(content, /<iframe|src\/public|legacyUrl|\/app\.js|v-html\s*=/);
    assert.match(content, /useUnsavedChanges/);
    assert.match(content, /uncertain/);
  }
});
