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

test('native Art restores a complete schema8 materials backup into a separate empty database', {
  skip: (!browserModule || !process.env.LABOS_TEST_DATABASE_URL || !fs.existsSync(path.join(frontend, 'dist/index.html')))
    && 'Build frontend and set LABOS_TEST_BROWSER_MODULE and dedicated LABOS_TEST_DATABASE_URL',
  timeout: 240000
}, async t => {
  const donorDatabase = await createTestDatabase(t);
  const targetDatabase = await createTestDatabase(t);
  assert.notEqual(donorDatabase.url, targetDatabase.url);
  const cache = path.resolve(process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/art-native-browser'));
  fs.mkdirSync(cache, { recursive: true });
  const directory = fs.mkdtempSync(path.join(cache, 'native-material-restore-'));
  const password = 'synthetic-restore-acceptance-password';
  const checks = [], errors = [], external = [], legacyRequests = [], processes = [];
  let page, stage = 'start isolated donor and target', failure = null;
  const redact = value => String(value).replaceAll(password, '[REDACTED]');
  const check = (condition, label, evidence) => {
    checks.push({ label, passed: Boolean(condition), ...(evidence === undefined ? {} : { evidence }) });
    assert.ok(condition, label);
  };
  t.after(() => fs.writeFileSync(path.join(directory, 'report.json'), JSON.stringify({ checks, errors, external, legacyRequests, failure }, null, 2)));
  t.after(async () => {
    for (const child of processes.reverse()) {
      if (child.exitCode === null && child.signalCode === null) {
        const stopped = once(child, 'exit'); child.kill(); await stopped;
      }
    }
    for (const name of ['donor-runtime', 'target-runtime']) {
      const runtime = path.join(directory, name);
      assert.equal(path.dirname(path.resolve(runtime)), path.resolve(directory));
      fs.rmSync(runtime, { recursive: true, force: true });
    }
  });
  async function startBackend(database, name) {
    const port = await freePort();
    const child = spawn(process.execPath, [path.join(root, 'src/server.js')], {
      cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, DATABASE_URL: database.url, PORT: String(port),
        LABOS_RUNTIME_DIR: path.join(directory, name + '-runtime'), LABOS_HOST: '127.0.0.1',
        LABOS_ADMIN_USER: 'native-restore-admin', LABOS_ADMIN_PASSWORD: password, LABOS_SEED_DEMO: '0' }
    });
    processes.push(child);
    let stderr = '';
    child.stderr.on('data', chunk => { stderr += chunk; });
    const [output] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(20000) });
    assert.match(String(output), /LabOS:/, redact(stderr));
    return `http://127.0.0.1:${port}`;
  }
  const call = async (context, origin, method, endpoint, body, expected = 200) => {
    const response = await context.request.fetch(origin + endpoint, { method, ...(body === undefined ? {} : { data: body }) });
    assert.equal(response.status(), expected, `${method} ${endpoint}: ${response.status()}`);
    return response.json();
  };
  try {
    const donorOrigin = await startBackend(donorDatabase, 'donor');
    const targetBackend = await startBackend(targetDatabase, 'target');
    const frontPort = await freePort();
    const server = spawn(process.execPath, [path.join(frontend, 'node_modules/vite/bin/vite.js'), 'preview', '--host', '127.0.0.1', '--port', String(frontPort), '--strictPort'], {
      cwd: frontend, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, LABOS_API_PROXY_URL: targetBackend }
    });
    processes.push(server);
    let frontendError = '';
    server.stderr.on('data', chunk => { frontendError += chunk; });
    await once(server.stdout, 'data', { signal: AbortSignal.timeout(20000) });
    assert.equal(server.exitCode, null, redact(frontendError));
    const targetOrigin = `http://127.0.0.1:${frontPort}`;
    const { chromium } = require(browserModule);
    const browser = await chromium.launch({ headless: true, ...(process.env.LABOS_TEST_BROWSER_PATH ? { executablePath: process.env.LABOS_TEST_BROWSER_PATH } : {}) });
    t.after(() => browser.close());
    const donor = await browser.newContext();
    const target = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const donorApi = (method, endpoint, body, expected) => call(donor, donorOrigin, method, endpoint, body, expected);
    const targetApi = (method, endpoint, body, expected) => call(target, targetOrigin, method, endpoint, body, expected);
    await donorApi('POST', '/api/auth/login', { username: 'native-restore-admin', password });
    check((await targetApi('GET', '/api/auth/me')).user === null, 'donor session cookies never authenticate the separate target context');
    await targetApi('POST', '/api/auth/login', { username: 'native-restore-admin', password });
    const managerInput = { username: 'native-restore-manager', display_name: '合成恢复物资管理员', roles: ['ADMIN', 'MATERIAL'], password };
    const donorManager = await donorApi('POST', '/api/users', managerInput, 201);
    await targetApi('POST', '/api/users', { username: 'native-restore-unused', roles: ['TESTER'], password }, 201);
    const targetManager = await targetApi('POST', '/api/users', managerInput, 201);
    check(donorManager.id !== targetManager.id, 'target actor IDs differ so username mapping is exercised');
    await donorApi('POST', '/api/auth/login', { username: managerInput.username, password });
    await targetApi('POST', '/api/auth/login', { username: managerInput.username, password });

    stage = 'create the synthetic donor backup';
    const category = await donorApi('POST', '/api/materials/categories', { name: '合成恢复分类' }, 201);
    const region = await donorApi('POST', '/api/materials/regions', { name: '合成恢复区域' }, 201);
    const unitCatalog = await donorApi('POST', '/api/materials/catalog', { name: '合成恢复逐件物资', spec: '500 mL', unit: '瓶', categoryId: category.id, trackingMode: 'unit' }, 201);
    const quantityCatalog = await donorApi('POST', '/api/materials/catalog', { name: '合成恢复数量物资', spec: '合成规格', unit: 'kg', categoryId: category.id, trackingMode: 'quantity' }, 201);
    let order = await donorApi('POST', '/api/materials/requests', { title: '合成物资恢复固定原单' }, 201);
    for (const [catalog, quantity] of [[unitCatalog, '3'], [quantityCatalog, '1.125']]) {
      order = await donorApi('POST', `/api/materials/requests/${order.id}/items`, {
        requestVersion: order.version, catalogId: catalog.id, categoryId: category.id,
        regionId: region.id, warehouse: 'REAGENT', quantity, manufacturer: '合成恢复厂家', purpose: '修订前合成用途'
      }, 201);
    }
    const attachmentBytes = Buffer.from('synthetic restore attachment\r\noriginal bytes\n');
    const uploaded = await donorApi('POST', `/api/materials/requests/${order.id}/attachments`, {
      requestVersion: order.version, name: 'synthetic-restore.txt', mimeType: 'text/plain', content: attachmentBytes.toString('base64')
    }, 201);
    order = uploaded.request;
    order = await donorApi('POST', `/api/materials/requests/${order.id}/submit`, { requestVersion: order.version });
    const accepted = await donorApi('POST', `/api/materials/requests/${order.id}/receipts/batch`, {
      version: order.version, requestIdempotencyKey: crypto.randomUUID(),
      items: order.items.map(item => ({ itemId: item.id, itemVersion: item.version,
        quantity: item.catalogId === unitCatalog.id ? '2' : '1.125', amount: item.catalogId === unitCatalog.id ? '12.35' : '0.29',
        manufacturer: '合成恢复厂家', manufacturerStatus: 'known', batch: 'RESTORE-SYNTHETIC', expiryDate: '2030-01-01' }))
    }, 201);
    order = accepted.request;
    const unitLine = order.items.find(item => item.catalogId === unitCatalog.id);
    order = await donorApi('PATCH', `/api/materials/requests/${order.id}/items/${unitLine.id}`, {
      requestVersion: order.version, version: unitLine.version, quantity: '4', purpose: '修订后合成用途', reason: '合成恢复固定修订验证'
    });
    check(order.revision === 2, 'donor has an unchanged r1 original and a controlled r2 revision');
    const donorStock = await donorApi('GET', '/api/materials/stock?pageSize=200');
    const donorBatches = await donorApi('GET', '/api/materials/stock/batches?pageSize=200');
    const donorMovements = await donorApi('GET', '/api/materials/stock/movements?pageSize=200');
    const donorUnits = await donorApi('GET', `/api/materials/stock/units?catalogId=${unitCatalog.id}&pageSize=200`);
    const donorHistory = await donorApi('GET', `/api/materials/requests/${order.id}/revisions`);
    const fixedOriginal = await donorApi('GET', `/api/materials/requests/${order.id}/snapshot?revision=1`);
    const revisedOriginal = await donorApi('GET', `/api/materials/requests/${order.id}/snapshot?revision=2`);
    const backup = await donorApi('GET', '/api/materials/backup');
    check(backup.type === 'labos-materials-backup' && backup.schemaVersion === 8 && backup.files.length === 1, 'real donor API produces a complete schema8 backup with one attachment');
    const targetUsers = await targetApi('GET', '/api/users');
    check(backup.users.every(source => targetUsers.some(user => user.username === source.username)), 'every donor username exists in the target before restoring');
    check((await targetApi('GET', '/api/materials/stock')).total === 0 && (await targetApi('GET', '/api/materials/requests')).total === 0,
      'target starts without stock or material requests');

    stage = 'restore through native Art datahub';
    page = await target.newPage();
    page.setDefaultTimeout(20000);
    page.on('pageerror', error => errors.push(redact(error.message)));
    page.on('request', request => { if (/^\/(app|material|permission|audit|datahub)\.js$/.test(new URL(request.url()).pathname)) legacyRequests.push(new URL(request.url()).pathname); });
    await target.route(url => /^https?:$/.test(url.protocol) && url.origin !== targetOrigin, route => {
      const url = new URL(route.request().url()); external.push(url.origin + url.pathname); return route.abort();
    });
    await page.goto(targetOrigin + '/next/#/datahub');
    await page.locator('.labos-header').waitFor();
    await page.getByRole('tab', { name: '物资完整备份', exact: true }).click();
    const fileInput = page.locator('#material-restore-file');
    await fileInput.waitFor();
    const file = { name: 'synthetic-materials-schema8.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(backup)) };
    await fileInput.setInputFiles(file);
    await page.getByText(file.name, { exact: true }).waitFor();
    const restoreButton = page.getByRole('button', { name: '确认在当前目标恢复', exact: true });
    let restoreWrites = 0;
    page.on('request', request => { if (request.method() === 'POST' && new URL(request.url()).pathname === '/api/materials/restore') restoreWrites++; });
    await restoreButton.click();
    const confirm = page.getByRole('dialog', { name: '确认恢复备份', exact: true });
    await confirm.waitFor();
    await confirm.getByRole('button', { name: '取消', exact: true }).click();
    await confirm.waitFor({ state: 'hidden' });
    check(restoreWrites === 0 && (await targetApi('GET', '/api/materials/stock')).total === 0, 'cancelling the native restore confirmation performs no write');
    const restoredResponse = page.waitForResponse(response => response.request().method() === 'POST' && new URL(response.url()).pathname === '/api/materials/restore');
    await restoreButton.click();
    await confirm.getByRole('button', { name: '确认恢复', exact: true }).click();
    const restored = await restoredResponse;
    check(restored.status() === 200 && (await restored.json()).restored === true, 'native datahub uploads and restores the selected backup through the real target API');
    await page.getByText('物资恢复完成，原提交快照、修订和库存流水已恢复。', { exact: true }).waitFor();
    check(await fileInput.inputValue() === '' && await page.locator('.datahub-file-preview').count() === 0 && await restoreButton.isDisabled(), 'successful restore clears the file, preview and submit eligibility');
    await page.screenshot({ path: path.join(directory, 'materials-restore-success.png'), fullPage: true });

    stage = 'verify precise restored state and old attachment bytes';
    const stockIdentity = data => data.items.map(row => ({ catalogId: row.catalogId, regionId: row.regionId, warehouse: row.warehouse, qtyM: row.qtyM, amountCents: row.amountCents })).sort((a, b) => a.catalogId - b.catalogId);
    const targetStock = await targetApi('GET', '/api/materials/stock?pageSize=200');
    assert.deepEqual(stockIdentity(targetStock), stockIdentity(donorStock));
    check(targetStock.items.some(row => row.catalogId === unitCatalog.id && row.qtyM === 2000 && row.amountCents === 1235)
      && targetStock.items.some(row => row.catalogId === quantityCatalog.id && row.qtyM === 1125 && row.amountCents === 29), 'restored stock retains integer thousandths and cents for unit and fractional materials');
    const targetUnits = await targetApi('GET', `/api/materials/stock/units?catalogId=${unitCatalog.id}&pageSize=200`);
    const unitIdentity = data => data.items.map(row => ({ code: row.code, status: row.status, sourceReceiptId: row.sourceReceiptId })).sort((a, b) => a.code.localeCompare(b.code));
    assert.deepEqual(unitIdentity(targetUnits), unitIdentity(donorUnits));
    check(targetUnits.total === 2 && targetUnits.items.every(row => row.status === 'in_stock') && new Set(targetUnits.items.map(row => row.code)).size === 2, 'both original single-unit codes and receipt identities survive restoration');
    const idMap = new Map(backup.users.map(source => [source.id, targetUsers.find(user => user.username === source.username).id]));
    const userKeys = new Set(['createdBy', 'submittedBy', 'authorId', 'actorId', 'userId', 'processedBy', 'postedBy', 'cancelledBy']);
    const mapped = value => Array.isArray(value) ? value.map(mapped) : value && typeof value === 'object'
      ? Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, userKeys.has(key) && entry !== null ? idMap.get(entry) : mapped(entry)])) : value;
    const targetBatches = await targetApi('GET', '/api/materials/stock/batches?pageSize=200');
    assert.deepEqual(targetBatches, mapped(donorBatches));
    check(targetBatches.total === 2 && targetBatches.items.every(row => row.batch === 'RESTORE-SYNTHETIC' && row.expiryDate === '2030-01-01'), 'restoration preserves actual batch identities and expiry dates, not only aggregate balances');
    const targetMovements = await targetApi('GET', '/api/materials/stock/movements?pageSize=200');
    assert.deepEqual(targetMovements, mapped(donorMovements));
    check(targetMovements.total === 2, 'restored stock ledger retains both original movements and mapped actor identities');
    const history = await targetApi('GET', `/api/materials/requests/${order.id}/revisions`);
    assert.deepEqual(history.originalSnapshot, mapped(donorHistory.originalSnapshot));
    assert.deepEqual(history.revisions, mapped(donorHistory.revisions));
    const targetOriginal = await targetApi('GET', `/api/materials/requests/${order.id}/snapshot?revision=1`);
    assert.deepEqual(targetOriginal.snapshot, mapped(fixedOriginal.snapshot));
    const currentOrder = await targetApi('GET', `/api/materials/requests/${order.id}`);
    assert.deepEqual((await targetApi('GET', `/api/materials/requests/${order.id}/snapshot?revision=2`)).snapshot, mapped(revisedOriginal.snapshot));
    assert.deepEqual(currentOrder, mapped(order));
    check(currentOrder.items.find(item => item.catalogId === unitCatalog.id).qtyM === 4000 && currentOrder.items.find(item => item.catalogId === unitCatalog.id).purpose === '修订后合成用途', 'restored r2 snapshot and current revised quantity and purpose remain distinct from r1');
    check(targetOriginal.revision === 1 && targetOriginal.currentRevision === 2 && currentOrder.revision === 2
      && currentOrder.createdBy === targetManager.id && currentOrder.items.every(item => item.authorId === targetManager.id), 'fixed revisions and current actor identities map by username rather than donor numeric IDs');
    const files = await targetApi('GET', `/api/materials/requests/${order.id}/attachments`);
    check(files.items.length === 1, 'restored request exposes exactly one original attachment');
    const attachment = await target.request.get(targetOrigin + `/api/materials/attachments/${files.items[0].id}/download`);
    assert.equal(attachment.status(), 200);
    assert.deepEqual(await attachment.body(), attachmentBytes);
    check(true, 'restored attachment download retains the exact original CRLF and LF bytes');
    const targetBackup = await targetApi('GET', '/api/materials/backup');
    check(['material_receipts', 'material_arrivals', 'material_stock_movements', 'material_attachments'].every(table => targetBackup.data[table].length > 0 && targetBackup.data[table].every(row => row.actor_id === targetManager.id)), 'restored receipt, arrival, movement and attachment actors use the mapped target account');

    stage = 'reject a second restore without changing stock or codes';
    await fileInput.setInputFiles(file);
    await page.getByText(file.name, { exact: true }).waitFor();
    const duplicateResponse = page.waitForResponse(response => response.request().method() === 'POST' && new URL(response.url()).pathname === '/api/materials/restore');
    await restoreButton.click();
    await confirm.getByRole('button', { name: '确认恢复', exact: true }).click();
    check((await duplicateResponse).status() === 409, 'a second native restore is rejected by the target empty-business guard');
    await page.getByText('只能恢复到空的新物资业务库，禁止追加或重复恢复', { exact: true }).waitFor();
    assert.deepEqual(stockIdentity(await targetApi('GET', '/api/materials/stock?pageSize=200')), stockIdentity(targetStock));
    assert.deepEqual(unitIdentity(await targetApi('GET', `/api/materials/stock/units?catalogId=${unitCatalog.id}&pageSize=200`)), unitIdentity(targetUnits));
    assert.deepEqual(await targetApi('GET', '/api/materials/stock/movements?pageSize=200'), targetMovements);
    assert.deepEqual(await targetApi('GET', `/api/materials/requests/${order.id}/revisions`), history);
    const afterDuplicate = await targetApi('GET', '/api/materials/backup');
    assert.deepEqual(afterDuplicate.data, targetBackup.data);
    assert.deepEqual(afterDuplicate.files, targetBackup.files);
    assert.deepEqual(afterDuplicate.users, targetBackup.users);
    check(true, 'rejected duplicate restoration leaves all material backup tables, files and user mappings unchanged');
    check(restoreWrites === 2 && await fileInput.inputValue() !== '', 'only two explicitly confirmed restores were sent and a definite rejection keeps the selected file');
    await page.screenshot({ path: path.join(directory, 'materials-restore-duplicate-rejected.png'), fullPage: true });

    page.once('dialog', dialog => dialog.accept());
    await page.getByRole('tab', { name: '恢复与升级说明', exact: true }).click();
    await page.getByRole('heading', { name: '恢复与升级', exact: true }).waitFor();
    await page.goto(targetOrigin + `/next/#/materials/original/${order.id}?revision=1`);
    await page.locator('.native-original-sheet').waitFor();
    check((await page.locator('.native-original-sheet h2').innerText()).includes('r1')
      && (await page.locator('.native-original-sheet tbody tr').filter({ hasText: unitCatalog.name }).innerText()).includes('修订前合成用途'), 'native fixed-original page displays restored r1 rather than silently switching to r2');
    await page.screenshot({ path: path.join(directory, 'restored-fixed-original-r1.png'), fullPage: true });
    check(await page.locator('iframe').count() === 0 && legacyRequests.length === 0, 'restore and original-sheet views use native Art without legacy scripts or frames');
    check(errors.length === 0 && external.length === 0, 'isolated restore acceptance has no page errors or external requests');
    t.diagnostic(JSON.stringify({ directory, checks: checks.length, screenshots: 3, backupSha256: crypto.createHash('sha256').update(file.buffer).digest('hex') }));
  } catch (error) {
    failure = { stage, message: redact(error.stack || error.message) };
    if (page && !page.isClosed()) {
      try { await page.screenshot({ path: path.join(directory, 'failure.png'), fullPage: true }); } catch {}
    }
    throw error;
  }
});
