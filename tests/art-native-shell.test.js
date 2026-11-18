'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { stripTypeScriptTypes } = require('node:module');
const { test } = require('node:test');
const { pathToFileURL } = require('node:url');
const read = name => fs.readFileSync(path.join(__dirname, '..', name), 'utf8');
const moduleUrl = source => 'data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(source)).toString('base64');
const navigation = import(moduleUrl(read('frontend/src/api/native-navigation.ts')));
const imports = import(moduleUrl(read('frontend/src/api/user-import.ts')));
const response = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
const permissionData = { catalog: [], sections: {}, roleNames: { ADMIN: '系统管理员', TESTER: '检测人员' }, roles: [{ role: 'ADMIN', permissions: ['*'] }, { role: 'TESTER', permissions: [] }] };

test('native navigation keeps server order, visibility and real permissions', async () => {
  const { visibleNavigation } = await navigation;
  const rows = [
    { key: 'finance', target: 'finance', label: '财务', visible: 1, sort_order: 20 },
    { key: 'archive', target: 'archives', label: '资料', visible: 1, sort_order: 10 },
    { key: 'hidden', target: 'materials', visible: 0, sort_order: 1 },
    { key: 'unknown', target: 'malicious', visible: 1, sort_order: 1 }
  ];
  assert.deepEqual(visibleNavigation(rows, ['archives.read']).map(row => [row.key, row.path]), [['archive', '/records/archives']]);
  assert.deepEqual(visibleNavigation(rows, ['*']).map(row => row.key), ['archive', 'finance']);
});

test('native material entry remains available to authenticated users and utilities stay permission scoped', async () => {
  const { canOpenModule, canOpenPath, modulePath } = await navigation;
  assert.equal(canOpenModule('materials', []), true);
  assert.equal(canOpenModule('datahub', ['backup.restore']), true);
  assert.equal(canOpenModule('management', ['permissions.write']), false);
  assert.equal(canOpenPath('/records/people', ['people.read']), true);
  assert.equal(canOpenPath('/records/people', ['finance.read']), false);
  assert.equal(modulePath('permissions'), '/management/accounts');
});

test('shell honors configured utility metadata and order while forced-hidden entries stay reachable once', async () => {
  const { shellNavigation } = await navigation;
  const rows = [
    { key: 'management', target: 'management', label: '自定义管理', icon: 'M', description: '管理说明', visible: 1, sort_order: 30 },
    { key: 'permissions', target: 'management', label: '旧管理', visible: 0, sort_order: 1 },
    { key: 'mybackup', target: 'datahub', label: '自定义备份', icon: 'B', description: '备份说明', visible: 1, sort_order: 10 },
    { key: 'datahub', target: 'datahub', label: '隐藏的备份旧入口', visible: 0, sort_order: 2 },
    { key: 'audit', target: 'audit', label: '不显示审计', visible: 0, sort_order: 20 },
    { key: 'people', target: 'people', label: '人员资料', icon: 'P', description: '人员说明', visible: 0, sort_order: 40 }
  ];
  const result = shellNavigation(rows, ['permissions.read', 'backup.read', 'people.read', 'audit.read']);
  assert.deepEqual(result.map(row => row.path), ['/datahub', '/management/accounts', '/records/people']);
  assert.deepEqual(result.map(row => row.label), ['自定义备份', '自定义管理', '人员资料']);
  assert.equal(result[0].icon, 'B'); assert.equal(result[0].description, '备份说明');
  assert.equal(shellNavigation(rows, []).length, 0);
});

test('login redirects accept known same-site routes and preserve fixed revisions', async () => {
  const { safeNativeRedirect } = await navigation;
  assert.equal(safeNativeRedirect('/materials/original/12?revision=3', []), '/materials/original/12?revision=3');
  assert.equal(safeNativeRedirect('/records/archives?q=example', ['archives.read']), '/records/archives?q=example');
  assert.equal(safeNativeRedirect('/management/roles', ['permissions.read']), '/management/roles');
  for (const value of ['//example.invalid/materials/catalog', 'https://example.invalid', '/materials\\catalog', '/materials/catalog\n', '/outside/iframe/x', '/management/not-found', '/records/archives', ['x'], '/materials/../auth/login']) {
    assert.equal(safeNativeRedirect(value, []), '/materials/inventory');
  }
});

