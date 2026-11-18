'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const crypto = require('node:crypto');
const { once } = require('node:events');
const { spawn } = require('node:child_process');
const { test } = require('node:test');
const { stripTypeScriptTypes } = require('node:module');
const { createTestDatabase } = require('./helpers/postgres');

const root = path.resolve(__dirname, '..');
const frontend = path.join(root, 'frontend');
const browserModule = process.env.LABOS_TEST_BROWSER_MODULE;

test('Art migration uses real cookie sessions, material APIs and responsive records', {
  skip: (!browserModule || !process.env.LABOS_TEST_DATABASE_URL ||
    !fs.existsSync(path.join(frontend, 'dist/index.html'))) &&
    'Build frontend and set LABOS_TEST_BROWSER_MODULE and LABOS_TEST_DATABASE_URL',
  timeout: 240000
}, async t => {
  const database = await createTestDatabase(t);
  const cache = process.env.LABOS_TEST_CACHE_DIR || path.join(root, 'artifacts/cache/art-ui-migration');
  fs.mkdirSync(cache, { recursive: true });
  const directory = fs.mkdtempSync(path.join(cache, 'art-ui-layout-'));
  const runtime = path.join(directory, 'runtime');
  const checks = [], errors = [], external = [];
  const check = (condition, label, evidence) => {
    checks.push({ label, passed: Boolean(condition), ...(evidence === undefined ? {} : { evidence }) });
    assert.ok(condition, label + (evidence === undefined ? '' : ': ' + JSON.stringify(evidence)));
  };
  t.after(() => fs.writeFileSync(path.join(directory, 'report.json'),
    JSON.stringify({ checks, errors, external }, null, 2)));
  const reservation = net.createServer().listen(0, '127.0.0.1');
  await once(reservation, 'listening');
  const port = reservation.address().port;
  await new Promise(resolve => reservation.close(resolve));
  const child = spawn(process.execPath, [path.join(root, 'src/server.js')], {
    cwd: root, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, DATABASE_URL: database.url, PORT: String(port),
      LABOS_RUNTIME_DIR: runtime, LABOS_ADMIN_USER: 'art-admin', LABOS_ADMIN_PASSWORD: '',
      LABOS_SEED_DEMO: '0', LABOS_HOST: '127.0.0.1' }
  });
  let stderr = '';
  child.stderr.on('data', chunk => { stderr += chunk; });
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) {
      const stopped = once(child, 'exit'); child.kill(); await stopped;
    }
    assert.equal(path.dirname(path.resolve(runtime)), path.resolve(directory));
    fs.rmSync(runtime, { recursive: true, force: true });
  });
  const [output] = await once(child.stdout, 'data', { signal: AbortSignal.timeout(15000) });
  assert.match(String(output), /LabOS:/, stderr);
  const backend = `http://127.0.0.1:${port}`;
  const frontReservation = net.createServer().listen(0, '127.0.0.1');
  await once(frontReservation, 'listening');
  const frontPort = frontReservation.address().port;
  await new Promise(resolve => frontReservation.close(resolve));
  const server = spawn(process.execPath, [path.join(frontend, 'node_modules/vite/bin/vite.js'),
    'preview', '--host', '127.0.0.1', '--port', String(frontPort), '--strictPort'], {
    cwd: frontend, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
    env: { ...process.env, LABOS_API_PROXY_URL: backend }
  });
  let frontendErrors = '';
  server.stderr.on('data', chunk => { frontendErrors += chunk; });
  t.after(async () => {
    if (server.exitCode === null && server.signalCode === null) {
      const stopped = once(server, 'exit'); server.kill(); await stopped;
    }
  });
  await once(server.stdout, 'data', { signal: AbortSignal.timeout(20000) });
  assert.equal(server.exitCode, null, frontendErrors);
  const origin = `http://127.0.0.1:${frontPort}`;
  const { chromium } = require(browserModule);
  const browser = await chromium.launch({ headless: true,
    ...(process.env.LABOS_TEST_BROWSER_PATH ? { executablePath: process.env.LABOS_TEST_BROWSER_PATH } : {}) });
  t.after(() => browser.close());
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on('pageerror', error => errors.push(error.message));
  await context.route(url => /^https?:$/.test(url.protocol) && url.origin !== origin, route => {
    external.push(route.request().url());
    return route.abort();
  });
  const screenshot = name => page.screenshot({ path: path.join(directory, name + '.png'), fullPage: true });
  const logout = async () => {
    const account = page.locator('summary[aria-label="账户菜单"]');
    if (!await page.getByRole('button', { name: '退出登录' }).isVisible()) await account.click();
    await page.getByRole('button', { name: '退出登录' }).click();
  };
  const checkEmpty = async label => {
    const bounds = await page.locator('.el-empty').evaluate(node => {
      const text = node.querySelector('.el-empty__description').getBoundingClientRect();
      const wrapper = node.closest('.el-table__empty-block').getBoundingClientRect();
      return { textTop: text.top, textBottom: text.bottom, top: wrapper.top, bottom: wrapper.bottom };
    });
    check(bounds.textTop >= bounds.top && bounds.textBottom <= bounds.bottom + 1,
      label + ': empty description is entirely inside the table body', bounds);
  };
  const api = async (method, endpoint, body, status = 200) => {
    const response = await context.request.fetch(origin + endpoint, { method, ...(body === undefined ? {} : { data: body }) });
    const data = await response.json();
    assert.equal(response.status(), status, `${method} ${endpoint}: ${JSON.stringify(data)}`);
    return data;
  };
  const ready = async () => {
    await page.locator('.labos-header').waitFor();
    await page.waitForFunction(() => !document.querySelector('.labos-workspace .el-loading-mask'));
  };
  const login = async (username, password) => {
    await page.locator('#labos-username').fill(username);
    await page.locator('#labos-password').fill(password);
    await page.locator('.labos-login-submit').click();
    await ready();
  };
  const navigateMenu = async name => {
    if (await page.locator('.el-menu--collapse').count()) {
      await page.getByRole('button', { name: '展开或收起导航' }).click();
    }
    const item = page.locator('.el-menu-item').filter({ hasText: name });
    if (!await item.isVisible()) await page.locator('.el-sub-menu__title').first().click();
    await item.click();
    await page.locator('.labos-name').first().waitFor();
  };
  await page.goto(origin + '/next/');
  await page.getByRole('heading', { name: '初始化管理员' }).waitFor();
  await page.locator('#labos-password').fill('synthetic-art-admin-password');
  await page.locator('#labos-confirm').fill('synthetic-art-admin-password');
  await page.locator('.labos-login-submit').click();
  await ready();
  check(await page.locator('.labos-header').count() === 1, 'real same-origin initialization enters the new app');
  const cookies = await context.cookies(origin);
  check(cookies.some(cookie => cookie.name === 'labos_session' && cookie.httpOnly), 'session stays in an HttpOnly cookie');
  check(!(await page.evaluate(() => document.cookie)).includes('labos_session'), 'JavaScript cannot read the session token');
  await api('POST', '/api/users', { username: 'art-manager', display_name: '合成物资管理员',
    password: 'synthetic-art-manager-password', roles: ['ADMIN', 'MATERIAL'] }, 201);
  await api('POST', '/api/users', { username: 'art-reader', display_name: '合成只读人员',
    password: 'synthetic-art-reader-password', roles: ['TESTER'] }, 201);
  await api('POST', '/api/auth/login', { username: 'art-manager', password: 'synthetic-art-manager-password' });
  const category = await api('POST', '/api/materials/categories', { name: '迁移合成分类', profile: 'chemical' }, 201);
  const region = await api('POST', '/api/materials/regions', { name: '迁移合成区域' }, 201);
  const catalog = [];
  for (let i = 1; i <= 23; i++) {
    catalog.push(await api('POST', '/api/materials/catalog', {
      name: '迁移物资 ' + String(i).padStart(2, '0') + (i === 1 ? '长名称ABCDEFGHIJKL'.repeat(4) : ''),
      code: 'ART-' + i, spec: '500 mL', unit: '瓶', categoryId: category.id, trackingMode: 'unit',
      casNumber: '7732-18-5', remark: '合成物资完整备注。'.repeat(i === 1 ? 25 : 1)
    }, 201));
  }
  let order = await api('POST', '/api/materials/requests', { title: '迁移合成申报单' }, 201);
  for (const item of catalog.slice(0, 12)) {
    order = await api('POST', `/api/materials/requests/${order.id}/items`, {
      requestVersion: order.version, catalogId: item.id, categoryId: category.id,
      regionId: region.id, warehouse: 'MAIN', quantity: '2', purpose: '隔离迁移测试'
    }, 201);
  }
  order = await api('POST', `/api/materials/requests/${order.id}/submit`, { requestVersion: order.version });
  await api('POST', `/api/materials/requests/${order.id}/receipts/batch`, {
    version: order.version, requestIdempotencyKey: crypto.randomUUID(),
    items: order.items.map(item => ({
      itemId: item.id, itemVersion: item.version, quantity: '2', amount: '20', manufacturer: '迁移合成厂家',
      location: '合成实验室 / 第2层', locationVersion: 0, note: '合成库存长备注。'.repeat(14)
    }))
  }, 201);
  await page.reload();
  await ready();
  await page.locator('.labos-name').first().waitFor();
  check(await page.locator('.labos-account-name').textContent() === '合成物资管理员', 'reload restores server-confirmed identity');
  check(Number.isSafeInteger((await api('GET', '/api/materials/stock/batches?detail=1')).items[0].amountCents),
    'amount permission exposes actual seeded amounts to the manager');
  const navigationSource = fs.readFileSync(path.join(frontend, 'src/api/native-navigation.ts'), 'utf8');
  const { shellNavigation } = await import('data:text/javascript;base64,' + Buffer.from(stripTypeScriptTypes(navigationSource)).toString('base64'));
  const menuSession = await api('GET', '/api/auth/me');
  const configuredMenu = shellNavigation(await api('GET', '/api/ui-config/nav'), menuSession.user.permissions);
  check(JSON.stringify(configuredMenu.map(item => item.target).sort()) === JSON.stringify(['dashboard', 'archives', 'templates', 'finance', 'assets', 'materials', 'quality', 'contracts', 'people', 'datahub', 'management', 'audit', 'trash'].sort()), 'administrator navigation exposes the complete native business and utility target set');
  const submenuLabels = {
    materials: ['库存台账', '物资信息库', '物资申报', '验收待办', '领用记录', '物资维护与工具'],
    management: ['人员账号', '角色权限', '导航配置', '工作台配置']
  };
  for (const item of configuredMenu.filter(item => Object.hasOwn(submenuLabels, item.target))) {
    const title = page.locator('.labos-native-nav .el-sub-menu__title').filter({ has: page.getByText(item.label, { exact: true }) });
    if (!(await title.locator('..').getAttribute('class')).includes('is-opened')) await title.click();
  }
  const actualMenu = await page.locator('.labos-native-nav .el-menu-item').evaluateAll(nodes => nodes.map(node => { const clone = node.cloneNode(true); clone.querySelectorAll('.el-icon').forEach(icon => icon.remove()); return clone.textContent.trim(); }).sort());
  const expectedMenu = configuredMenu.flatMap(item => submenuLabels[item.target] || [item.label]).sort();
  check(JSON.stringify(actualMenu) === JSON.stringify(expectedMenu), 'rendered leaf menus exactly match permission-scoped server configuration and native subroutes', { actualMenu, expectedMenu });
  check(await page.locator('iframe').count() === 0, 'complete business navigation stays in the native shell without an iframe');
  check(await page.locator('.labos-table .el-table__header-wrapper th').count() === 7, 'inventory retains all seven columns');
  await page.locator('.labos-note-toggle').first().click();
  const noteDialog = page.getByRole('dialog', { name: '库存备注', exact: true });
  await noteDialog.waitFor();
  check((await noteDialog.locator('.labos-full-text').innerText()) === '合成库存长备注。'.repeat(14),
    'inventory note excerpt has a working complete-text dialog');
  await noteDialog.getByRole('button', { name: '关闭', exact: true }).click();
  await noteDialog.waitFor({ state: 'hidden' });
  await page.locator('.art-search-bar input[aria-label="搜索名称、编码、规格"]').fill('迁移物资');
  await page.locator('.art-search-bar .search-button').click();
  await page.waitForURL(/q=/);
  await page.locator('.el-pagination .btn-next').click();
  await page.waitForURL(/page=2/);
  await page.locator('.labos-name').first().click();
  await page.getByRole('button', { name: '返回库存台账' }).waitFor();
  await page.locator('.labos-fields').waitFor();
  check((await page.locator('.labos-fields').innerText()).includes('合成实验室 / 第2层'), 'stock detail keeps the real batch location');
  await page.getByRole('button', { name: '返回库存台账' }).click();
  await page.locator('.labos-name').first().waitFor();
  check(new URL(page.url()).hash.includes('page=2') && new URL(page.url()).hash.includes('q='), 'detail return preserves committed search and server page');
  await page.route('**/api/materials/stock/batches?**', route => route.fulfill({
    status: 200, contentType: 'application/json', body: JSON.stringify({ items: [], total: 0, page: 2, pageSize: 10 })
  }));
  await page.getByRole('button', { name: '刷新列表' }).click();
  await page.waitForFunction(() => location.hash.includes('page=1') ||
    [...document.querySelectorAll('button')].some(button => button.textContent.includes('返回第1页')));
  const automaticallyRecovered = new URL(page.url()).hash.includes('page=1');
  check(automaticallyRecovered || await page.getByRole('button', { name: '返回第1页' }).isVisible(),
    'an emptied later page recovers automatically or retains an explicit way back');
  await page.unroute('**/api/materials/stock/batches?**');
  if (automaticallyRecovered) await page.getByRole('button', { name: '刷新列表' }).click();
  else await page.getByRole('button', { name: '返回第1页' }).click();
  await page.waitForURL(/page=1/);
  await page.locator('.labos-name').first().waitFor();

  const issue = await api('POST', '/api/materials/issues', {
    requestIdempotencyKey: crypto.randomUUID(), catalogId: catalog[0].id, regionId: region.id,
    warehouse: 'MAIN', batch: '', expiryDate: '', quantity: '1', purpose: '迁移二期真实领用用途'
  }, 201);
  let pendingOrder = await api('POST', '/api/materials/requests', { title: '迁移二期待验收单' }, 201);
  pendingOrder = await api('POST', `/api/materials/requests/${pendingOrder.id}/items`, {
    requestVersion: pendingOrder.version, catalogId: catalog[0].id, categoryId: category.id,
    regionId: region.id, warehouse: 'MAIN', quantity: '1', purpose: '迁移二期真实申报用途'
  }, 201);
  await api('POST', `/api/materials/requests/${pendingOrder.id}/submit`, { requestVersion: pendingOrder.version });
  await page.goto(origin + '/next/#/materials/requests?q=' + encodeURIComponent('迁移二期') + '&status=submitted&pageSize=20');
  await page.locator('[data-workflow="requests"][aria-busy="false"]').waitFor();
  await page.locator('.labos-name').first().waitFor();
  check((await page.locator('.labos-table').innerText()).includes('迁移二期待验收单'), 'request records come from the real LabOS API');
  await page.locator('.labos-name').first().click();
  await page.locator('.labos-fields').waitFor();
  check((await page.locator('.labos-table').innerText()).includes('迁移二期真实申报用途'), 'request detail retains the real line purpose');
  await page.getByRole('button', { name: '返回申报记录' }).click();
  await page.locator('.labos-name').first().waitFor();
  check(new URL(page.url()).hash.includes('status=submitted') && new URL(page.url()).hash.includes('pageSize=20'),
    'request detail return preserves submitted filters and page size');
  await screenshot('workflow-requests-desktop');
  await page.goto(origin + '/next/#/materials/acceptance');
  await page.locator('[data-workflow="acceptance"][aria-busy="false"]').waitFor();
  await page.locator('.labos-name').first().waitFor();
  check((await page.locator('.labos-table').innerText()).includes('迁移二期待验收单') &&
    !(await page.locator('.labos-table').innerText()).includes('迁移合成申报单'), 'acceptance defaults to whole pending orders, excluding completed ones');
  await page.locator('input[aria-label="搜索业务记录"]').fill('no-match-synthetic');
  await page.locator('.search-button').click();
  await page.getByText('没有符合条件的记录', { exact: true }).waitFor();
  await checkEmpty('workflow desktop');
  check(await page.getByRole('button', { name: '清除筛选' }).isVisible(), 'workflow empty results retain a filter reset');
  await page.getByRole('button', { name: '清除筛选' }).click();
  await page.locator('.labos-name').first().waitFor();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(origin + '/next/#/materials/requests');
  await page.locator('[data-workflow="requests"][aria-busy="false"]').waitFor();
  const expandFilters = page.getByRole('button', { name: '展开筛选', exact: true });
  check(await expandFilters.isVisible(), 'phone secondary filters start collapsed');
  check(!await page.locator('input[aria-label="开始日期"]').isVisible(), 'collapsed phone dates do not consume space');
  const beforeExpansion = page.url();
  await expandFilters.click();
  const dateBounds = await Promise.all(['开始日期', '结束日期'].map(name => page.locator(`input[aria-label="${name}"]`).boundingBox()));
  check(dateBounds.every(Boolean) && Math.abs(dateBounds[0].y - dateBounds[1].y) < 2,
    'phone from and to dates share one row', dateBounds);
  check(page.url() === beforeExpansion, 'expanding secondary filters does not submit');
  await page.locator('input[aria-label="开始日期"]').fill('2026-11-15');
  await page.locator('input[aria-label="开始日期"]').press('Tab');
  await page.locator('input[aria-label="结束日期"]').fill('2026-11-14');
  await page.locator('input[aria-label="结束日期"]').press('Tab');
  await page.getByRole('button', { name: '收起筛选', exact: true }).click();
  let invalidDateReads = 0;
  const invalidDateRead = request => { if (request.url().includes('/api/materials/requests?')) invalidDateReads++; };
  page.on('request', invalidDateRead);
  await page.locator('.search-button').click();
  await page.locator('#labos-date-error').waitFor();
  check(await page.locator('input[aria-label="结束日期"]').isVisible() &&
    await page.locator('input[aria-label="结束日期"]').evaluate(node => node === document.activeElement),
    'submitting hidden invalid dates expands and focuses the error field');
  check(page.url() === beforeExpansion && invalidDateReads === 0, 'invalid dates do not submit a list request or change committed conditions');
  page.off('request', invalidDateRead);
  await screenshot('workflow-phone-invalid-dates');
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await page.locator('input[aria-label="结束日期"]').click();
    const calendar = page.locator('.labos-date-picker:visible .el-date-picker');
    await calendar.waitFor();
    await page.waitForTimeout(350);
    const bounds = await calendar.boundingBox();
    const cellWidth = await calendar.locator('.el-date-table td').first().evaluate(node => node.getBoundingClientRect().width);
    check(bounds.width >= 280 && bounds.x >= 0 && bounds.x + bounds.width <= width + 1 && cellWidth >= 30,
      `${width}: date picker is styled and framed within the viewport`, { bounds, cellWidth });
    const recordBounds = await page.locator('.labos-table tbody tr').first().boundingBox();
    const tableBounds = await page.locator('.labos-table').boundingBox();
    check(Math.abs(recordBounds.width - tableBounds.width) <= 2,
      `${width}: short workflow records use the full available mobile width`, { record: recordBounds.width, table: tableBounds.width });
    await screenshot('workflow-calendar-' + width);
    await page.keyboard.press('Escape');
  }
  await page.goto(origin + '/next/#/materials/acceptance');
  await page.locator('[data-workflow="acceptance"][aria-busy="false"]').waitFor();
  await page.locator('.labos-name').first().click();
  await page.locator('.labos-fields').waitFor();
  check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'workflow detail fits a phone viewport');
  try {
    await page.locator('.labos-table tbody td[data-label]').first().waitFor();
  } catch (error) {
    const dom = await page.evaluate(() => ({
      url: location.hash,
      tables: [...document.querySelectorAll('.labos-table')].map(node => ({
        headers: [...node.querySelectorAll('thead th')].map(cell => cell.textContent),
        cells: [...node.querySelectorAll('tbody td')].map(cell => ({
          text: cell.textContent, label: cell.getAttribute('data-label'), colspan: cell.getAttribute('colspan')
        })),
        html: node.outerHTML.slice(0, 16000)
      }))
    }));
    fs.writeFileSync(path.join(directory, 'workflow-mobile-dom.json'), JSON.stringify(dom, null, 2));
    await screenshot('workflow-mobile-failure');
    throw error;
  }
  check(await page.locator('.labos-table tbody td[data-label]').count() >= 8, 'workflow detail uses the same table with mobile field labels');
  await screenshot('workflow-acceptance-mobile');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(origin + '/next/#/materials/issues');
  await page.locator('[data-workflow="issues"][aria-busy="false"]').waitFor();
  await page.locator('.labos-name').first().waitFor();
  await page.locator('.labos-name').first().click();
  await page.locator('.labos-fields').waitFor();
  check(new URL(page.url()).hash.includes('/issues/' + issue.issue.id) &&
    (await page.locator('.labos-fields').innerText()).includes('迁移二期真实领用用途'), 'issue detail retains server identity and actual purpose');
  await screenshot('workflow-issue-desktop');
  await page.goto(origin + '/next/#/materials/inventory?q=' + encodeURIComponent('迁移物资') + '&page=1&pageSize=10');
  await page.locator('.labos-name').first().waitFor();

  for (const [width, height] of [[1440, 900], [1366, 650], [1024, 768], [900, 650], [768, 1024],
    [390, 844], [375, 812], [320, 740], [1366, 480]]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(400);
    const metrics = await page.evaluate(() => ({
      overflow: document.documentElement.scrollWidth > innerWidth + 1,
      headerHeight: document.querySelector('.labos-header').getBoundingClientRect().height,
      navWidth: document.querySelector('#app-sidebar .labos-native-nav').getBoundingClientRect().width,
      filters: document.querySelectorAll('.art-search-bar .el-form-item__label').length,
      controls: [...document.querySelectorAll('.art-search-bar .el-input__wrapper, .art-search-bar .el-select__wrapper, .labos-list-actions button')]
        .filter(node => node.getClientRects().length)
        .map(node => ({ width: node.getBoundingClientRect().width, height: node.getBoundingClientRect().height })),
      name: (() => {
        const button = document.querySelector('.labos-name');
        const text = button.querySelector('span').getBoundingClientRect();
        const bounds = button.getBoundingClientRect();
        const cell = button.closest('td').getBoundingClientRect();
        return { textTop: text.top, textBottom: text.bottom, top: bounds.top, bottom: bounds.bottom,
          cellTop: cell.top, cellBottom: cell.bottom };
      })(),
      first: [...document.querySelectorAll('.labos-table tbody tr:first-child td')].map(td => ({
        label: td.getAttribute('data-label'), width: td.getBoundingClientRect().width,
        right: td.getBoundingClientRect().right, align: getComputedStyle(td).textAlign
      }))
    }));
    await screenshot(`inventory-${width}x${height}`);
    check(!metrics.overflow, `${width}x${height}: no document horizontal overflow`, metrics);
    check(Math.abs(metrics.headerHeight - (width < 768 ? 64 : 72)) <= 1,
      `${width}x${height}: header stays at the agreed compact height`, metrics.headerHeight);
    if (width >= 768 && width < 1200) check(Math.abs(metrics.navWidth - 68) <= 1,
      `${width}x${height}: tablet navigation defaults to the compact width`, metrics.navWidth);
    check(metrics.first.length === 7 && metrics.first.every(cell => cell.width > 0), `${width}x${height}: seven business fields stay visible`);
    check(metrics.filters === 3, `${width}x${height}: all search filters are available`);
    check(metrics.name.textTop >= metrics.name.top - 1 && metrics.name.textBottom <= metrics.name.bottom + 1 &&
      metrics.name.top >= metrics.name.cellTop - 1 && metrics.name.bottom <= metrics.name.cellBottom + 1,
      `${width}x${height}: long material names are not clipped`, metrics.name);
    if (width < 768) check(metrics.first.every(cell => cell.label && cell.right <= width + 1), `${width}x${height}: mobile fields have labels and fit`, metrics);
    if (width < 768) check(metrics.first.every(cell => cell.align === 'left'), `${width}x${height}: field labels and values share the left edge`, metrics);
    if (width < 768) check(metrics.controls.every(control => control.width >= 44 && control.height >= 44),
      `${width}x${height}: search and refresh touch targets are at least 44px`, metrics.controls);
    if (width === 390) {
      const expanded = await page.getByRole('button', { name: '展开或收起导航' }).getAttribute('aria-expanded');
      check(expanded === 'false', 'mobile navigation starts closed', expanded);
      await page.getByRole('button', { name: '展开或收起导航' }).click();
      const drawerClose = page.getByRole('dialog', { name: '主导航' }).getByRole('button', { name: '关闭导航' });
      await drawerClose.waitFor();
      await page.waitForTimeout(400);
      const menuBounds = await page.locator('#app-sidebar .labos-native-nav').boundingBox();
      check(menuBounds.width >= 200 && menuBounds.x >= 0 && menuBounds.x + menuBounds.width <= width,
        'mobile navigation settles fully inside the viewport', menuBounds);
      const closeBounds = await drawerClose.boundingBox();
      check(closeBounds.x >= 0 && closeBounds.x + closeBounds.width <= width && closeBounds.width >= 44 && closeBounds.height >= 44,
        'mobile drawer close stays on screen with a 44px touch target', closeBounds);
      check(await page.locator('#app-main').evaluate(node => node.inert), 'open mobile navigation protects the background');
      await screenshot('mobile-navigation');
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => !document.querySelector('#app-main').inert);
      check(await page.getByRole('button', { name: '展开或收起导航' }).evaluate(node => node === document.activeElement),
        'Escape closes mobile navigation and restores focus');
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await navigateMenu('物资信息库');
  await page.route('**/api/materials/catalog?**', route => route.fulfill({
    status: 503, contentType: 'application/json', body: JSON.stringify({ error: 'synthetic read unavailable' })
  }));
  await page.getByRole('button', { name: '刷新列表' }).click();
  await page.getByRole('alert').filter({ hasText: 'synthetic read unavailable' }).waitFor();
  check(!await page.locator('.el-empty').count(), 'a failed read is not presented as an empty successful result');
  await page.unroute('**/api/materials/catalog?**');
  await page.getByRole('button', { name: '重新查询' }).click();
  await page.locator('.labos-name').first().waitFor();
  await page.locator('.art-search-bar input[aria-label="搜索名称、编码、规格"]').fill('不存在的合成关键字');
  await page.locator('.art-search-bar .search-button').click();
  await page.getByText('没有符合条件的记录', { exact: true }).waitFor();
  await checkEmpty('catalog desktop');
  check(await page.getByRole('button', { name: '清除筛选' }).isVisible(), 'filtered empty state offers a working reset');
  await page.getByRole('button', { name: '清除筛选' }).click();
  await page.locator('.labos-name').first().waitFor();
  await page.locator('.labos-name').filter({ hasText: '迁移物资 01' }).click();
  await page.locator('.labos-fields').waitFor();
  check((await page.locator('.labos-fields').innerText()).includes('7732-18-5'), 'catalog details retain laboratory fields');
  check((await page.locator('.labos-fields').innerText()).includes('合成物资完整备注。'.repeat(25)), 'details show the full untruncated remark');
  await screenshot('catalog-detail-desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForFunction(() =>
    document.querySelector('[aria-label="展开或收起导航"]')?.getAttribute('aria-expanded') === 'false');
  await page.waitForTimeout(400);
  check(await page.locator('#app-sidebar .labos-native-nav').evaluate(node => node.getBoundingClientRect().width <= 2),
    'mobile detail is not covered by a closing navigation panel');
  await screenshot('catalog-detail-mobile');
  check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), 'long catalog detail fits mobile');
  await page.setViewportSize({ width: 1440, height: 900 });

  await page.route('**/api/auth/logout', route => route.fulfill({
    status: 503, contentType: 'application/json',
    body: JSON.stringify({ error: 'synthetic logout unknown', uncertain: true })
  }));
  await page.locator('summary[aria-label="账户菜单"]').click();
  check(await page.locator('.labos-version').isVisible(), 'version is available inside the single account menu');
  await page.keyboard.press('Escape');
  check(await page.locator('summary[aria-label="账户菜单"]').evaluate(node => node === document.activeElement),
    'Escape closes the account menu and restores focus');
  check(!await page.getByRole('button', { name: '退出登录' }).isVisible(), 'account menu is closed after Escape');
  await logout();
  await page.getByRole('alert').filter({ hasText: 'synthetic logout unknown' }).waitFor();
  check(await page.locator('.labos-account-name').isVisible(), 'failed logout does not pretend the server session ended');
  await page.unroute('**/api/auth/logout');
  await logout();
  await page.locator('#labos-username').waitFor();
  await login('art-reader', 'synthetic-art-reader-password');
  await navigateMenu('库存台账');
  await page.locator('.labos-name').first().click();
  await page.locator('.labos-fields').waitFor();
  check(!(await page.locator('.labos-fields').innerText()).includes('金额'), 'read-only identity cannot see restricted amounts');
  const readerStock = await api('GET', '/api/materials/stock/batches?detail=1');
  check(readerStock.items.every(row => !['amountCents', 'amount_cents', 'cents', 'amount'].some(key => Object.hasOwn(row, key))),
    'amount restriction is enforced by the real API');
  const storage = await page.evaluate(() => Object.values(localStorage).join(' '));
  check(!storage.includes('art-reader') && !storage.includes('合成只读人员') && !storage.includes('synthetic-art-reader-password'),
    'identity and credentials are not persisted in browser storage');
  await logout();
  await page.locator('#labos-username').waitFor();
  await page.route('**/api/auth/login', route => route.abort());
  await page.locator('#labos-username').fill('art-reader');
  await page.locator('#labos-password').fill('synthetic-art-reader-password');
  await page.locator('.labos-login-submit').click();
  await page.getByRole('button', { name: '检查登录状态' }).waitFor();
  check(await page.locator('#labos-password').inputValue() === 'synthetic-art-reader-password',
    'lost login response retains input and requires explicit state check');
  await page.unroute('**/api/auth/login');
  await page.getByRole('button', { name: '检查登录状态' }).click();
  await login('art-reader', 'synthetic-art-reader-password');
  await navigateMenu('库存台账');
  await api('POST', '/api/auth/logout');
  await page.getByRole('button', { name: '刷新列表' }).click();
  await page.getByRole('dialog', { name: '重新验证账号', exact: true }).waitFor();
  check(!await page.locator('.labos-table').count(), 'expired server session removes old business data');
  check(errors.length === 0, 'no uncaught browser exceptions');
  check(external.length === 0, 'no external mock, font or icon requests');
  t.diagnostic(`Art UI evidence: ${directory}; ${checks.length} checks`);
});
