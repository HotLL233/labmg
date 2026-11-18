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

const root = path.resolve(__dirname, '..'), frontend = path.join(root, 'frontend');
const browserModule = process.env.LABOS_TEST_BROWSER_MODULE;
const hash = filename => crypto.createHash('sha256').update(fs.readFileSync(filename)).digest('hex');
const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/atcAAAAASUVORK5CYII=', 'base64');
async function freePort() {
  const server = net.createServer().listen(0, '127.0.0.1');
  await once(server, 'listening');
  const port = server.address().port;
  await new Promise(resolve => server.close(resolve));
  return port;
}
async function stop(child) {
  if (child && child.exitCode === null && child.signalCode === null) {
    const stopped = once(child, 'exit'); child.kill(); await stopped;
  }
}

test('native Art request, acceptance documents and actual piece issue use real isolated PostgreSQL', {
  skip: (!browserModule || !process.env.LABOS_TEST_DATABASE_URL || !fs.existsSync(path.join(frontend, 'dist/index.html'))) &&
    'Build frontend and set LABOS_TEST_BROWSER_MODULE and LABOS_TEST_DATABASE_URL', timeout: 240000
}, async t => {
  const database = await createTestDatabase(t);
  const cache = process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/art-native-workbench');
  fs.mkdirSync(cache, { recursive: true });
  const directory = fs.mkdtempSync(path.join(cache, 'native-workbench-')), runtime = path.join(directory, 'runtime');
  const checks = [], errors = [], external = [], retryBodies = [], responses = [];
  const hashes = Object.fromEntries(['frontend/dist/index.html', 'frontend/src/views/materials/workbench.vue', 'frontend/src/views/materials/workflow.vue',
    'frontend/src/views/materials/request-original.vue', 'frontend/src/api/material-workbench.ts'].map(name => [name, hash(path.join(root, name))]));
  let backend, preview, browser, page, completed = false, stage = 'startup';
  const check = (condition, label, evidence) => {
    checks.push({ label, passed: Boolean(condition), ...(evidence === undefined ? {} : { evidence }) });
    assert.ok(condition, label + (evidence === undefined ? '' : ': ' + JSON.stringify(evidence)));
  };
  t.after(async () => {
    if (!completed && page && !page.isClosed()) {
      try {
        await page.screenshot({ path: path.join(directory, 'failure.png'), fullPage: true, mask: [page.locator('input,textarea,[contenteditable]')] });
        const dom = await page.evaluate(() => ({
          url: location.origin + location.pathname + location.hash.split('?')[0], title: document.title,
          headings: [...document.querySelectorAll('h1,h2,h3')].map(node => ({ tag: node.tagName, text: node.textContent })),
          notices: [...document.querySelectorAll('[role="alert"],[role="status"]')].map(node => node.textContent),
          buttons: [...document.querySelectorAll('button')].map(node => ({ text: node.textContent, disabled: node.disabled })),
          controls: [...document.querySelectorAll('input,textarea,select')].map(node => ({ tag: node.tagName, type: node.type,
            label: node.getAttribute('aria-label'), disabled: node.disabled, hasValue: Boolean(node.value) }))
        }));
        fs.writeFileSync(path.join(directory, 'failure-dom.json'), JSON.stringify(dom, null, 2));
      } catch (caught) { errors.push('Failure evidence capture: ' + caught.message); }
    }
    if (browser) await browser.close();
    await stop(preview); await stop(backend);
    fs.writeFileSync(path.join(directory, 'report.json'), JSON.stringify({ completed, stage, hashes, checks, errors, external, retryBodies, responses }, null, 2));
    assert.equal(path.dirname(path.resolve(runtime)), path.resolve(directory));
    fs.rmSync(runtime, { recursive: true, force: true });
  });
  const port = await freePort(), frontPort = await freePort();
  backend = spawn(process.execPath, [path.join(root, 'src/server.js')], {
    cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, DATABASE_URL: database.url,
      PORT: String(port), LABOS_RUNTIME_DIR: runtime, LABOS_ADMIN_USER: 'native-admin', LABOS_ADMIN_PASSWORD: '',
      LABOS_SEED_DEMO: '0', LABOS_HOST: '127.0.0.1' }
  });
  let backendError = ''; backend.stderr.on('data', chunk => { backendError += chunk; });
  const [output] = await once(backend.stdout, 'data', { signal: AbortSignal.timeout(20000) });
  assert.match(String(output), /LabOS:/, backendError);
  preview = spawn(process.execPath, [path.join(frontend, 'node_modules/vite/bin/vite.js'), 'preview', '--host', '127.0.0.1',
    '--port', String(frontPort), '--strictPort'], { cwd: frontend, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, LABOS_API_PROXY_URL: `http://127.0.0.1:${port}` } });
  let previewError = ''; preview.stderr.on('data', chunk => { previewError += chunk; });
  await once(preview.stdout, 'data', { signal: AbortSignal.timeout(20000) });
  assert.equal(preview.exitCode, null, previewError);
  const origin = `http://127.0.0.1:${frontPort}`, { chromium } = require(browserModule);
  browser = await chromium.launch({ headless: true, ...(process.env.LABOS_TEST_BROWSER_PATH ? { executablePath: process.env.LABOS_TEST_BROWSER_PATH } : {}) });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
  page = await context.newPage(); page.setDefaultTimeout(15000);
  page.on('pageerror', error => errors.push(error.message));
  page.on('response', response => { const url = new URL(response.url()); if (url.origin === origin && url.pathname.startsWith('/api/')) responses.push({ method: response.request().method(), path: url.pathname, status: response.status() }); });
  page.on('dialog', dialog => dialog.accept());
  await context.route(url => /^https?:$/.test(url.protocol) && url.origin !== origin, route => {
    external.push(route.request().url()); return route.abort();
  });
  const api = async (method, endpoint, body, expected = 200) => {
    const response = await context.request.fetch(origin + endpoint, { method, ...(body === undefined ? {} : { data: body }) });
    const data = await response.json(); assert.equal(response.status(), expected, `${method} ${endpoint}: ${JSON.stringify(data)}`); return data;
  };
  const workbench = () => page.locator('.native-workbench');
  const ready = async mode => {
    await page.locator(`.native-workbench[data-workbench="${mode}"][aria-busy="false"]`).waitFor();
    await page.waitForFunction(() => !document.querySelector('.native-workbench [role="status"]'));
  };
  const editor = () => workbench().locator('.workbench-editor').filter({ has: page.locator('.workbench-form') }).first();
  const field = (label, container = editor()) => container.locator('.el-form-item').filter({ has: page.getByText(label, { exact: true }) });
  const fill = async (label, value, container) => field(label, container).locator('input,textarea').first().fill(value);
  const select = async (label, value, container) => {
    await field(label, container).locator('.el-select').click();
    await page.getByRole('option', { name: value, exact: true }).click();
  };
  const screenshot = name => page.screenshot({ path: path.join(directory, name + '.png'), fullPage: true });
  const workbookDownload = async (trigger, name) => {
    const downloaded = page.waitForEvent('download'); await trigger();
    const filename = await (await downloaded).path(), bytes = fs.readFileSync(filename);
    fs.writeFileSync(path.join(directory, name + '.xlsx'), bytes);
    const sheets = await require('read-excel-file/universal').default(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length));
    return sheetName => sheets.find(sheet => sheet.sheet === sheetName)?.data;
  };
  const reportDownload = (label, name) => workbookDownload(async () => {
    await page.getByRole('button', { name: '导出报表', exact: true }).hover();
    await page.getByRole('menuitem', { name: label, exact: true }).click();
  }, name);
  await page.goto(origin + '/next/');
  await page.getByRole('heading', { name: '初始化管理员' }).waitFor();
  await page.locator('#labos-password').fill('synthetic-native-admin-password');
  await page.locator('#labos-confirm').fill('synthetic-native-admin-password');
  await page.locator('.labos-login-submit').click(); await page.locator('.labos-header').waitFor();
  await api('POST', '/api/users', { username: 'native-manager', display_name: '合成物资管理员',
    password: 'synthetic-native-manager-password', roles: ['ADMIN', 'MATERIAL'] }, 201);
  await api('POST', '/api/auth/login', { username: 'native-manager', password: 'synthetic-native-manager-password' });
  const category = await api('POST', '/api/materials/categories', { name: '原生合成分类', profile: 'chemical' }, 201);
  const region = await api('POST', '/api/materials/regions', { name: '原生合成区域' }, 201);
  const warehouseName = (await api('GET', '/api/materials/meta')).warehouses.find(warehouse => warehouse.code === 'MAIN').name;
  const masters = [];
  for (const [index, trackingMode] of ['unit', 'quantity'].entries()) masters.push(await api('POST', '/api/materials/catalog', {
    name: `原生合成物资${index + 1}`, spec: '500 mL', unit: '瓶', categoryId: category.id, trackingMode,
    remark: '隔离原生闭环合成数据'
  }, 201));

  stage = 'create-request-and-open-continuous-editor';
  await page.goto(origin + '/next/#/materials/requests/new/workbench'); await ready('requests');
  const creation = workbench().locator('.workbench-editor');
  await fill('申报主题', '原生连续作业合成申报', creation); await fill('说明', '仅供独立临时数据库验收。', creation);
  const createdResponse = page.waitForResponse(response => response.url() === origin + '/api/materials/requests' && response.request().method() === 'POST');
  await page.getByRole('button', { name: '创建草稿并连续填报', exact: true }).click();
  const created = await (await createdResponse).json(); await ready('requests');
  await page.getByRole('heading', { name: '连续填报物资', exact: true }).waitFor();
  check(new URL(page.url()).hash.includes(`/requests/${created.id}/workbench`), 'created draft opens its native continuous row editor');
  const defaults = workbench().locator('.workbench-defaults');
  await defaults.locator('.el-select').nth(0).click(); await page.getByRole('option', { name: region.name, exact: true }).click();
  await defaults.locator('.el-select').nth(1).click(); await page.getByRole('option', { name: warehouseName, exact: true }).click();
  for (let index = 0; index < 2; index++) {
    await select('已有物资（可不关联）', `${masters[index].name} · 500 mL · 瓶`);
    if (index === 0) { await select('归属区域', region.name); await select('仓库', warehouseName); }
    else {
      check(await field('归属区域').locator('.el-select').innerText().then(text => text.includes(region.name)), 'next row inherits only the visible region default');
      check(await field('申报数量').locator('input').inputValue() === '', 'continuous next row clears the prior quantity');
    }
    await fill('申报数量', index === 0 ? '3' : '2'); await fill('申报厂家', '原生合成厂家'); await fill('用途', '原生闭环合成用途');
    const added = page.waitForResponse(response => response.url().endsWith(`/requests/${created.id}/items`) && response.request().method() === 'POST');
    await editor().getByRole('button', { name: index === 0 ? '保存并继续添加' : '保存本行', exact: true }).click();
    assert.equal((await added).status(), 201); await ready('requests');
  }
  let order = await api('GET', `/api/materials/requests/${created.id}`);
  check(order.items.length === 2 && order.items.every(item => item.regionId === region.id && item.warehouse === 'MAIN'), 'two native UI row saves use the real region and warehouse');
  const draftReport = await reportDownload('当前完整报表', 'draft-current-complete-report');
  check(draftReport('申报明细')?.length === 3 && Array.isArray(draftReport('验收流水')) && Array.isArray(draftReport('修订记录')), 'draft full report preserves detail, acceptance and revision workbook sheets');

  stage = 'review-conflict-and-submit-request';
  await page.getByRole('button', { name: '复核并提交整单', exact: true }).click();
  order = await api('PATCH', `/api/materials/requests/${order.id}`, { requestVersion: order.version, title: '原生并发后标题', description: order.description });
  const rejectedSubmit = page.waitForResponse(response => response.url().endsWith(`/requests/${order.id}/submit`));
  await editor().getByRole('button', { name: '确认保存', exact: true }).click(); assert.equal((await rejectedSubmit).status(), 409);
  await page.getByText('版本或库存状态已变化，原输入保留。', { exact: true }).waitFor();
  check(await editor().getByRole('button', { name: '确认保存', exact: true }).isDisabled(), '409 keeps the original review and blocks submit until explicit re-review');
  await page.getByRole('button', { name: '读取最新状态', exact: true }).click(); await ready('requests');
  check(await workbench().getByRole('heading', { level: 1 }).innerText() === '原生并发后标题', 'latest read displays the newer title before version adoption');
  await page.getByRole('button', { name: '已核对，采用显示的最新版本', exact: true }).click();
  const submittedResponse = page.waitForResponse(response => response.url().endsWith(`/requests/${order.id}/submit`));
  await editor().getByRole('button', { name: '确认保存', exact: true }).click(); assert.equal((await submittedResponse).status(), 200);
  await page.getByRole('button', { name: '办理验收', exact: true }).waitFor();
  await page.getByRole('button', { name: '办理验收', exact: true }).click(); await ready('acceptance');
  check((await workbench().locator('.el-checkbox input:checked').count()) === 0, 'initial acceptance does not silently preselect any line');
  check(new URL(page.url()).hash.includes('status=open'), 'request-to-acceptance navigation uses a valid acceptance return status');
  order = await api('GET', `/api/materials/requests/${created.id}`);
  stage = 'acceptance-exact-unknown-result-retry';
  for (const item of order.items) {
    await page.locator(`input[aria-label="${item.name}实付总额"]`).fill(item.catalogId === masters[0].id ? '30' : '8');
    const tableRow = workbench().locator('.el-table__body-wrapper .el-table__row').filter({ hasText: item.name });
    await tableRow.getByRole('button', { name: '批次／差异', exact: true }).click();
    const detail = page.locator(`[data-receipt-item="${item.id}"]`);
    await fill('生产批号／批次', 'SYNTHETIC-LOT', detail); await fill('有效期', '2028-01-01', detail);
  }
  await page.getByText('选择全部待验项', { exact: true }).click();
  check(await page.locator('.workbench-submitbar').innerText().then(text => text.includes('本次 2 项')), 'explicit select-all scopes the single batch action to two actual lines');
  let lost = false, arrivalId;
  const batchPattern = `**/api/materials/requests/${order.id}/receipts/batch`;
  await page.route(batchPattern, async route => {
    retryBodies.push(route.request().postData());
    const response = await route.fetch();
    if (!lost) { assert.equal(response.status(), 201); arrivalId = (await response.json()).arrivalId; lost = true; await route.abort('failed'); }
    else await route.fulfill({ response });
  });
  await page.getByRole('button', { name: '确认本次到货', exact: true }).click();
  await page.getByText('提交结果待确认，原输入与提交正文已保留。', { exact: true }).waitFor();
  check(await page.getByRole('button', { name: '确认本次到货', exact: true }).isDisabled(), 'lost response freezes alternative batch submission');
  check(await page.getByRole('button', { name: '返回列表', exact: true }).isDisabled(), 'unknown receipt result retains the workbench context');
  await page.getByRole('button', { name: '按原内容重试', exact: true }).click();
  await page.locator(`[data-arrival="${arrivalId}"]`).waitFor(); await ready('acceptance');
  await page.unroute(batchPattern);
  check(retryBodies.length === 2 && retryBodies[0] === retryBodies[1], 'lost-response retry uses the exact same JSON and idempotency key');
  const receipts = await api('GET', `/api/materials/receipts?requestId=${order.id}&pageSize=200`);
  const arrivals = await api('GET', `/api/materials/requests/${order.id}/arrivals?pageSize=200`);
  check(receipts.items.filter(row => row.type === 'acceptance').length === 2 && arrivals.total === 1, 'retry does not duplicate either accounting events or arrival registration');
  check((await api('GET', `/api/materials/requests/${order.id}`)).items.every(item => item.remainingQtyM === 0), 'whole order progress is read from actual backend totals');

  stage = 'arrival-document-versions';
  const arrivalPanel = page.locator(`[data-arrival="${arrivalId}"]`);
  await arrivalPanel.locator('input[type="file"][multiple]').setInputFiles({ name: '合成第一次清单.png', mimeType: 'image/png', buffer: png });
  await arrivalPanel.getByRole('button', { name: '确认上传本次资料', exact: true }).click();
  await arrivalPanel.getByText('合成第一次清单.png', { exact: true }).waitFor();
  check((await api('GET', `/api/materials/arrivals/${arrivalId}/documents`)).version === 1, 'arrival documents are uploaded only after the confirmed arrival ID exists');
  await arrivalPanel.locator('input[type="file"][multiple]').setInputFiles({ name: '合成替换清单.png', mimeType: 'image/png', buffer: png });
  await fill('替换本次资料的原因', '合成补拍替换', arrivalPanel);
  await arrivalPanel.getByRole('button', { name: '保存新版本', exact: true }).click();
  await arrivalPanel.getByText('合成替换清单.png', { exact: true }).waitFor();
  const documents = await api('GET', `/api/materials/arrivals/${arrivalId}/documents`);
  check(documents.version === 2 && documents.versions.length === 2, 'replacement creates a second document version without hiding the first');
  const firstFile = documents.versions.find(version => version.version === 1).files[0];
  const oldDownload = await context.request.get(origin + `/api/materials/attachments/${firstFile.id}/download`);
  check(oldDownload.status() === 200 && (await oldDownload.body()).equals(png), 'the first arrival document still downloads byte-for-byte after replacement');
  await screenshot('acceptance-documents-desktop');

  stage = 'global-events-and-filtered-list-export';
  await page.goto(origin + '/next/#/materials/acceptance?view=events&page=1&pageSize=10');
  await page.locator('[data-workflow="acceptance"][aria-busy="false"] .el-table__body-wrapper .el-table__row').first().waitFor();
  const globalEvent = page.locator('[data-workflow="acceptance"] .el-table__body-wrapper .el-table__row').filter({ hasText: masters[0].name });
  await globalEvent.getByRole('button', { name: '查看事件', exact: true }).click();
  const globalDetail = page.getByRole('dialog', { name: /^验收事件 #/ }); await globalDetail.waitFor();
  check((await globalDetail.innerText()).includes('SYNTHETIC-LOT'), 'global native acceptance history exposes the original full event detail');
  await globalDetail.getByRole('button', { name: '关闭', exact: true }).click();
  await globalEvent.getByRole('button', { name: '整笔冲正', exact: true }).click(); await ready('acceptance');
  const sourceDetail = page.getByRole('dialog', { name: '完整记录', exact: true }); await sourceDetail.waitFor();
  check(new URL(page.url()).hash.includes('eventId=') && await sourceDetail.getByRole('button', { name: '整笔冲正此记录', exact: true }).isVisible(), 'global reversal entry re-reads the exact event in its source workbench without automatically writing');
  await sourceDetail.getByRole('button', { name: '关闭', exact: true }).click();
  await page.getByRole('button', { name: '返回列表', exact: true }).click();
  await page.getByRole('tab', { name: '历史事件', exact: true }).waitFor();
  check(new URL(page.url()).hash.includes('view=events'), 'return from an event keeps the global history section');

  await page.goto(origin + '/next/#/materials/requests?' + new URLSearchParams({ q: order.title, status: 'submitted', pageSize: '10' }));
  await page.locator('[data-workflow="requests"][aria-busy="false"] .el-table__body-wrapper .el-table__row').first().waitFor();
  await page.getByRole('textbox', { name: '搜索业务记录', exact: true }).fill('合成未提交搜索');
  const listReport = await workbookDownload(() => page.getByRole('button', { name: '导出当前结果', exact: true }).click(), 'applied-filter-list-report');
  check(listReport('申报单信息')?.length === 2 && listReport('申报单信息')[1][1] === order.title, 'list Excel exports the applied query instead of the unsubmitted search input');

  stage = 'historical-original-and-excel';
  order = await api('GET', `/api/materials/requests/${order.id}`);
  await api('PATCH', `/api/materials/requests/${order.id}`, { requestVersion: order.version, title: '原生受控修订后标题', description: order.description, reason: '合成固定原单校验' });
  await page.goto(origin + `/next/#/materials/acceptance/${order.id}/workbench`); await ready('acceptance');
  const originalReport = await reportDownload('原提交完整报表', 'original-complete-report');
  const currentReport = await reportDownload('当前完整报表', 'current-complete-report');
  check(originalReport('申报单信息')[1][1] === '原生并发后标题' && currentReport('申报单信息')[1][1] === '原生受控修订后标题' && originalReport('验收流水').length === 3 && currentReport('修订记录').length > 1, 'current and original complete reports preserve both fixed identities and full accounting/revision history');
  await page.goto(origin + `/next/#material-original=${order.id}&revision=1`);
  await page.locator('.native-original-sheet').waitFor();
  check(new URL(page.url()).hash.includes(`original/${order.id}?revision=1`), 'historical QR entry resolves natively to the same ID and revision');
  check((await page.locator('.native-original-sheet').innerText()).includes('原生并发后标题') && !(await page.locator('.native-original-sheet').innerText()).includes('原生受控修订后标题'), 'fixed original snapshot never silently switches to the current revision');
  const downloaded = page.waitForEvent('download'); await page.getByRole('button', { name: '下载 Excel', exact: true }).click();
  const excelPath = await (await downloaded).path();
  check(fs.readFileSync(excelPath).subarray(0, 2).equals(Buffer.from('PK')), 'fixed revision Excel is a real downloadable workbook');

  stage = 'fixed-r1-public-origin-print-pdf-qr';
  const printOrigin = 'http://labos.test', printContext = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
  try {
    const cookies = await context.cookies(origin);
    await printContext.addCookies([...cookies, ...cookies.map(cookie => ({ ...cookie, domain: new URL(printOrigin).hostname }))]);
    await printContext.route('**/*', async route => {
      const requested = route.request(), url = new URL(requested.url());
      if (url.origin !== printOrigin) { external.push(requested.url()); await route.abort(); return; }
      if (requested.method() !== 'GET') { errors.push('Read-only original print attempted ' + requested.method() + ' ' + url.pathname); await route.abort(); return; }
      const response = await route.fetch({ url: origin + url.pathname + url.search, method: 'GET',
        headers: { ...await requested.allHeaders(), host: new URL(origin).host }, maxRedirects: 0 });
      responses.push({ method: 'GET', path: url.pathname, status: response.status(), syntheticPrintOrigin: true });
      await route.fulfill({ response });
    });
    const printPage = await printContext.newPage(); printPage.setDefaultTimeout(15000);
    printPage.on('pageerror', error => errors.push(error.message));
    await printPage.goto(printOrigin + `/next/#/materials/original/${order.id}?revision=1`);
    await printPage.locator('.native-original-sheet').waitFor();
    await printPage.screenshot({ path: path.join(directory, 'original-r1-public-origin.png'), fullPage: true });
    check(await printPage.getByRole('button', { name: '打印核对单／PDF', exact: true }).isEnabled(), 'routable synthetic origin enables original printing without weakening loopback protection');
    const popupEvent = printPage.waitForEvent('popup');
    await printPage.getByRole('button', { name: '打印核对单／PDF', exact: true }).click();
    const printPopup = await popupEvent;
    printPopup.on('pageerror', error => errors.push(error.message));
    await printPopup.locator('.native-original-sheet tbody tr').first().waitFor();
    await printPopup.emulateMedia({ media: 'print' });
    await printPopup.evaluate(() => document.fonts.ready.then(() => true));
    const printed = await printPopup.evaluate(() => ({ title: document.title, text: document.querySelector('.native-original-sheet').textContent,
      headers: [...document.querySelectorAll('thead th')].map(node => node.textContent), rows: document.querySelectorAll('tbody tr').length,
      qrCount: document.querySelectorAll('.original-heading figure svg').length, openerDetached: window.opener === null,
      printButtonHidden: getComputedStyle(document.querySelector('button')).display === 'none' }));
    check(printed.headers.join('|') === ['序号', '物资名称／规格', '单位', '申报量', '申报厂家', '区域／仓库', '用途', '核对', '本次实到', '备注'].join('|') && printed.rows === 2, 'actual native print popup retains all ten table headers and both original rows', printed.headers);
    check(printed.title.endsWith(' · r1') && printed.text.includes('原生并发后标题') && !printed.text.includes('原生受控修订后标题') && printed.openerDetached && printed.printButtonHidden,
      'print-media popup retains immutable r1 content and excludes browser-only controls');
    const qrGraphic = printPopup.locator('.original-heading figure svg'), qrBox = await qrGraphic.boundingBox();
    check(printed.qrCount === 1 && qrBox && qrBox.width > 100 && qrBox.height > 100, 'actual print document includes a rendered QR graphic');
    const qrImage = await qrGraphic.screenshot({ path: path.join(directory, 'original-r1-print-qr.png') });
    const zxing = require('zxing-wasm');
    await zxing.prepareZXingModule({ overrides: { wasmBinary: fs.readFileSync(require.resolve('zxing-wasm/full/zxing_full.wasm')) }, fireImmediately: true });
    const decoded = await zxing.readBarcodes(new Uint8Array(qrImage), { formats: ['QRCode'], maxNumberOfSymbols: 1, tryHarder: true });
    const originalTarget = `${printOrigin}/#material-original=${order.id}&revision=1`;
    check(decoded.some(result => result.isValid && result.text === originalTarget), 'local decoder reads the actual printed QR as the same order and immutable r1', { target: originalTarget });
    await printPopup.screenshot({ path: path.join(directory, 'original-r1-print-popup.png'), fullPage: true });
    const originalPdf = await printPopup.pdf({ path: path.join(directory, 'original-r1-native-print.pdf'), preferCSSPageSize: true, printBackground: true });
    const pageBoxes = [...originalPdf.toString('latin1').matchAll(/\/MediaBox\s*\[\s*0\s+0\s+([\d.]+)\s+([\d.]+)\s*\]/g)];
    check(originalPdf.subarray(0, 4).toString() === '%PDF' && originalPdf.length > 1000 && pageBoxes.length > 0 && pageBoxes.every(box => Math.abs(Number(box[1]) - 297 * 72 / 25.4) < 1 && Math.abs(Number(box[2]) - 210 * 72 / 25.4) < 1),
      'native fixed-r1 print popup generates an actual A4 landscape PDF', { file: 'original-r1-native-print.pdf', bytes: originalPdf.length, pages: pageBoxes.length });
    await printPopup.close();
  } finally { await printContext.close(); }

  stage = 'issue-application-and-physical-piece';
  const identity = { catalogId: masters[0].id, regionId: region.id, warehouse: 'MAIN', batch: 'SYNTHETIC-LOT', expiryDate: '2028-01-01' };
  const stockPath = '/api/materials/stock/batches?' + new URLSearchParams(identity);
  const initialStock = (await api('GET', stockPath)).items[0];
  await page.goto(origin + '/next/#/materials/issues/new/workbench?' + new URLSearchParams(identity)); await ready('issues');
  check((await workbench().innerText()).includes(masters[0].name), 'new issue route carries the exact real stock batch');
  await fill('申请数量', '1'); await fill('领用用途', '合成实际发放闭环');
  const issueResponse = page.waitForResponse(response => response.url() === origin + '/api/materials/issues' && response.request().method() === 'POST');
  await page.getByRole('button', { name: '提交领用申请', exact: true }).click();
  const issue = (await (await issueResponse).json()).issue; await ready('issues');
  check((await api('GET', stockPath)).items[0].qtyM === initialStock.qtyM, 'submitting a native issue application does not reserve or deduct stock');
  const unitReceipt = receipts.items.find(row => row.type === 'acceptance' && row.itemId === order.items.find(item => item.catalogId === masters[0].id).id);
  const units = await api('GET', `/api/materials/stock/units?receiptId=${unitReceipt.id}&pageSize=200`);
  await page.getByRole('button', { name: '确认实际发放', exact: true }).click();
  await page.getByRole('button', { name: '扫描单件码', exact: true }).click();
  const scanner = page.getByRole('dialog', { name: '扫描条码 / 二维码', exact: true });
  await scanner.waitFor(); await scanner.locator('input[maxlength="4096"]').fill(units.items[0].code);
  await scanner.getByRole('button', { name: '使用此条码', exact: true }).click(); await scanner.waitFor({ state: 'hidden' });
  await page.waitForFunction(code => document.querySelector('.native-workbench textarea')?.value === code, units.items[0].code);
  const issuedResponse = page.waitForResponse(response => response.url().endsWith(`/issues/${issue.id}/issue`));
  await page.getByRole('button', { name: '确认办理', exact: true }).click(); assert.equal((await issuedResponse).status(), 201);
  await page.getByText('实际发放已成功记账。', { exact: true }).waitFor();
  check((await api('GET', `/api/materials/issues/${issue.id}`)).issue.status === 'issued' && (await api('GET', stockPath)).items[0].qtyM === initialStock.qtyM - 1000, 'actual issue deducts exactly the scanned physical piece');

  stage = 'issued-piece-reversal-protection';
  await page.goto(origin + `/next/#/materials/acceptance/${order.id}/workbench`); await ready('acceptance');
  await page.getByRole('button', { name: '验收历史', exact: true }).click();
  const receiptRow = workbench().locator('.el-table__body-wrapper .el-table__row').filter({ hasText: masters[0].name });
  await receiptRow.getByRole('button', { name: '整笔冲正', exact: true }).click(); await fill('操作原因', '合成已出库冲正阻断');
  const blockedResponse = page.waitForResponse(response => response.url().endsWith(`/receipts/${unitReceipt.id}/reverse`));
  await editor().getByRole('button', { name: '确认保存', exact: true }).click(); assert.equal((await blockedResponse).status(), 409);
  await page.getByText('原验收单件已出库或调整，不能整笔冲正', { exact: true }).waitFor();
  check((await api('GET', stockPath)).items[0].qtyM === initialStock.qtyM - 1000, 'blocked reversal never changes the already-issued stock balance');
  await editor().getByRole('button', { name: '取消', exact: true }).click();
  await page.getByRole('button', { name: '重新读取', exact: true }).click(); await ready('acceptance');

  stage = 'issue-cancellation-and-rejection';
  const quantityIdentity = { ...identity, catalogId: masters[1].id };
  const quantityStockPath = '/api/materials/stock/batches?' + new URLSearchParams(quantityIdentity);
  const quantityStockBefore = await api('GET', quantityStockPath);
  const movementsPath = '/api/materials/stock/movements?pageSize=200';
  const movementsBeforeIssueActions = await api('GET', movementsPath);
  for (const action of [{ name: '取消申请', route: 'cancel', status: 'cancelled' }, { name: '驳回申请', route: 'reject', status: 'rejected' }]) {
    await page.goto(origin + '/next/#/materials/issues/new/workbench?' + new URLSearchParams(quantityIdentity)); await ready('issues');
    await fill('申请数量', '1'); await fill('领用用途', '合成' + action.name);
    const applicationResponse = page.waitForResponse(response => response.url() === origin + '/api/materials/issues' && response.request().method() === 'POST');
    await page.getByRole('button', { name: '提交领用申请', exact: true }).click();
    const applicationResult = await applicationResponse; assert.equal(applicationResult.status(), 201);
    const application = (await applicationResult.json()).issue; await ready('issues');
    await page.getByRole('button', { name: action.name, exact: true }).click();
    const reason = '合成' + action.name + '未实际发放'; await fill('操作原因', reason);
    const actionResponse = page.waitForResponse(response => response.url() === origin + `/api/materials/issues/${application.id}/${action.route}` && response.request().method() === 'POST');
    await editor().getByRole('button', { name: '确认办理', exact: true }).click();
    const resultResponse = await actionResponse; assert.equal(resultResponse.status(), 201);
    const actionBody = resultResponse.request().postDataJSON();
    const processed = (await resultResponse.json()).issue;
    await page.getByText('领用申请已办理，未扣库存。', { exact: true }).waitFor(); await ready('issues');
    check(actionBody.version === application.version && actionBody.reason === reason && Boolean(actionBody.requestIdempotencyKey), `${action.route} UI posts the read issue version, explicit reason and idempotency key`);
    check(processed.status === action.status && processed.version === application.version + 1 && processed.reason === reason && processed.amountCents === 0 && processed.movementId === null,
      `${action.route} changes only the pending application state and one version`);
    assert.deepEqual(await api('GET', quantityStockPath), quantityStockBefore);
    assert.deepEqual(await api('GET', movementsPath), movementsBeforeIssueActions);
    check(true, `${action.route} leaves the exact batch quantity, amount and complete stock ledger unchanged`);
    await page.reload(); await ready('issues');
    check((await api('GET', `/api/materials/issues/${application.id}`)).issue.version === processed.version &&
      await workbench().getByRole('button', { name: /^(确认实际发放|驳回申请|取消申请)$/ }).count() === 0,
    `${action.route} remains final after reload and exposes no repeat processing entry`);
    await screenshot('issue-' + action.status);
  }

  stage = 'successful-quantity-receipt-reversal';
  const beforeReverse = await api('GET', `/api/materials/requests/${order.id}`);
  const quantityLine = beforeReverse.items.find(item => item.catalogId === masters[1].id);
  const quantityReceipt = receipts.items.find(row => row.type === 'acceptance' && row.itemId === quantityLine.id);
  await page.goto(origin + `/next/#/materials/acceptance/${order.id}/workbench`); await ready('acceptance');
  await page.getByRole('button', { name: '验收历史', exact: true }).click();
  const reversibleRow = workbench().locator('.el-table__body-wrapper .el-table__row').filter({ has: page.getByText(`合格验收 #${quantityReceipt.id}`, { exact: true }) });
  await reversibleRow.getByRole('button', { name: '整笔冲正', exact: true }).click(); await fill('操作原因', '合成未出库整笔冲正');
  const reversalResponse = page.waitForResponse(response => response.url() === origin + `/api/materials/receipts/${quantityReceipt.id}/reverse` && response.request().method() === 'POST');
  await editor().getByRole('button', { name: '确认保存', exact: true }).click();
  const reversalResult = await reversalResponse; assert.equal(reversalResult.status(), 201);
  const reversalBody = reversalResult.request().postDataJSON(), reversal = await reversalResult.json();
  await reversibleRow.getByText('已冲正', { exact: false }).waitFor(); await ready('acceptance');
  const reversedLine = reversal.request.items.find(item => item.id === quantityLine.id);
  check(reversalBody.requestVersion === beforeReverse.version && reversalBody.version === quantityLine.version && Boolean(reversalBody.requestIdempotencyKey), 'successful UI reversal sends the actual order and item versions with its idempotency key');
  check(reversal.receipt.type === 'reversal' && reversal.receipt.originalReceiptId === quantityReceipt.id && reversal.receipt.qtyM === -quantityReceipt.qtyM && reversal.receipt.amountCents === -quantityReceipt.amountCents &&
    reversal.request.version === beforeReverse.version + 1 && reversedLine.version === quantityLine.version + 1 && reversedLine.acceptedQtyM === 0 && reversedLine.remainingQtyM === quantityLine.qtyM,
  'successful reversal records exact opposite quantity and amount and restores demand with one version increment');
  const reversedStock = (await api('GET', quantityStockPath)).items[0];
  const reversalMovements = await api('GET', movementsPath), reversalMovement = reversalMovements.items.find(row => row.sourceId === reversal.receipt.id);
  check(reversedStock.qtyM === quantityStockBefore.items[0].qtyM - quantityReceipt.qtyM && reversedStock.amountCents === quantityStockBefore.items[0].amountCents - quantityReceipt.amountCents &&
    reversalMovements.total === movementsBeforeIssueActions.total + 1 && reversalMovement?.qtyM === -quantityReceipt.qtyM && reversalMovement?.amountCents === -quantityReceipt.amountCents,
  'successful reversal creates one opposite stock movement and removes the untouched quantity batch balance');
  check(await reversibleRow.getByRole('button', { name: '整笔冲正', exact: true }).count() === 0, 'reversed original receipt no longer offers another reversal');
  await screenshot('acceptance-successful-reversal');

  stage = 'rejection-and-shortage-closure';
  // Only the extra submitted order is an API fixture; every arrival and closure below is a real UI action.
  let exceptionOrder = await api('POST', '/api/materials/requests', { title: '合成拒收与差缺结案', description: '独立异常流程夹具' }, 201);
  exceptionOrder = await api('POST', `/api/materials/requests/${exceptionOrder.id}/items`, {
    requestVersion: exceptionOrder.version, catalogId: masters[1].id, name: masters[1].name, spec: '500 mL', unit: '瓶',
    categoryId: category.id, regionId: region.id, warehouse: 'MAIN', quantity: '3', manufacturer: '原生合成厂家', purpose: '合成拒收与结案'
  }, 201);
  exceptionOrder = await api('POST', `/api/materials/requests/${exceptionOrder.id}/submit`, { requestVersion: exceptionOrder.version });
  const exceptionItemId = exceptionOrder.items[0].id;
  const exceptionStockPath = '/api/materials/stock/batches?' + new URLSearchParams({ ...quantityIdentity, batch: 'SYNTHETIC-REJECTION' });
  const movementsBeforeRejection = await api('GET', movementsPath);
  await page.goto(origin + `/next/#/materials/acceptance/${exceptionOrder.id}/workbench`); await ready('acceptance');
  for (const arrival of [{ name: 'pure-rejection', quantity: '0', amount: '0', type: 'rejection', accepted: 0 },
    { name: 'mixed-rejection', quantity: '1', amount: '2.50', type: 'acceptance', accepted: 1000 }]) {
    await page.locator(`input[aria-label="${masters[1].name}本次合格数量"]`).fill(arrival.quantity);
    await page.locator(`input[aria-label="${masters[1].name}实付总额"]`).fill(arrival.amount);
    await workbench().getByRole('button', { name: '批次／差异', exact: true }).click();
    const detail = page.locator(`[data-receipt-item="${exceptionItemId}"]`);
    await fill('生产批号／批次', 'SYNTHETIC-REJECTION', detail); await fill('有效期', '2028-01-01', detail);
    await fill('本次拒收数量', '1', detail); await fill('拒收原因', '合成外包装破损拒收', detail);
    await page.getByText('选择全部待验项', { exact: true }).click();
    const arrivalResponse = page.waitForResponse(response => response.url() === origin + `/api/materials/requests/${exceptionOrder.id}/receipts/batch` && response.request().method() === 'POST');
    await page.getByRole('button', { name: '确认本次到货', exact: true }).click();
    const arrivalResponseResult = await arrivalResponse; assert.equal(arrivalResponseResult.status(), 201);
    const arrivalBody = arrivalResponseResult.request().postDataJSON(), arrivalResult = await arrivalResponseResult.json();
    await page.locator(`[data-arrival="${arrivalResult.arrivalId}"]`).waitFor(); await ready('acceptance');
    const line = arrivalResult.request.items[0], event = arrivalResult.receipts[0];
    check(arrivalBody.version === exceptionOrder.version && arrivalBody.items[0].itemVersion === exceptionOrder.items[0].version && Boolean(arrivalBody.requestIdempotencyKey) &&
      arrivalResult.request.version === exceptionOrder.version + 1 && line.version === exceptionOrder.items[0].version + 1,
    `${arrival.name} UI uses actual version tokens and advances each version once`);
    check(event.type === arrival.type && event.qtyM === arrival.accepted && event.rejectedQtyM === 1000 && event.amountCents === (arrival.accepted ? 250 : 0) && event.rejectedReason === '合成外包装破损拒收' &&
      line.acceptedQtyM === arrival.accepted && line.closedQtyM === 0 && line.remainingQtyM === 3000 - arrival.accepted,
    `${arrival.name} retains refused quantity and reason without reducing outstanding demand`);
    const exceptionStock = await api('GET', exceptionStockPath), movements = await api('GET', movementsPath);
    if (!arrival.accepted) {
      assert.deepEqual(movements, movementsBeforeRejection);
      check(exceptionStock.total === 0, 'pure rejection creates no stock quantity, amount or movement');
    } else {
      const movement = movements.items.find(row => row.sourceId === event.id);
      check(exceptionStock.items[0]?.qtyM === 1000 && exceptionStock.items[0]?.amountCents === 250 && movements.total === movementsBeforeRejection.total + 1 && movement?.qtyM === 1000 && movement?.amountCents === 250,
        'mixed arrival books only the qualified quantity and actual paid amount once');
    }
    exceptionOrder = arrivalResult.request; await screenshot('acceptance-' + arrival.name);
  }
  const stockBeforeClosure = await api('GET', exceptionStockPath), movementsBeforeClosure = await api('GET', movementsPath);
  await workbench().getByRole('button', { name: '结案', exact: true }).click(); await fill('操作原因', '合成剩余需求不再采购');
  const closeResponse = page.waitForResponse(response => response.url() === origin + `/api/materials/requests/${exceptionOrder.id}/items/${exceptionItemId}/close` && response.request().method() === 'POST');
  await editor().getByRole('button', { name: '确认保存', exact: true }).click();
  const closeResult = await closeResponse; assert.equal(closeResult.status(), 201);
  const closeBody = closeResult.request().postDataJSON(), closed = await closeResult.json(); await ready('acceptance');
  check(closeBody.requestVersion === exceptionOrder.version && closeBody.version === exceptionOrder.items[0].version && Boolean(closeBody.requestIdempotencyKey) &&
    closed.request.version === exceptionOrder.version + 1 && closed.request.items[0].version === exceptionOrder.items[0].version + 1 &&
    closed.receipt.type === 'close' && closed.receipt.closedQtyM === 2000 && closed.receipt.qtyM === 0 && closed.receipt.amountCents === 0 &&
    closed.request.items[0].acceptedQtyM === 1000 && closed.request.items[0].closedQtyM === 2000 && closed.request.items[0].remainingQtyM === 0 && closed.request.items[0].receiptStatus === 'closed',
  'UI shortage closure closes only outstanding demand and preserves qualified stock with exact version increments');
  assert.deepEqual(await api('GET', exceptionStockPath), stockBeforeClosure);
  assert.deepEqual(await api('GET', movementsPath), movementsBeforeClosure);
  check(true, 'shortage closure creates no extra stock quantity, amount or movement');
  await page.reload(); await ready('acceptance');
  check(await workbench().getByRole('button', { name: '结案', exact: true }).count() === 0 &&
    await page.locator(`input[aria-label="${masters[1].name}本次合格数量"]`).isDisabled() &&
    await page.getByRole('button', { name: '确认本次到货', exact: true }).isDisabled(), 'closed demand stays final after reload with no second closure or acceptance entry');
  await screenshot('acceptance-shortage-closure');
  await page.goto(origin + `/next/#/materials/acceptance/${order.id}/workbench`); await ready('acceptance');
  stage = 'responsive-containment';
  for (const viewport of [{ width: 1440, height: 900 }, { width: 1024, height: 768 }, { width: 390, height: 844 }, { width: 320, height: 640 }, { width: 1366, height: 600 }]) {
    await page.setViewportSize(viewport);
    const geometry = await page.evaluate(() => ({ width: innerWidth, scrollWidth: document.documentElement.scrollWidth,
      headings: [...document.querySelectorAll('.native-workbench h1')].map(node => { const rect = node.getBoundingClientRect(); return { x: rect.x, right: rect.right }; }) }));
    check(geometry.scrollWidth <= geometry.width + 1 && geometry.headings.every(rect => rect.x >= 0 && rect.right <= geometry.width + 1), `workbench remains contained at ${viewport.width}x${viewport.height}`, geometry);
    check(await page.getByRole('button', { name: '确认本次到货', exact: true }).isVisible(), `batch action remains reachable at ${viewport.width}x${viewport.height}`);
    await screenshot(`acceptance-${viewport.width}x${viewport.height}`);
  }
  check(errors.length === 0, 'native browser workflow has no uncaught page errors', errors);
  check(external.length === 0, 'native browser workflow does not contact external services', external);
  completed = true; stage = 'complete';
  t.diagnostic('Evidence: ' + directory);
});