test('real Vue Router resolves nested legacy hashes to exact originals without bypassing leave or access guards', async t => {
  const clientUrl = moduleUrl(read('frontend/src/api/labos-client.ts'));
  const vueRouterUrl = pathToFileURL(path.join(__dirname, '../frontend/node_modules/vue-router/dist/vue-router.mjs')).href;
  await import(vueRouterUrl);
  let source = read('frontend/src/router/index.ts').replace(/^import[^\n]+$/gm, '');
  source = source.replace('createWebHashHistory()', 'createMemoryHistory()');
  source = `import { nativeOriginalPath } from ${JSON.stringify(clientUrl)};
    import { createRouter, createMemoryHistory } from ${JSON.stringify(vueRouterUrl)};
    export const events = [];
    export let leaveCalls = 0;
    let allowed = true, signedIn = true;
    export const allowLeave = value => { allowed = value; };
    export const setSignedIn = value => { signedIn = value; };
    const confirmLeave = () => { leaveCalls++; return allowed; };
    const hasUnsavedChanges = () => false;
    const staticRoutes = [
      { path: '/materials/acceptance/:id/workbench', component: {} },
      { path: '/materials/original/:id', component: {} },
      { path: '/auth/login', component: {} },
      { path: '/403', component: {} },
      { path: '/:pathMatch(.*)*', name: 'test-not-found', component: {} }
    ];
    const configureNProgress = () => {};
    const setupBeforeEachGuard = router => router.beforeEach(to => { events.push(to.fullPath); return !signedIn && to.path !== '/auth/login' ? '/auth/login' : true; });
    const setupAfterEachGuard = () => {};
  ` + source;
  const priorWindow = globalThis.window;
  globalThis.window = { addEventListener() {}, location: { hash: '#/materials/acceptance/12/workbench' } };
  t.after(() => { if (priorWindow === undefined) delete globalThis.window; else globalThis.window = priorWindow; });
  const routing = await import(moduleUrl(source));
  await routing.router.push('/materials/acceptance/12/workbench');
  routing.initRouter({ use() {} });
  const legacy = 'material-original=12&revision=3';
  assert.equal(routing.router.resolve(legacy).fullPath, '/materials/acceptance/12/' + legacy);
  window.location.hash = '#' + legacy;
  routing.allowLeave(false);
  const blocked = await routing.router.push(legacy);
  assert.equal(blocked.type, 4);
  assert.equal(routing.router.currentRoute.value.fullPath, '/materials/acceptance/12/workbench');
  assert.equal(routing.leaveCalls, 1);
  assert.deepEqual(routing.events, []);
  routing.allowLeave(true);
  await routing.router.push(legacy);
  assert.equal(routing.router.currentRoute.value.fullPath, '/materials/original/12?revision=3');
  assert.equal(routing.router.currentRoute.value.params.id, '12');
  assert.equal(routing.router.currentRoute.value.query.revision, '3');
  assert.deepEqual(routing.events, ['/materials/original/12?revision=3']);
  window.location.hash = '#/materials/acceptance/12/workbench';
  await routing.router.push('/materials/acceptance/12/workbench');
  window.location.hash = '#/' + legacy;
  await routing.router.push('/' + legacy);
  assert.equal(routing.router.currentRoute.value.params.id, '12');
  assert.equal(routing.router.currentRoute.value.query.revision, '3');
  for (const hash of ['material-original=12', 'material-original=12&revision=0', 'material-original=12&revision=3&redirect=https://example.invalid', 'material-original=9007199254740992&revision=1', 'material-original=12&revision=3?extra=1']) {
    window.location.hash = '#/materials/acceptance/12/workbench';
    await routing.router.push('/materials/acceptance/12/workbench');
    window.location.hash = '#' + hash;
    await routing.router.push(hash);
    assert.equal(routing.router.currentRoute.value.name, 'test-not-found');
  }
  window.location.hash = '#/materials/acceptance/12/workbench';
  await routing.router.push('/materials/acceptance/12/workbench');
  routing.setSignedIn(false);
  window.location.hash = '#' + legacy;
  await routing.router.push(legacy);
  assert.equal(routing.router.currentRoute.value.fullPath, '/auth/login');
  assert.deepEqual(routing.events.slice(-2), ['/materials/original/12?revision=3', '/auth/login']);
  const accessGuard = read('frontend/src/router/guards/beforeEach.ts');
  assert.match(accessGuard, /!canOpenPath\(to\.path, userStore\.info\.buttons \|\| \[\]\)/);
});

