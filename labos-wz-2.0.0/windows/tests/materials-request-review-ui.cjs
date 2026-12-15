const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { LABOS_UI_URL: base, LABOS_REQUEST_ID: requestId, LABOS_KEEPER_TOKEN: keeperToken,
  LABOS_DIRECTOR_TOKEN: directorToken, LABOS_UI_TOKEN: adminToken } = process.env
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.match(requestId, /^[1-9]\d*$/)

;(async () => {
  const browser = await chromium.launch({ channel: 'msedge', headless: true })
  try {
    for (const token of [directorToken, adminToken, keeperToken]) {
      assert.ok(token)
      const context = await browser.newContext({ viewport: { width: 390, height: 844 } })
      try {
        await context.addCookies([{ name: 'LabOS-WZ-Token', value: token, url: base, sameSite: 'Strict' }])
        const page = await context.newPage()
        await page.goto(`${base}/#/materials/requests/${requestId}/workbench`)
        await page.getByText('主任审核通过', { exact: true }).waitFor()
        await page.getByText('物资管理员 · 正式提交', { exact: true }).waitFor()
        const submit = page.getByRole('button', { name: '正式提交申报', exact: true })
        assert.equal(await submit.count(), token === keeperToken ? 1 : 0)
        if (token !== keeperToken) continue
        await submit.click()
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url().endsWith(`/requests/${requestId}/submit`) && r.request().method() === 'POST'),
          page.getByRole('button', { name: '确认正式提交申报', exact: true }).click()
        ])
        const result = await response.json()
        assert.equal(result.code, 200, result.msg)
        await page.getByText('已提交', { exact: true }).waitFor()
        await page.getByText(/^审核人：/).waitFor()
        await page.getByText(/^提交人：/).waitFor()
      } finally {
        await context.close()
      }
    }
    console.log('PASS request workbench shows submission only to the material keeper and displays both actors')
  } finally {
    await browser.close()
  }
})().catch(error => { console.error(error); process.exitCode = 1 })
