const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')
const seed = require('./layout-fixtures.cjs')
const { LABOS_UI_URL: base, LABOS_UI_TOKEN: token, LABOS_LAYOUT_KEEPER_TOKEN: keeper, LABOS_UI_LAYOUT: mode, LABOS_UI_LAYOUT_OUTPUT: output } = process.env
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.ok(token && output && ['baseline', 'check'].includes(mode))

async function main() {
  const fixture = mode === 'check' ? await seed(base, token, keeper) : null
  const browser = await chromium.launch({ channel: 'msedge', headless: true, args: ['--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream'] })
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, permissions: ['camera'], reducedMotion: 'reduce' })
    await page.context().addCookies([{ name: 'LabOS-WZ-Token', value: token, url: base, sameSite: 'Strict' }])
    const errors = []
    const overflows = []
    const requests = []
    page.on('pageerror', error => { errors.push(error.message); console.error(error.message) })
    page.on('request', request => requests.push(new URL(request.url())))
    const screenshot = name => page.screenshot({ path: path.join(output, `${mode}-${page.viewportSize().width}-${name}.png`), animations: 'disabled' })
    function issueForm(lot, stock, borrow = false) {
      return '/materials/issues/new/workbench?' + new URLSearchParams({ ...lot, stockId: stock.stockId, ...(borrow ? { usage: 'borrow' } : {}) })
    }
    const row = text => page.locator('.el-table__body tr').filter({ hasText: text }).first()
    const compactRow = record => record.evaluate(element => getComputedStyle(element).display === 'grid')
    const inViewport = locator => locator.evaluate(element => {
      const box = element.getBoundingClientRect()
      return box.width > 0 && box.height > 0 && box.top >= 0 && box.bottom <= innerHeight + 1
    })
    async function separateColumns(record, fields, desktop = false) {
      for (const [label, value] of Object.entries(fields)) {
        const cell = record.locator(`td[data-label="${label}"]`)
        assert.equal(await cell.count(), 1, `expected one independent ${label} column`)
        if (value) assert.ok((await cell.innerText()).includes(value), `${label} must show ${value}`)
        if (page.viewportSize().width < 768) assert.equal(await cell.evaluate(el => getComputedStyle(el, '::before').content), JSON.stringify(label))
      }
      if (desktop && page.viewportSize().width >= 1366) assert.ok(await record.locator('xpath=ancestor::div[contains(@class,"el-table__inner-wrapper")]').locator('thead').isVisible(), 'wide desktop must still show a table header')
    }
    async function fit(name) {
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
      const widths = await page.evaluate(() => {
        const main = document.querySelector('#app-main')
        const tables = [...document.querySelectorAll('.el-table__body-wrapper .el-scrollbar__wrap')]
          .filter(el => el.clientWidth && el.querySelector('tbody tr'))
          .map(el => [el.scrollWidth, el.clientWidth, el.closest('.el-table').querySelector('thead')?.textContent || '表格'])
        const actions = [...document.querySelectorAll('.labos-row-actions')]
          .filter(el => el.clientWidth).map(el => [el.scrollWidth, el.clientWidth, '操作列'])
        return [[document.documentElement.scrollWidth, innerWidth, '页面'], [main.scrollWidth, main.clientWidth, '工作区'], ...tables, ...actions]
      })
      const failures = widths.filter(([used, available]) => used > available + 1)
      if (failures.length) {
        const message = `${page.viewportSize().width}px ${name}: horizontal overflow ${JSON.stringify(failures)}`
        overflows.push(message)
        console.error(message)
      }
    }
    async function visit(name, url, ready) {
      await page.goto(`${base}/?layout=${name}#${url}`)
      try {
        await ready().first().waitFor({ timeout: 10000 })
        await page.locator('#app-content [aria-busy="true"]').first().waitFor({ state: 'hidden', timeout: 5000 })
        await page.locator('#app-content .el-loading-mask').first().waitFor({ state: 'hidden', timeout: 5000 })
      } catch (error) {
        await screenshot(`error-${name}`)
        throw new Error(`${name}: ${(await page.locator('#app-content').innerText()).slice(0, 1200)}\n${error.message}`)
      }
      if (fixture) await fit(name)
      if (widthsForScreenshots.has(page.viewportSize().width)) await screenshot(name)
    }
    const widthsForScreenshots = new Set([1440, 390, 320])
    for (const width of fixture ? [1440, 1366, 1024, 900, 390, 320] : [...widthsForScreenshots]) {
      await page.setViewportSize({ width, height: 720 })
      if (width === 1440 || width === 390) {
        const login = await browser.newPage({ viewport: page.viewportSize() })
        await login.goto(`${base}/#/auth/login`)
        await login.getByLabel('账号', { exact: true }).waitFor()
        await login.screenshot({ path: path.join(output, `${mode}-${width}-login.png`) })
        await login.close()
      }
      await visit('inventory', '/materials/inventory', () => fixture ? row('2 个开封余量') : page.getByRole('button', { name: '库存管理' }))
      if (fixture) {
        const stock = row('2 个开封余量')
        const compact = await compactRow(stock)
        const essentials = { '在库': '2.96', '规格': fixture.spec, '存放位置': fixture.location, '有效期': fixture.returnDate, '物资状态': '2 个开封余量' }
        await separateColumns(stock, compact ? essentials : { ...essentials, '入库日期': '', '单位': '瓶', '厂家': fixture.manufacturer, '备注': '这是一段完整库存备注' }, true)
        assert.equal(await stock.locator('td[data-label="借出未还"], td[data-label="在库＋借出"]').count(), 0)
        if (compact) assert.equal(await stock.locator('td[data-label="备注"]').isVisible(), false)
        if (width === 320) {
          const firstStockAction = page.locator('.stock-list .el-table__body tbody tr').first().getByRole('button', { name: '申请领用或借用' })
          assert.ok(await inViewport(firstStockAction), 'first stock action must be visible without scrolling at 320×720')
        }
        assert.equal((await stock.locator('td[data-label="物资名称"]').innerText()).trim(), fixture.reagent.name)
      }
      await visit('requests', '/materials/requests', () => fixture ? row('界面测试申报') : page.getByRole('button', { name: '新建申报单' }))
      if (fixture) await separateColumns(row('界面测试申报'), { '申报人': '布局测试物资管理员', '申报时间': '', '单号': '', '明细数': '1', '验收进度': '部分验收' }, true)
      await visit('acceptance', '/materials/acceptance', () => fixture ? row('界面测试申报') : page.getByRole('tab', { name: '历史事件' }))
      await visit('issues', '/materials/issues', () => fixture ? row('界面检测夹具') : page.getByRole('button', { name: '申请领用／借用', exact: true }))
      await visit('workbench', '/materials/requests/new/workbench', () => page.getByRole('button', { name: '添加物资', exact: true }))
      await visit('company', '/materials/purchase-catalog', () => page.getByRole('button', { name: '导入档案' }))
      await visit('opening', '/materials/tools?mode=openings', () => page.getByRole('button', { name: '新建期初单' }))
      await visit('accounts', '/management/accounts', () => page.getByRole('button', { name: '新增账号' }))
      if (!fixture) continue
      await visit('batch', '/materials/tools?mode=batches', () => row('LAYOUT-REAGENT'))
      const batch = row('LAYOUT-REAGENT')
      await separateColumns(batch, { '规格': fixture.spec, '单位': '瓶', '厂家': fixture.manufacturer, '区域': '分析实验室', '仓库': '', '批次': 'LAYOUT-REAGENT', '有效期': fixture.returnDate, '位置': fixture.location, '金额（元）': '' }, true)
      const more = batch.getByRole('button', { name: '更多操作' })
      const buttons = ['批次标签', '领用', '流水', '更多操作'].map(name => batch.getByRole('button', { name, exact: true }))
      const boxes = await Promise.all(buttons.map(button => button.boundingBox()))
      assert.ok(boxes.every(box => box && Math.abs(box.y + box.height / 2 - boxes[0].y - boxes[0].height / 2) <= 4), 'three primary actions and more must stay on one line')
      if (width < 768) assert.ok(boxes.every(box => box.width >= 44 && box.height >= 44), 'touch actions must be tappable')
      if (width === 1440 || width === 390) {
        if (width === 1440) { await more.focus(); await more.press('Enter') } else await more.click()
        assert.equal(await page.getByRole('menuitem', { name: '领用', exact: true }).count(), 0, 'the menu must not duplicate a primary action')
        await page.getByRole('menuitem', { name: '手机扫码标签' }).click()
        const dialog = page.getByRole('dialog', { name: '生成手机扫码标签' })
        await dialog.getByLabel('手机可访问的系统地址').waitFor()
        await dialog.getByRole('button', { name: '关闭此对话框' }).click()
      }
      await visit('units', '/materials/tools?mode=units', () => row(fixture.units.units[0].code))
      await separateColumns(row(fixture.units.units[0].code), { '单件码': fixture.units.units[0].code, '规格': '不锈钢 150 mm', '厂家': fixture.manufacturer, '批次': 'LAYOUT-TOOLS' }, true)
      await visit('prices', '/materials/prices', () => row('LAYOUT-OTHER'))
      await visit('incidents', '/materials/incidents', () => row('隔离夹具磨损'))
      await visit('acceptance-entry', `/materials/acceptance/${fixture.order.id}/workbench`, () => row(fixture.reagent.name))
      const receiptRow = row(fixture.reagent.name)
      const receiptEssentials = { '剩余量': '2', '合格量': '' }
      await separateColumns(receiptRow, await compactRow(receiptRow) ? receiptEssentials : { ...receiptEssentials, '规格': fixture.spec, '单位': '瓶', '申报量': '3', '已验量': '1', '实付（元）': '', '金额待补': '', '申报厂家': fixture.manufacturer, '实到厂家': '', '存放位置': '' }, true)
      if (width === 320) {
        const select = receiptRow.getByRole('checkbox', { name: `本次到货选择${fixture.reagent.name}` }).locator('xpath=ancestor::label[1]')
        assert.ok(await inViewport(select), 'first receipt checkbox must be visible without scrolling at 320×720')
        await select.click()
        assert.ok(await inViewport(page.getByRole('button', { name: '确认验收入库' })), 'submit must be visible after a narrow-screen selection')
        await select.click()
        page.once('dialog', confirm => confirm.accept())
      }
      if (width === 1440 || width === 390) {
        await visit('request-entry', `/materials/requests/${fixture.order.id}/workbench`, () => row(fixture.reagent.name))
        await separateColumns(row(fixture.reagent.name), { '规格': fixture.spec, '单位': '瓶', '申报量': '3', '已验量': '1', '剩余量': '2', '厂家': fixture.manufacturer, '区域': '分析实验室', '仓库': '', '物资编码': '' }, true)
        await visit('acceptance-events', '/materials/acceptance?view=events', () => row(fixture.reagent.name))
        await separateColumns(row(fixture.reagent.name), { '日期': '', '办理人': '', '合格量': '1', '拒收量': '0', '结案量': '0' }, true)
      }
      await visit('counts', '/materials/inventory-counts', () => row('界面测试盘点'))
      await row('界面测试盘点').getByRole('button', { name: '查看' }).click()
      await row('LAYOUT-REAGENT').waitFor()
      await fit('count-lines')
      if (width === 320) {
        await page.getByRole('button', { name: '追加批次', exact: true }).click()
        const picker = page.getByRole('dialog', { name: '追加盘点批次' })
        const extra = picker.locator('.el-table__body tr').filter({ hasText: 'LAYOUT-OTHER' })
        try { await extra.waitFor({ timeout: 5000 }) } catch (error) { await screenshot('error-count-picker'); throw error }
        await fit('count-picker')
        for (const control of [picker.locator('.el-dialog__title'), picker.getByRole('button', { name: '关闭此对话框' }), picker.getByRole('button', { name: '追加批次', exact: true })]) {
          assert.ok(await control.evaluate(el => { const box = el.getBoundingClientRect(); return box.top >= 0 && box.bottom <= innerHeight + 1 }), 'count picker title, close and footer must be within the viewport')
        }
        assert.ok(await picker.getByRole('row').filter({ hasText: 'LAYOUT-REAGENT' }).getByRole('checkbox').isDisabled())
        try { await extra.locator('.el-checkbox').click({ timeout: 5000 }) } catch (error) { await screenshot('error-count-click'); throw error }
        await picker.getByText(/已选 1 项/).waitFor()
        await screenshot('count-picker')
        await picker.getByRole('button', { name: '追加批次', exact: true }).click()
        await picker.waitFor({ state: 'hidden' })
        const added = row('LAYOUT-OTHER')
        await added.getByRole('button', { name: '更多操作' }).click()
        page.once('dialog', confirm => confirm.accept())
        await page.getByRole('menuitem', { name: '移除' }).click()
        await added.waitFor({ state: 'hidden' })
      }
      await visit('families', '/materials/families', () => page.getByRole('button', { name: '展开批次' }))
      await page.locator('article.family-card').filter({ hasText: fixture.reagent.name }).getByRole('button', { name: '展开批次' }).click()
      await row('LAYOUT-REAGENT').waitFor()
      await fit('family-batches')
      await visit('issue-form', issueForm(fixture.reagentLot, fixture.opened), () => page.getByRole('button', { name: '提交领用申请' }))
      const submit = page.getByRole('button', { name: '提交领用申请' })
      assert.ok(await submit.isEnabled(), 'chosen stock must carry to the form')
      assert.match(await page.locator('.issue-stock-summary').innerText(), new RegExp(`批号：LAYOUT-REAGENT.*有效期：${fixture.returnDate}`))
      assert.ok(await submit.evaluate(el => el.getBoundingClientRect().bottom <= innerHeight), `short issue form overflows the first screen at ${width}px`)
      await visit('borrow-form', issueForm(fixture.toolLot, fixture.units, true), () => page.getByRole('button', { name: '提交借用申请' }))
      const borrow = page.getByRole('button', { name: '提交借用申请' })
      assert.ok(await borrow.isEnabled())
      assert.match(await page.locator('.issue-stock-summary').innerText(), /批号：LAYOUT-TOOLS.*有效期：未填写/)
      assert.ok(await borrow.evaluate(el => el.getBoundingClientRect().bottom <= innerHeight), `short borrow form overflows the first screen at ${width}px`)
      await visit('roles', '/management/roles', () => page.getByRole('button', { name: '配置权限' }))
      if (width === 320) {
        await page.getByRole('button', { name: '配置权限' }).first().click()
        const roleEditor = page.getByRole('dialog')
        await roleEditor.waitFor()
        assert.ok(await inViewport(roleEditor.getByRole('button', { name: '保存权限' })))
        await roleEditor.getByRole('button', { name: '取消' }).click()
        await roleEditor.waitFor({ state: 'hidden' })
        await visit('navigation', '/management/navigation', () => page.getByRole('button', { name: '新增导航' }))
        const addNavigation = page.getByRole('button', { name: '新增导航' })
        assert.ok(await inViewport(addNavigation), 'add navigation must be available above the list')
        await addNavigation.click()
        const navEditor = page.getByRole('dialog', { name: '新增导航' })
        await navEditor.waitFor()
        assert.ok(await inViewport(navEditor.getByRole('button', { name: '新增导航' })))
        await navEditor.getByRole('button', { name: '取消' }).click()
        await navEditor.waitFor({ state: 'hidden' })
      }
      await visit('catalog', '/materials/tools?mode=catalog', () => row(fixture.reagent.name))
      await separateColumns(row(fixture.reagent.name), { '物资编码': '', '规格': fixture.spec, '单位': '瓶' }, true)
      for (const name of ['编辑', '包装码', '库存预警', '更多操作']) assert.ok(await row(fixture.reagent.name).getByRole('button', { name, exact: true }).isVisible())
      await visit('datahub', '/datahub', () => page.getByRole('heading', { name: '物资完整备份', exact: true }))
      await visit('assets', '/records/assets', () => row('界面校准设备'))
      await separateColumns(row('界面校准设备'), { '编号': 'UI-EQUIP-01', '型号': '台式测试仪 QA-150', '阶段': '', '状态': '使用中', '责任人': '设备负责人', '地点': fixture.location }, true)
      await visit('audit', '/audit', () => row('业务记录'))
      await separateColumns(row('业务记录'), { '时间': '', '用户': '', '操作': '新增', '对象模块': '业务记录', '对象编号': '' }, true)
    }
    if (mode === 'check') {
      await page.setViewportSize({ width: 1536, height: 746 })
      requests.length = 0
      await page.goto(`${base}/?layout=stock-detail#/materials/inventory`)
      await page.getByRole('button', { name: '2 个开封余量' }).click()
      const firstMovement = page.locator('.labos-detail .el-table__body tbody tr').first()
      await firstMovement.waitFor()
      assert.ok(await inViewport(firstMovement), 'desktop stock detail must show the first movement without scrolling')
      assert.ok(await inViewport(page.locator('.stock-facts dt').filter({ hasText: '存放位置' })))
      await page.setViewportSize({ width: 390, height: 844 })
      const batchDetails = page.locator('.detail-extras > summary')
      assert.ok(await inViewport(batchDetails), 'batch and opened-bottle details must be reachable before the history list')
      await batchDetails.click()
      await page.getByText('300 mL', { exact: false }).first().waitFor()
      await page.getByText('180 mL', { exact: false }).first().waitFor()
      await page.getByText(fixture.note).first().waitFor()
      assert.ok(!requests.some(url => /\/materials\/(categories|regions)$/.test(url.pathname)), 'inventory reuses the dictionaries in meta')
      assert.match(await page.locator('.stock-facts').innerText(), /LAYOUT-REAGENT/)
      await fit('inventory-detail')
      await screenshot('inventory-detail')
      await page.getByRole('button', { name: '借用', exact: true }).click()
      await page.getByRole('button', { name: '提交借用申请' }).waitFor()
      assert.match(await page.locator('.issue-stock-summary').innerText(), /LAYOUT-REAGENT/)
      const batchInput = page.getByRole('combobox', { name: '库存批次' })
      await batchInput.fill(fixture.reagent.name)
      const option = page.locator('.labos-batch-options [role="option"]').filter({ hasText: '批号：LAYOUT-OTHER' })
      await option.waitFor()
      assert.match(await option.innerText(), /有效期：未填写/)
      assert.equal(await option.evaluate(el => getComputedStyle(el).whiteSpace), 'normal')
      await option.click()
      assert.match(await page.locator('.issue-stock-summary').innerText(), /批号：LAYOUT-OTHER/)
      page.once('dialog', confirm => confirm.accept())
      await page.goto(`${base}/#/materials/inventory`)
      const scan = page.locator('.labos-header-scan')
      await scan.locator('svg').waitFor({ timeout: 10000 })
      await scan.click()
      const scanner = page.getByRole('dialog', { name: '扫描条码 / 二维码' })
      await scanner.locator('video').waitFor({ state: 'visible' })
      await page.waitForFunction(() => document.querySelector('video')?.srcObject?.getVideoTracks()[0].readyState === 'live')
      await scanner.screenshot({ path: path.join(output, 'check-390-scanner.png'), animations: 'disabled' })
      await scanner.getByRole('button', { name: '关闭此对话框' }).click()
      await scanner.waitFor({ state: 'hidden' })

      const acceptPage = await browser.newPage({ viewport: { width: 390, height: 720 }, hasTouch: true })
      await acceptPage.context().addCookies([{ name: 'LabOS-WZ-Token', value: keeper, url: base, sameSite: 'Strict' }])
      await acceptPage.goto(`${base}/#/materials/acceptance/${fixture.order.id}/workbench`)
      await acceptPage.getByRole('button', { name: '批次／差异' }).click()
      await acceptPage.waitForFunction(() => document.activeElement?.matches('[data-receipt-item]'))
      await acceptPage.getByRole('button', { name: `收起${fixture.reagent.name}批次与差异` }).click()
      const checkbox = acceptPage.getByRole('checkbox', { name: `本次到货选择${fixture.reagent.name}` })
      await checkbox.locator('xpath=ancestor::label[1]').click()
      assert.ok(await checkbox.isChecked(), 'touch selection must reach the acceptance checkbox')
      await acceptPage.getByLabel(`${fixture.reagent.name}本次合格数量`).fill('1')
      await acceptPage.getByLabel(`${fixture.reagent.name}实付总额`).fill('8')
      acceptPage.once('dialog', confirm => confirm.accept())
      let accepted
      try {
        [accepted] = await Promise.all([
          acceptPage.waitForResponse(response => response.url().endsWith('/receipts/confirm') && response.request().method() === 'POST', { timeout: 10000 }),
          acceptPage.getByRole('button', { name: '确认验收入库' }).click()
        ])
      } catch (error) {
        await acceptPage.screenshot({ path: path.join(output, 'check-390-error-receipt.png') })
        throw new Error(`${error.message}\n${(await acceptPage.locator('.receipt-blockers').allTextContents()).join('\n')}`)
      }
      const result = await accepted.json()
      assert.equal(result.code, 200, result.msg)
      await acceptPage.close()

      for (let index = 0; index < 11; index++) {
        const response = await page.request.post(`${base}/api/lab/materials/catalog`, { headers: { Authorization: `Bearer ${token}` }, data: { name: `列表分页样品 ${index}`, spec: '分页测试', unit: '件', categoryId: fixture.reagent.catalog.categoryId, trackingMode: 'quantity' } })
        const result = await response.json()
        assert.equal(result.code, 200, result.msg)
      }
      await page.goto(`${base}/#/materials/tools?mode=catalog`)
      const next = page.locator('.native-material-tools .btn-next')
      await next.waitFor()
      requests.length = 0
      const catalogResponse = page.waitForResponse(response => /\/materials\/catalog\?/.test(response.url()) && new URL(response.url()).searchParams.get('page') === '2')
      await next.click()
      assert.equal((await catalogResponse).status(), 200)
      const listReads = requests.filter(url => /\/materials\/(catalog|meta|categories|regions|storage-places|suppliers)$/.test(url.pathname))
      assert.deepEqual(listReads.map(url => url.pathname.split('/').at(-1)), ['catalog'])
      assert.equal(listReads[0].searchParams.get('pageSize'), '10')
      requests.length = 0
      await page.goto(`${base}/#/materials/tools?mode=catalog&id=${fixture.reagent.id}`)
      const edit = page.getByRole('dialog', { name: '编辑物资资料' })
      await edit.getByLabel('物资名称').waitFor()
      assert.equal(await edit.getByLabel('物资名称').inputValue(), fixture.reagent.name)
      assert.ok(requests.some(url => url.pathname.endsWith(`/materials/catalog/${fixture.reagent.id}`)), 'catalog edit opened by ID must request a single catalog')
      assert.ok(!requests.some(url => url.pathname.endsWith('/materials/catalog') && url.searchParams.get('pageSize') === '200'))
      await edit.getByRole('button', { name: '取消' }).click()
      await page.goto(`${base}/#/materials/tools?mode=catalog`)
      const template = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: '下载导入模板', exact: true }).click()]).then(([d]) => d)
      const exportCurrent = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: '导出当前档案' }).click()]).then(([d]) => d)
      assert.equal(template.suggestedFilename(), '物资信息模板.xlsx')
      assert.equal(exportCurrent.suggestedFilename(), '物资信息.xlsx')
      await page.getByRole('button', { name: '导入 Excel' }).click()
      const dialog = page.getByRole('dialog', { name: '导入物资信息' })
      const picker = dialog.getByLabel('选择 Excel .xlsx', { exact: true })
      const submit = dialog.getByRole('button', { name: '导入', exact: true })
      assert.ok(await submit.isDisabled())
      await picker.setInputFiles({ name: '无效.txt', mimeType: 'text/plain', buffer: Buffer.from('bad') })
      await dialog.getByText('请选择 .xlsx 文件。').waitFor()
      assert.ok(await submit.isDisabled())
      await dialog.screenshot({ path: path.join(output, 'check-390-import.png'), animations: 'disabled' })
    }
    assert.deepEqual(overflows, [])
    assert.deepEqual(errors, [])
    console.log(`PASS browser ${mode}: independent columns, three primary actions, no horizontal overflow, mobile count changes, first-screen forms and stock details`)
  } finally { await browser.close() }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