test('account CSV preserves password bytes, zero-prefixed accounts and physical source rows', async () => {
  const { userImportRows } = await imports;
  const rows = userImportRows('\ufeff登录账号,人员姓名,角色,密码\r\n\r\n00123,"合成\r\n姓名",检测人员,"  synthetic secret  "\r\n', permissionData);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].username, '00123');
  assert.equal(rows[0].display_name, '合成\n姓名');
  assert.equal(rows[0].role, 'TESTER');
  assert.equal(rows[0].password, '  synthetic secret  ');
  assert.equal(rows[0].sourceRow, 3);
  assert.deepEqual(rows[0].sourceColumns, { username: 'A', display_name: 'B', role: 'C', password: 'D' });
});

test('account CSV resolves multiple code or Chinese roles without password coercion', async () => {
  const { userImportRows } = await imports;
  const rows = userImportRows('username,role,password\nsynthetic,"系统管理员、tester",000123', permissionData);
  assert.equal(rows[0].role, 'ADMIN,TESTER');
  assert.equal(rows[0].password, '000123');
});

test('account CSV rejects malformed headers, rows, roles and duplicate identities', async () => {
  const { userImportRows } = await imports;
  for (const csv of ['username,role,unknown\nx,ADMIN,x', 'username,username,role\nx,x,ADMIN', 'username\nx', 'username,role\nx,NOT_A_ROLE', 'username,role\nx,ADMIN\nx,TESTER', 'username,role\nx,ADMIN,extra', 'username,role\n"x,ADMIN', 'username,role\n"x"oops,ADMIN']) assert.throws(() => userImportRows(csv, permissionData));
  assert.throws(() => userImportRows('username,role\n' + Array.from({ length: 201 }, (_, index) => index + ',ADMIN').join('\n'), permissionData), /200/);
});

test('native shared leave protection blocks busy and unknown outcomes before dirty confirmation', async t => {
  let source = read('frontend/src/composables/useUnsavedChanges.ts');
  source = source.replace(/import[^\n]+from 'vue'/, "const unmounts = []; const onBeforeUnmount = callback => unmounts.push(callback); const toValue = value => typeof value === 'function' ? value() : value && typeof value === 'object' && 'value' in value ? value.value : value;");
  source += '\nexport const cleanup = () => unmounts.forEach(callback => callback());';
  const { useUnsavedChanges, confirmLeave, hasUnsavedChanges, cleanup, releaseAfterConfirmedLogout } = await import(moduleUrl(source));
  const confirm = t.mock.fn(() => false);
  const priorWindow = globalThis.window;
  globalThis.window = { confirm };
  t.after(() => { if (priorWindow === undefined) delete globalThis.window; else globalThis.window = priorWindow; });
  let busy = false, uncertain = false, dirty = false, blocked = '';
  useUnsavedChanges({ busy: () => busy, uncertain: () => uncertain, dirty: () => dirty, onBlocked: message => { blocked = message; } });
  assert.equal(confirmLeave(), true);
  dirty = true;
  assert.equal(hasUnsavedChanges(), true);
  assert.equal(confirmLeave(), false);
  assert.equal(confirm.mock.calls.length, 1);
  busy = true;
  assert.equal(confirmLeave(), false);
  assert.match(blocked, /保存/);
  uncertain = true;
  assert.equal(confirmLeave(), false);
  assert.match(blocked, /结果待确认/);
  assert.equal(confirm.mock.calls.length, 1);
  releaseAfterConfirmedLogout();
  assert.equal(hasUnsavedChanges(), false);
  cleanup();
});

