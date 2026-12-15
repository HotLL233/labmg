const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')
const base = process.env.LABOS_UI_URL
const assetId = process.env.LABOS_ASSET_ID

;(async () => {
  const browser = await chromium.launch({ channel: 'msedge', headless: true })
  try {
    const admin = await browser.newContext({ viewport: { width: 1280, height: 850 } })
    await admin.addCookies([{ name: 'LabOS-WZ-Token', value: process.env.LABOS_UI_TOKEN, url: base }])
    const page = await admin.newPage()
    await page.goto(base + '/#/management/roles')
    await page.getByRole('row').filter({ hasText: '普通角色' }).getByRole('button', { name: '配置权限' }).click()
    const read = page.getByRole('checkbox', { name: '查看设备台账和附件' })
    assert.equal(await read.isChecked(), true)
    const toggle = text => page.getByText(text, { exact: true }).click()
    await toggle('查看设备台账和附件')
    await toggle('新建、编辑设备及上传附件')
    assert.equal(await page.getByRole('button', { name: '保存权限' }).isDisabled(), true)
    await toggle('查看设备台账和附件')
    assert.equal(await page.getByRole('button', { name: '保存权限' }).isEnabled(), true)
    await toggle('新建、编辑设备及上传附件')
    const common = await browser.newContext({ viewport: { width: 390, height: 844 } })
    await common.addCookies([{ name: 'LabOS-WZ-Token', value: process.env.LABOS_COMMON_TOKEN, url: base }])
    const mobile = await common.newPage()
    await mobile.goto(base + '/#/records/assets')
    await mobile.getByRole('heading', { name: '设备管理', exact: true }).waitFor()
    await mobile.getByText('Smoke equipment', { exact: true }).waitFor()
    assert.equal(await mobile.getByRole('button', { name: '新增设备' }).count(), 0)
    assert.equal(await mobile.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true)
    if (assetId) {
      await mobile.getByRole('button', { name: 'Smoke equipment' }).click()
      await mobile.getByText('设备履历', { exact: true }).waitFor()
      assert.equal(await mobile.getByRole('button', { name: '新增履历' }).count(), 0)
      await page.close()
      const detail = await admin.newPage()
      await detail.emulateMedia({ reducedMotion: 'reduce' })
      detail.setDefaultTimeout(10000)
      const requests = [], errors = []
      detail.on('request', request => requests.push(new URL(request.url()).pathname))
      detail.on('pageerror', error => errors.push(error.message))
      for (const width of [1440, 390, 320]) {
        await detail.setViewportSize({ width, height: 720 })
        requests.length = 0
        await detail.goto(`${base}/?asset-layout=${width}#/records/assets?record=${assetId}`)
        const add = detail.getByRole('button', { name: '新增履历' })
        await add.waitFor()
        await detail.getByText('校准待处理', { exact: true }).first().waitFor()
        assert.ok(requests.includes(`/api/lab/records/${assetId}/service-history`))
        assert.ok(!requests.includes('/api/lab/records') && !requests.includes('/api/records'), 'detail must not request the device list')
        const contrast = await add.evaluate(button => {
          function luminance(color) {
            const channels = color.match(/\d+/g).slice(0, 3).map(channel => Number(channel) / 255)
            const linear = channels.map(value => value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4)
            return .2126 * linear[0] + .7152 * linear[1] + .0722 * linear[2]
          }
          const style = getComputedStyle(button)
          const light = luminance(style.color), dark = luminance(style.backgroundColor)
          return (Math.max(light, dark) + .05) / (Math.min(light, dark) + .05)
        })
        assert.ok(contrast >= 4.5, `primary contrast ${contrast.toFixed(2)}:1 at ${width}px`)
        await add.click()
        const form = detail.getByRole('dialog', { name: '新增设备履历' })
        const save = form.getByRole('button', { name: '保存履历' })
        const close = form.getByRole('button', { name: '关闭此对话框' })
        await save.waitFor()
        await detail.locator('.dialog-fade-enter-active').first().waitFor({ state: 'hidden' })
        if (process.env.LABOS_UI_LAYOUT_OUTPUT) await detail.screenshot({ path: path.join(process.env.LABOS_UI_LAYOUT_OUTPUT, `check-${width}-asset-history.png`), animations: 'disabled' })
        for (const control of [form.locator('.el-dialog__title'), close, save]) {
          const bounds = await control.boundingBox()
          assert.ok(bounds && bounds.y >= 0 && bounds.y + bounds.height <= 721 && bounds.x >= 0 && bounds.x + bounds.width <= width + 1,
            `dialog clipping at ${width}px: ${JSON.stringify(bounds)}`)
        }
        if (width !== 320) { await close.click(); continue }
        await form.getByLabel('校准机构').fill('手机端校准机构')
        await form.getByRole('combobox', { name: '校准结论' }).press('Enter')
        await detail.getByRole('option', { name: '合格', exact: true }).click()
        await form.getByLabel('证书编号').fill('UI-CAL-' + '0123456789'.repeat(9))
        await form.getByText('仅补录历史').click()
        await save.click()
        await form.waitFor({ state: 'hidden' })
        const expanded = detail.locator('.asset-timeline .el-collapse-item.is-active')
        await expanded.getByRole('button', { name: '上传证书' }).click()
        const fileName = '校准证书-' + 'LAB-2026-1234567890'.repeat(5) + '.pdf'
        const pdf = Buffer.from('%PDF-1.7\ncertificate UI fixture')
        await expanded.getByLabel('选择附件').setInputFiles({ name: fileName, mimeType: 'application/pdf', buffer: pdf })
        assert.ok(await detail.getByRole('radio', { name: '全部', exact: true }).isDisabled(), 'pending upload must not be hidden by filter')
        await expanded.getByRole('button', { name: '上传', exact: true }).click()
        await expanded.getByText(fileName, { exact: true }).waitFor()
        const [certificate] = await Promise.all([detail.waitForEvent('download'), expanded.getByRole('button', { name: '下载' + fileName }).click()])
        assert.equal(certificate.suggestedFilename(), fileName)
        assert.equal(await detail.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true)
      }
      assert.deepEqual(errors, [])
    }
    console.log('PASS Chinese roles, read-only route, single-device requests and asset form at 1440/390/320px')
  } finally { await browser.close() }
})().catch(error => { console.error(error); process.exitCode = 1 })
