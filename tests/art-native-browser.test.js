'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const crypto = require('node:crypto');
const { once } = require('node:events');
const { spawn } = require('node:child_process');
const { test } = require('node:test');
const { createTestDatabase } = require('./helpers/postgres');
const root = path.resolve(__dirname, '..');
const frontend = path.join(root, 'frontend');
const browserModule = process.env.LABOS_TEST_BROWSER_MODULE;

async function freePort() {
  const socket = net.createServer().listen(0, '127.0.0.1');
  await once(socket, 'listening');
  const port = socket.address().port;
  await new Promise(resolve => socket.close(resolve));
  return port;
}

test('native Art real-browser acceptance covers records, management, recovery, backups and material tools', {
  skip: (!browserModule || !process.env.LABOS_TEST_DATABASE_URL || !fs.existsSync(path.join(frontend, 'dist/index.html')))
    && 'Build frontend and set LABOS_TEST_BROWSER_MODULE and dedicated LABOS_TEST_DATABASE_URL',
  timeout: 600000
}, async t => {
  const database = await createTestDatabase(t);
  const cache = path.resolve(process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/art-native-browser'));
  fs.mkdirSync(cache, { recursive: true });
  const directory = fs.mkdtempSync(path.join(cache, 'native-acceptance-'));
  const runtime = path.join(directory, 'runtime');
  const checks = [], errors = [], external = [], legacyRequests = [], decoderAssets = [];
  let page, failure = null, stage = 'starting isolated services';
  const redact = value => String(value).replaceAll('synthetic-native-acceptance-password', '[REDACTED]').replaceAll('synthetic-native-manager-password', '[REDACTED]');
  const safeUrl = value => { try { const url = new URL(value); return url.origin + url.pathname + (url.hash.match(/^#\/[^?]*/)?.[0] || ''); } catch { return '[invalid URL]'; } };
  const report = () => fs.writeFileSync(path.join(directory, 'report.json'), JSON.stringify({ checks, errors, external, legacyRequests, decoderAssets, failure }, null, 2));
  const check = (condition, label, evidence) => {
    checks.push({ label, passed: Boolean(condition), ...(evidence === undefined ? {} : { evidence }) });
    assert.ok(condition, label + (evidence === undefined ? '' : ': ' + JSON.stringify(evidence)));
  };
  t.after(report);
  const processes = [];
  t.after(async () => {
    for (const child of processes.reverse()) {
      if (child.exitCode === null && child.signalCode === null) { const stopped = once(child, 'exit'); child.kill(); await stopped; }
    }
    assert.equal(path.dirname(path.resolve(runtime)), path.resolve(directory));
    fs.rmSync(runtime, { recursive: true, force: true });
  });
  try {
  const backendPort = await freePort();
  const backend = `http://127.0.0.1:${backendPort}`;
  const child = spawn(process.execPath, [path.join(root, 'src/server.js')], {
    cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, DATABASE_URL: database.url, PORT: String(backendPort), LABOS_RUNTIME_DIR: runtime,
      LABOS_ADMIN_USER: 'native-acceptance-admin', LABOS_ADMIN_PASSWORD: '', LABOS_SEED_DEMO: '0', LABOS_HOST: '127.0.0.1' }
  });
  processes.push(child);
  let backendError = '';
  child.stderr.on('data', chunk => { backendError += chunk; });
  const [startup] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(20000) });
  assert.match(String(startup), /LabOS:/, backendError);
  const frontPort = await freePort();
  const server = spawn(process.execPath, [path.join(frontend, 'node_modules/vite/bin/vite.js'), 'preview', '--host', '127.0.0.1', '--port', String(frontPort), '--strictPort'], {
    cwd: frontend, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, LABOS_API_PROXY_URL: backend }
  });
  processes.push(server);
  let frontendError = '';
  server.stderr.on('data', chunk => { frontendError += chunk; });
  await once(server.stdout, 'data', { signal: AbortSignal.timeout(20000) });
  assert.equal(server.exitCode, null, frontendError);
  const origin = `http://127.0.0.1:${frontPort}`;
  const { chromium } = require(browserModule);
  const browser = await chromium.launch({ headless: true, ...(process.env.LABOS_TEST_BROWSER_PATH ? { executablePath: process.env.LABOS_TEST_BROWSER_PATH } : {}) });
  t.after(() => browser.close());
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
  page = await context.newPage();
  page.setDefaultTimeout(20000);
  page.on('pageerror', error => errors.push(error.message));
  page.on('dialog', dialog => dialog.accept());
  page.on('request', request => {
    const pathname = new URL(request.url()).pathname;
    if (/^\/(app|materials|permission|audit|datahub)\.js$/.test(pathname)) legacyRequests.push(pathname);
  });
  page.on('response', response => { const pathname = new URL(response.url()).pathname; if (pathname.startsWith('/vendor/zxing-wasm/')) decoderAssets.push({ path: pathname, status: response.status() }); });
  await context.route(url => /^https?:$/.test(url.protocol) && url.origin !== origin, route => {
    const url = new URL(route.request().url()); external.push(url.origin + url.pathname); return route.abort();
  });
  const api = async (method, endpoint, body, status = 200) => {
    const response = await context.request.fetch(origin + endpoint, { method, ...(body === undefined ? {} : { data: body }) });
    assert.equal(response.status(), status, `${method} ${endpoint}: status ${response.status()}`);
    return response.json();
  };
  const ready = async () => {
    await page.locator('.labos-header').waitFor();
    await page.waitForFunction(() => {
      const workspace = document.querySelector('.labos-workspace');
      return workspace && workspace.getAttribute('aria-busy') !== 'true' && !workspace.querySelector('.el-loading-mask');
    });
    check(await page.locator('.labos-header').count() === 1 && await page.locator('iframe').count() === 0, 'one native shell without an iframe');
  };
  const visit = async route => { stage = 'visit ' + route; await page.goto(origin + '/next/#' + route); await ready(); };
  const savedResponse = (method, endpoint) => page.waitForResponse(response => new URL(response.url()).pathname === endpoint && response.request().method() === method);
  const screenshot = async (name, width) => {
    await page.setViewportSize({ width, height: 900 });
    if (width === 1440 && await page.locator('.labos-native-nav.collapsed').count()) await page.getByRole('button', { name: '展开或收起导航', exact: true }).click();
    await page.waitForTimeout(180);
    const dimensions = await page.evaluate(() => ({ viewport: innerWidth, document: document.documentElement.scrollWidth, main: document.querySelector('#app-main')?.getBoundingClientRect().width }));
    if (name === 'roles') {
      const groups = await page.locator('.native-permissions h3').evaluateAll(nodes => nodes.map(node => {
        const box = node.getBoundingClientRect();
        return { text: node.textContent.trim(), fontSize: parseFloat(getComputedStyle(node).fontSize), height: box.height, left: box.left, right: box.right };
      }));
      check(groups.length > 0 && groups.every(group => group.text && group.fontSize >= 14 && group.height > 0 && group.left >= 0 && group.right <= width + 1),
        'permission groups retain readable module headings at ' + width, groups);
    }
    await page.screenshot({ path: path.join(directory, name + '-' + width + '.png'), fullPage: true });
    check(dimensions.document <= dimensions.viewport + 1, name + ' has no document-level horizontal overflow at ' + width, dimensions);
  };

  stage = 'initialize administrator';
  await page.goto(origin + '/next/');
  await page.getByRole('heading', { name: '初始化管理员', exact: true }).waitFor();
  await page.locator('#labos-password').fill('synthetic-native-acceptance-password');
  await page.locator('#labos-confirm').fill('synthetic-native-acceptance-password');
  await page.locator('.labos-login-submit').click();
  await ready();
  check((await context.cookies(origin)).some(cookie => cookie.name === 'labos_session' && cookie.httpOnly), 'real initialization uses HttpOnly cookie session');
  await api('POST', '/api/users', { username: 'native-acceptance-manager', display_name: '原生验收合成人员', roles: ['ADMIN', 'MATERIAL'], password: 'synthetic-native-manager-password' }, 201);
  await api('POST', '/api/auth/login', { username: 'native-acceptance-manager', password: 'synthetic-native-manager-password' });
  await page.reload(); await ready();

  const created = {};
  const titles = { archives: '资料档案', templates: '电子模板', finance: '收支管理', assets: '设备管理', quality: '体系文件', contracts: '合同', people: '人员管理' };
  for (const [module, title] of Object.entries(titles)) {
    await visit('/records/' + module);
    await page.locator(`[data-record-module="${module}"]`).waitFor();
    await page.getByRole('button', { name: '新建' + title, exact: true }).click();
    const name = '原生验收合成-' + module;
    await page.locator('input[name="title"]').fill(name);
    await page.locator('input[name="code"]').fill('NATIVE-' + module.toUpperCase());
    const response = savedResponse('POST', '/api/records');
    await page.getByRole('button', { name: '保存', exact: true }).click();
    const result = await response;
    check(result.status() === 201, module + ' is created through the native editor');
    created[module] = await result.json();
    await page.getByRole('button', { name, exact: true }).waitFor();
    check((await api('GET', '/api/records?module=' + module)).some(row => row.id === created[module].id), module + ' UI creation is persisted by real API');
    for (const width of [1440, 768, 390, 320]) await screenshot('records-' + module, width);
    await page.setViewportSize({ width: 1440, height: 900 });
  }

  await visit('/records/archives');
  await page.getByRole('button', { name: '新建资料档案', exact: true }).click();
  await page.locator('input[name="title"]').fill('会话恢复后保留的合成输入');
  await api('POST', '/api/auth/logout');
  const expiredSave = savedResponse('POST', '/api/records');
  await page.getByRole('button', { name: '保存', exact: true }).click();
  check((await expiredSave).status() === 401, 'expired session rejects an uncommitted record write');
  const recovery = page.getByRole('dialog', { name: '重新验证账号', exact: true });
  await recovery.waitFor();
  check(await page.locator('input[name="title"]').inputValue() === '会话恢复后保留的合成输入', 'expired session preserves the current editor input');
  await recovery.locator('input[autocomplete="username"]').fill('native-acceptance-manager');
  await recovery.locator('input[autocomplete="current-password"]').fill('synthetic-native-manager-password');
  await recovery.getByRole('button', { name: '验证当前账号', exact: true }).click();
  await recovery.waitFor({ state: 'hidden' });
  check(await page.locator('input[name="title"]').inputValue() === '会话恢复后保留的合成输入', 'same-account recovery keeps unsaved data without remounting the page');
  const recoveredSave = savedResponse('POST', '/api/records');
  await page.getByRole('button', { name: '保存', exact: true }).click();
  check((await recoveredSave).status() === 201, 'record can be explicitly saved after definite 401 and same-account recovery');
  await page.getByRole('button', { name: '会话恢复后保留的合成输入', exact: true }).waitFor();

  await visit('/management/roles');
  await page.getByRole('textbox', { name: '新角色代码', exact: true }).fill('NATIVE_ACCEPTANCE_ROLE');
  const roleCreate = savedResponse('POST', '/api/permissions/roles');
  await page.getByRole('button', { name: '新增角色', exact: true }).click();
  check((await roleCreate).status() === 201, 'role is created through native management');
  await page.locator('.native-permissions .el-checkbox[title="archives.read"]').click();
  const roleSave = savedResponse('PUT', '/api/permissions/roles/NATIVE_ACCEPTANCE_ROLE');
  await page.getByRole('button', { name: '保存权限', exact: true }).click();
  check((await roleSave).status() === 200, 'native role permission save succeeds');
  check((await api('GET', '/api/permissions')).roles.find(role => role.role === 'NATIVE_ACCEPTANCE_ROLE').permissions.includes('archives.read'), 'saved role permission is present in real server state');

  stage = 'manually reconcile a committed admin write with a lost acknowledgement';
  const roleEndpoint = origin + '/api/permissions/roles/NATIVE_ACCEPTANCE_ROLE';
  let lostRoleWrites = 0;
  const loseRoleAcknowledgement = async route => {
    if (route.request().method() !== 'PUT') return route.continue();
    lostRoleWrites++;
    await route.fetch();
    await route.abort('failed');
  };
  await page.route(roleEndpoint, loseRoleAcknowledgement);
  await page.locator('.native-permissions .el-checkbox[title="finance.read"]').click();
  await page.getByRole('button', { name: '保存权限', exact: true }).click();
  await page.getByText('本次写入结果待确认，输入已保留，禁止再次提交。请先核对服务器最新记录；本接口没有请求状态查询或安全重试合同。', { exact: true }).waitFor();
  check(await page.getByRole('button', { name: '保存权限', exact: true }).isDisabled(), 'unknown admin result locks a second submission');
  await page.getByRole('button', { name: '核对最新数据', exact: true }).click();
  const review = page.getByRole('region', { name: '待确认写入核对', exact: true });
  await review.waitFor();
  check((await review.locator('.native-review-row dd').nth(1).innerText()).includes('finance.read'), 'admin reconciliation reads concrete latest permission fields rather than a record count');
  check(await review.getByRole('button', { name: '解除锁定并丢弃待确认输入', exact: true }).isDisabled(), 'manual reconciliation requires explicit human acknowledgement');
  await screenshot('management-unknown-review', 1440);
  await review.getByText('我已人工核对具体字段及无法验证的敏感项', { exact: true }).click();
  check(await review.getByRole('checkbox', { name: '我已人工核对具体字段及无法验证的敏感项', exact: true }).isChecked(), 'visible reconciliation label toggles its real checkbox');
  await review.getByRole('button', { name: '解除锁定并丢弃待确认输入', exact: true }).click();
  await review.waitFor({ state: 'hidden' });
  check(lostRoleWrites === 1, 'manual reconciliation unlocks without resending the admin write');
  check((await api('GET', '/api/permissions')).roles.find(role => role.role === 'NATIVE_ACCEPTANCE_ROLE').permissions.includes('finance.read'), 'lost-acknowledgement fixture is independently confirmed in actual server state');
  await page.unroute(roleEndpoint, loseRoleAcknowledgement);

  await api('DELETE', '/api/records/' + created.archives.id);
  await visit('/trash');
  const trashed = page.locator('.el-table__body tr').filter({ hasText: created.archives.title });
  await trashed.waitFor();
  const restore = savedResponse('POST', '/api/trash/' + created.archives.id + '/restore');
  await trashed.getByRole('button', { name: '恢复', exact: true }).click();
  check((await restore).status() === 200, 'native recycle-bin restore succeeds');
  await page.waitForFunction(() => document.querySelector('.labos-workspace')?.getAttribute('aria-busy') === 'false');
  check((await api('GET', '/api/records?module=archives')).some(row => row.id === created.archives.id), 'restored record is back in active records');

  stage = 'permanently delete one isolated record and its attachment';
  const purgeRecord = await api('POST', '/api/records', { module: 'archives', title: '原生彻底删除合成记录', data: {} }, 201);
  const purgeFile = await api('POST', '/api/files', { record_id: purgeRecord.id, name: 'purge-fixture.txt', type: 'text/plain', content: Buffer.from('isolated purge fixture').toString('base64') }, 201);
  await api('DELETE', '/api/records/' + purgeRecord.id);
  await visit('/trash');
  await page.getByRole('button', { name: '刷新回收站', exact: true }).click();
  const purgeRow = page.locator('.el-table__body tr').filter({ hasText: purgeRecord.title });
  await purgeRow.waitFor();
  let purgeWrites = 0;
  const countPurge = request => { if (request.method() === 'DELETE' && new URL(request.url()).pathname === '/api/trash/' + purgeRecord.id) purgeWrites++; };
  page.on('request', countPurge);
  page.removeAllListeners('dialog');
  const cancelledPurge = page.waitForEvent('dialog');
  const cancelClick = purgeRow.getByRole('button', { name: '彻底删除', exact: true }).click();
  const cancelDialog = await cancelledPurge;
  check(cancelDialog.message().includes('及其附件') && cancelDialog.message().includes('不可恢复'), 'permanent deletion explicitly warns about attachments and irreversibility');
  await cancelDialog.dismiss(); await cancelClick;
  check(purgeWrites === 0 && (await api('GET', '/api/trash')).some(row => row.id === purgeRecord.id), 'cancelling permanent deletion sends no write and keeps the trashed record');
  page.on('dialog', dialog => dialog.accept());
  const purgeResponse = savedResponse('DELETE', '/api/trash/' + purgeRecord.id);
  await purgeRow.getByRole('button', { name: '彻底删除', exact: true }).click();
  check((await purgeResponse).status() === 200, 'native permanent deletion succeeds after explicit confirmation');
  await purgeRow.waitFor({ state: 'hidden' });
  check(purgeWrites === 1 && !(await api('GET', '/api/trash')).some(row => row.id === purgeRecord.id), 'permanent deletion writes exactly once and removes only its target from trash');
  check((await context.request.get(origin + '/api/files/' + purgeFile.id + '/download')).status() === 404, 'permanently deleted attachment can no longer be downloaded');
  await api('POST', '/api/trash/' + purgeRecord.id + '/restore', undefined, 404);
  check((await api('GET', '/api/records?module=archives')).some(row => row.id === created.archives.id), 'permanent deletion does not remove the restored control record');
  page.off('request', countPurge);

  await visit('/datahub');
  const downloadEvent = page.waitForEvent('download');
  await page.getByRole('button', { name: '备份通用台账', exact: true }).click();
  const download = await downloadEvent;
  const stream = await download.createReadStream();
  const chunks = []; for await (const chunk of stream) chunks.push(chunk);
  const backup = JSON.parse(Buffer.concat(chunks).toString('utf8'));
  check(backup.type === 'backup' && backup.records.length >= 7, 'native backup download contains the seven persisted records');

  stage = 'append one generic record through the native restore confirmation';
  const restorePayload = { type: 'backup', records: [{ id: 900001, module: 'archives', title: '原生追加恢复合成记录', category: '体系文件', amount: 0, quantity: 0, data: { version: 'fixture-v1' } }], files: [], users: [], role_permissions: [] };
  const archiveCount = (await api('GET', '/api/records?module=archives')).length;
  let restoreWrites = 0;
  const countRestore = request => { if (request.method() === 'POST' && new URL(request.url()).pathname === '/api/restore') restoreWrites++; };
  page.on('request', countRestore);
  await page.locator('#general-restore-file').setInputFiles({ name: 'native-generic-restore.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(restorePayload)) });
  await page.locator('.datahub-file-preview').filter({ hasText: '1 条记录' }).waitFor();
  await page.getByRole('button', { name: '确认追加恢复', exact: true }).click();
  const restoreConfirmation = page.getByRole('dialog', { name: '确认恢复备份', exact: true });
  await restoreConfirmation.getByRole('button', { name: '取消', exact: true }).click();
  check(restoreWrites === 0 && (await api('GET', '/api/records?module=archives')).length === archiveCount, 'cancelling generic restore preserves data without sending a POST');
  await page.getByRole('button', { name: '确认追加恢复', exact: true }).click();
  const appendedResponse = savedResponse('POST', '/api/restore');
  await restoreConfirmation.getByRole('button', { name: '确认恢复', exact: true }).click();
  const appended = await appendedResponse;
  check(appended.status() === 200 && (await appended.json()).records === 1, 'native generic restore appends exactly one confirmed record');
  await page.getByText('恢复完成，新增 1 条记录。', { exact: true }).waitFor();
  const restoredArchives = await api('GET', '/api/records?module=archives');
  const restoredRecord = restoredArchives.find(row => row.title === restorePayload.records[0].title);
  check(restoredArchives.length === archiveCount + 1 && restoredRecord.id !== 900001 && restoredRecord.data.version === 'fixture-v1', 'generic restore allocates a new ID and preserves original record fields');
  check(restoredArchives.some(row => row.id === created.archives.id) && restoreWrites === 1, 'generic restore retains existing records and does not resend');
  check(await page.locator('#general-restore-file').inputValue() === '' && await page.locator('.datahub-file-preview').count() === 0, 'confirmed generic restore clears the selected file and preview');
  page.off('request', countRestore);

  const category = await api('POST', '/api/materials/categories', { name: '原生浏览器合成分类', profile: 'chemical' }, 201);
  const region = await api('POST', '/api/materials/regions', { name: '原生浏览器合成区域' }, 201);
  const catalog = await api('POST', '/api/materials/catalog', { name: '原生浏览器合成物资', code: 'NATIVE-SYNTHETIC-UNIT', spec: '500 mL', unit: '瓶', categoryId: category.id, trackingMode: 'unit', casNumber: '7732-18-5' }, 201);
  let order = await api('POST', '/api/materials/requests', { title: '原生浏览器固定原单' }, 201);
  order = await api('POST', `/api/materials/requests/${order.id}/items`, { requestVersion: order.version, catalogId: catalog.id, categoryId: category.id, regionId: region.id, warehouse: 'MAIN', quantity: '2', purpose: '隔离浏览器合成验收' }, 201);
  order = await api('POST', `/api/materials/requests/${order.id}/submit`, { requestVersion: order.version });
  await api('POST', `/api/materials/requests/${order.id}/receipts/batch`, { version: order.version, requestIdempotencyKey: crypto.randomUUID(), items: order.items.map(item => ({ itemId: item.id, itemVersion: item.version, quantity: '2', amount: '20', manufacturer: '合成厂家', location: '合成库位', locationVersion: 0 })) }, 201);
  const units = await api('GET', '/api/materials/stock/units?catalogId=' + catalog.id);
  check(units.items.length === 2, 'API fixtures generate actual individually tracked stock units');

  await visit('/materials/tools?mode=catalog');
  const catalogRow = page.locator('.el-table__body tr').filter({ hasText: '原生浏览器合成物资' });
  await catalogRow.getByRole('button', { name: '编辑', exact: true }).click();
  const editor = page.getByRole('dialog', { name: '编辑物资资料', exact: true });
  await editor.getByRole('textbox', { name: '规格', exact: true }).fill('1000 mL');
  await editor.getByRole('textbox', { name: '原因', exact: true }).fill('隔离浏览器规格修订');
  const catalogSave = savedResponse('PATCH', '/api/materials/catalog/' + catalog.id);
  await editor.getByRole('button', { name: '保存', exact: true }).click();
  check((await catalogSave).status() === 200, 'native material master editing uses real versioned PATCH');
  await editor.waitFor({ state: 'hidden' });
  check((await api('GET', '/api/materials/catalog/' + catalog.id)).catalog.spec === '1000 mL', 'material master UI changes persist');

  await visit('/materials/tools?mode=scan');
  await page.locator('.native-tools-query input').fill(units.items[0].qrPayload || units.items[0].code);
  const scan = savedResponse('POST', '/api/materials/scan/resolve');
  await page.locator('.native-tools-query').getByRole('button', { name: '查询', exact: true }).click();
  check((await scan).status() === 200, 'native scanner resolves an actual unit payload');
  await page.getByRole('heading', { name: '原生浏览器合成物资', exact: true }).waitFor();
  check((await page.locator('.labos-fields').innerText()).includes(units.items[0].code), 'scan result displays the exact tracked unit');

  await visit('/materials/tools?mode=units');
  const unitRow = page.locator('.el-table__body tr').filter({ hasText: units.items[0].code });
  await unitRow.getByRole('button', { name: '标签', exact: true }).click();
  const labels = page.getByRole('dialog', { name: '标签与打印', exact: true });
  await labels.locator('.native-label-sheet svg').first().waitFor();
  check((await labels.locator('.native-label-sheet').first().innerText()).includes('原生浏览器合成物资'), 'unit label uses actual selected material');
  const qr = await labels.locator('.native-label-sheet svg').first().boundingBox();
  check(qr && qr.width > 10 && qr.height > 10, 'unit label renders a nonblank QR graphic');
  stage = 'rasterize actual unit-label QR and create trial-print PDF';
  const qrBuffer = await labels.locator('.native-label-sheet svg').first().screenshot({ path: path.join(directory, 'unit-label-qr.png') });
  await page.evaluate(() => {
    const open = window.open;
    window.open = function (...args) { const popup = open.apply(window, args); if (popup) popup.print = () => { popup.__nativePrintCalled = true; }; return popup; };
  });
  const popupEvent = page.waitForEvent('popup');
  await labels.getByRole('button', { name: '试打首张', exact: true }).click();
  const popup = await popupEvent;
  await popup.waitForFunction(() => window.__nativePrintCalled === true);
  const printState = await popup.evaluate(() => ({ title: document.title, text: document.body.innerText, sheets: document.querySelectorAll('.native-label-sheet').length, width: document.querySelector('.native-label-sheet')?.style.width, height: document.querySelector('.native-label-sheet')?.style.height, pageRule: document.querySelector('style')?.textContent }));
  check(printState.title === '物资标签' && printState.sheets === 1 && printState.text.includes(units.items[0].code), 'trial-print popup contains the exact original unit code on one label');
  check(printState.width === '60mm' && printState.height === '40mm' && /@page\{size:60mm 40mm;margin:0\}/.test(printState.pageRule), 'trial-print popup preserves configured physical 60 by 40 mm label dimensions');
  const pdf = await popup.pdf({ path: path.join(directory, 'unit-label-trial-print.pdf'), preferCSSPageSize: true, printBackground: true });
  const mediaBox = pdf.toString('latin1').match(/\/MediaBox\s*\[\s*0\s+0\s+([\d.]+)\s+([\d.]+)\s*\]/);
  check(pdf.subarray(0, 4).toString() === '%PDF' && mediaBox && Math.abs(Number(mediaBox[1]) - 60 * 72 / 25.4) < 1 && Math.abs(Number(mediaBox[2]) - 40 * 72 / 25.4) < 1, 'saved label PDF has the actual physical page size', { file: 'unit-label-trial-print.pdf', bytes: pdf.length });
  await popup.close();
  await labels.locator('.el-dialog__headerbtn').click();
  await labels.waitFor({ state: 'hidden' });

  stage = 'decode the generated unit-label image through the actual local scanner';
  await visit('/materials/tools?mode=scan');
  await page.getByRole('button', { name: '扫码', exact: true }).click();
  const scanner = page.getByRole('dialog', { name: '扫描条码 / 二维码', exact: true });
  await scanner.waitFor();
  const imageScan = savedResponse('POST', '/api/materials/scan/resolve');
  await scanner.locator('label').filter({ hasText: '选择图片' }).locator('input[type="file"]').setInputFiles({ name: 'generated-unit-label.png', mimeType: 'image/png', buffer: qrBuffer });
  check((await imageScan).status() === 200, 'generated label image is locally decoded and resolved through the real scanner API');
  await scanner.waitFor({ state: 'hidden' });
  check((await page.locator('.labos-fields').innerText()).includes(units.items[0].code), 'decoded label image resolves to the exact original tracked-unit code');
  check(decoderAssets.some(asset => asset.path.endsWith('.wasm') && asset.status === 200), 'image scanner loads the bundled local ZXing WASM decoder', decoderAssets);

  await page.goto(origin + `/next/#material-original=${order.id}&revision=1`);
  await ready();
  await page.locator('.native-original-sheet').waitFor();
  check(new URL(page.url()).hash === `#/materials/original/${order.id}?revision=1`, 'old fixed-document hash enters exact native id and revision');
  check((await page.locator('.native-original-sheet').innerText()).includes('r1'), 'fixed original content remains revision 1');

  const scenes = [
    ['dashboard', '/dashboard'], ['accounts', '/management/accounts'], ['roles', '/management/roles'],
    ['navigation', '/management/navigation'], ['dashboard-config', '/management/dashboard'], ['audit', '/audit'], ['trash', '/trash'], ['datahub', '/datahub'],
    ['inventory', '/materials/inventory'], ['catalog', '/materials/catalog'], ['requests', '/materials/requests'], ['acceptance', '/materials/acceptance'], ['issues', '/materials/issues'],
    ['tools-catalog', '/materials/tools?mode=catalog'], ['tools-batches', '/materials/tools?mode=batches'], ['tools-units', '/materials/tools?mode=units'],
    ['tools-scan', '/materials/tools?mode=scan'], ['tools-labels', '/materials/tools?mode=labels'], ['fixed-original', `/materials/original/${order.id}?revision=1`]
  ];
  for (const [name, route] of scenes) { await visit(route); for (const width of [1440, 768, 390, 320]) await screenshot(name, width); await page.setViewportSize({ width: 1440, height: 900 }); }

  stage = 'generic restore commits once while its acknowledgement is lost';
  await visit('/datahub');
  const unknownPayload = { ...restorePayload, records: [{ ...restorePayload.records[0], title: '原生恢复未知结果合成记录' }] };
  let unknownRestores = 0;
  await page.route(origin + '/api/restore', async route => {
    if (route.request().method() !== 'POST') return route.continue();
    unknownRestores++; await route.fetch(); await route.abort('failed');
  });
  await page.locator('#general-restore-file').setInputFiles({ name: 'native-unknown-restore.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(unknownPayload)) });
  await page.getByRole('button', { name: '确认追加恢复', exact: true }).click();
  await page.getByRole('dialog', { name: '确认恢复备份', exact: true }).getByRole('button', { name: '确认恢复', exact: true }).click();
  await page.getByRole('alert').filter({ hasText: '恢复结果待确认，数据可能已经写入' }).waitFor();
  check(unknownRestores === 1 && (await api('GET', '/api/records?module=archives')).filter(row => row.title === unknownPayload.records[0].title).length === 1, 'lost restore acknowledgement corresponds to exactly one committed record without an automatic retry');
  check(await page.getByRole('button', { name: '确认追加恢复', exact: true }).isDisabled() && await page.locator('#general-restore-file').isDisabled(), 'unknown restore locks both resubmission and file replacement');
  check(await page.locator('#general-restore-file').evaluate(node => node.files.length === 1) && (await page.locator('.datahub-file-preview').innerText()).includes('native-unknown-restore.json'), 'unknown restore retains its original file for manual reconciliation');
  await screenshot('datahub-unknown-restore', 1440);
  check(legacyRequests.length === 0, 'no old plain-JS business scripts are loaded', legacyRequests);
  check(external.length === 0, 'native acceptance needs no external network resources', external);
  check(errors.length === 0, 'no uncaught browser exceptions', errors);
  report();
  } catch (error) {
    failure = { stage: redact(stage), reason: redact(error?.stack || error), url: page ? safeUrl(page.url()) : null };
    if (page && !page.isClosed()) {
      try {
        failure.visiblePage = redact(await page.locator('body').innerText()).slice(0, 16000);
        failure.structure = await page.locator('h1,h2,h3,[role="dialog"],[role="alert"],button').evaluateAll(nodes => nodes.filter(node => node.getClientRects().length).map(node => ({ tag: node.tagName, role: node.getAttribute('role'), label: node.getAttribute('aria-label'), text: node.matches('[role="dialog"]') ? undefined : node.textContent?.trim().slice(0, 200) }))).then(rows => JSON.parse(redact(JSON.stringify(rows))));
        await page.screenshot({ path: path.join(directory, 'failure.png'), fullPage: true, mask: [page.locator('input,textarea,[contenteditable="true"]')] });
        failure.screenshot = 'failure.png';
      } catch (captureError) { failure.captureError = redact(captureError?.message || captureError); }
    }
    report();
    throw error;
  }
});