test('admin mutations use same-origin adapter once and preserve unknown outcomes', async t => {
  const clientUrl = moduleUrl(read('frontend/src/api/labos-client.ts'));
  const source = read('frontend/src/api/native-admin.ts').replace("'./labos-client'", JSON.stringify(clientUrl));
  const { writeAdmin, adminError } = await import(moduleUrl(source));
  const fetch = t.mock.method(globalThis, 'fetch', async () => response({ error: 'synthetic lost acknowledgement', uncertain: true }, 503));
  await assert.rejects(writeAdmin('/api/users', 'POST', { username: 'synthetic', password: 'synthetic-only' }), error => {
    assert.equal(error.uncertain, true);
    assert.match(adminError(error), /synthetic lost acknowledgement/);
    return true;
  });
  assert.equal(fetch.mock.calls.length, 1);
  assert.equal(fetch.mock.calls[0].arguments[1].credentials, 'same-origin');
});

test('manual admin reconciliation exposes concrete fields but never submitted passwords or server secrets', async () => {
  const clientUrl = moduleUrl(read('frontend/src/api/labos-client.ts'));
  const source = read('frontend/src/api/native-admin.ts').replace("'./labos-client'", JSON.stringify(clientUrl));
  const { adminReviewIntent, adminReviewFields } = await import(moduleUrl(source));
  const intent = adminReviewIntent('accounts', '/api/users/import', 'POST', { rows: [{ username: '001', display_name: '合成人员', role: 'TESTER', password: 'must-not-appear' }] });
  assert.equal(intent[0].passwordChanged, true);
  assert.equal(intent[0].key, '001');
  assert.doesNotMatch(JSON.stringify(intent), /must-not-appear/);
  assert.deepEqual(adminReviewFields('accounts', { username: '001', display_name: '新姓名', roles: ['TESTER'], password_hash: 'secret', token: 'secret', version: 2 }), { username: '001', display_name: '新姓名', roles: ['TESTER'], version: 2 });
  assert.deepEqual(adminReviewIntent('roles', '/api/permissions/roles/TESTER', 'PUT', { permissions: ['archives.read'] })[0].fields, { permissions: ['archives.read'], role: 'TESTER' });
  assert.equal(adminReviewIntent('navigation', '/api/ui-config/nav/example', 'DELETE')[0].deleted, true);
  const management = read('frontend/src/views/management/index.vue');
  assert.match(management, /不提供版本号或请求处理状态/);
  assert.match(management, /!reviewAccepted\.value/);
  assert.match(management, /未重发请求/);
  assert.doesNotMatch(management, /服务器返回 \$\{fresh\.length\} 项配置/);
});

test('native shell and management pages do not expose old iframe or legacy-script adapters', () => {
  for (const file of ['views/index/index.vue', 'views/dashboard/index.vue', 'views/management/index.vue', 'views/audit/index.vue', 'views/trash/index.vue']) {
    const source = read('frontend/src/' + file);
    assert.doesNotMatch(source, /<iframe|src\/public|VITE_LABOS_LEGACY_URL|旧版办理/);
  }
  assert.doesNotMatch(read('frontend/src/router/routes/staticRoutes.ts'), /outside\/iframe/);
  assert.match(read('frontend/src/views/management/index.vue'), /permissions\.value\?\.catalog/);
  assert.match(read('frontend/src/views/audit/index.vue'), /最多显示当前模块最新 500 条/);
});

test('generic native module routes are wrapped in the unified shell and retain their module parameter', async () => {
  let source = read('frontend/src/router/core/RouteTransformer.ts');
  source = source.replace("import { ComponentLoader } from './ComponentLoader'", '');
  source = source.replace("import { IframeRouteManager } from './IframeRouteManager'", 'const IframeRouteManager = { getInstance: () => ({ add() {} }) };');
  const { RouteTransformer } = await import(moduleUrl(source));
  const layout = Symbol('native-layout');
  const transformer = new RouteTransformer({ loadLayout: () => layout, load: name => name });
  const result = transformer.transform({ path: '/records/:module', name: 'BusinessRecords', component: '/records/index', meta: { title: '业务档案' } });
  assert.equal(result.path, '/records');
  assert.equal(result.component, layout);
  assert.equal(result.children[0].path, '/records/:module');
  assert.equal(result.children[0].component, '/records/index');
  assert.equal(result.children[0].name, 'BusinessRecords');
});
