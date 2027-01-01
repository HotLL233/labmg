const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { LABOS_UI_URL: base, LABOS_AUTH_USERNAME: username, LABOS_AUTH_PASSWORD: password, LABOS_AUTH_PROFILE: profile } = process.env
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.ok(username && password && profile)
const target = `${base}/#/materials/inventory`
const cookieName = 'LabOS-WZ-Token'
const accountKey = 'labos-wz:remembered-account'

;(async () => {
  const open = () => chromium.launchPersistentContext(profile, { channel: 'msedge', headless: true })
  let context = await open()
  try {
    let page = context.pages()[0]
    await page.goto(target)
    let form = page.locator('.labos-login-form')
    await form.waitFor()
    assert.equal(await form.locator('[name=username]').getAttribute('autocomplete'), 'username')
    assert.equal(await form.locator('[name=password]').getAttribute('autocomplete'), 'current-password')
    await form.locator('label.el-checkbox').filter({ hasText: '记住账号' }).click()
    await form.locator('label.el-checkbox').filter({ hasText: '保持登录 7 天' }).click()
    assert.ok(await page.getByRole('checkbox', { name: '记住账号' }).isChecked())
    assert.ok(await page.getByRole('checkbox', { name: '保持登录 7 天' }).isChecked())
    await form.locator('[name=username]').evaluate((element, value) => { element.value = value }, username)
    await form.locator('[name=password]').evaluate((element, value) => { element.value = value }, password)
    await form.getByRole('button', { name: '登录', exact: true }).click()
    await page.waitForURL('**/#/materials/inventory')
    await page.getByRole('heading', { name: '库存台账' }).waitFor()
    const auth = (await context.cookies(base)).find(cookie => cookie.name === cookieName)
    assert.ok(auth && auth.expires - Date.now() / 1000 >= 604700, 'session cookie must last seven days')
    assert.equal(await page.evaluate(key => localStorage.getItem(key), accountKey), username)
    await context.close()

    context = await open()
    page = context.pages()[0]
    form = page.locator('.labos-login-form')
    await page.goto(target)
    await page.getByRole('heading', { name: '库存台账' }).waitFor()
    const stored = await page.evaluate(() => JSON.stringify([Object.entries(localStorage), Object.entries(sessionStorage), document.cookie]))
    assert.ok(!stored.includes(password), 'application storage must not contain the password')
    await page.locator('summary[aria-label="账户菜单"]').click()
    await page.getByRole('button', { name: '退出登录' }).click()
    await form.waitFor()
    assert.equal(await form.locator('[name=username]').inputValue(), username)
    assert.equal(await form.locator('[name=password]').inputValue(), '')
    assert.ok(!(await context.cookies(base)).some(cookie => cookie.name === cookieName))
    await form.locator('label.el-checkbox').filter({ hasText: '记住账号' }).click()
    assert.ok(!(await page.getByRole('checkbox', { name: '记住账号' }).isChecked()))
    await page.reload()
    await form.waitFor()
    assert.equal(await form.locator('[name=username]').inputValue(), '')
    console.log('PASS browser restart retains selected session; logout keeps only opt-in username; unchecking forgets it')
  } finally {
    await context.close()
  }
})().catch(error => { console.error(error); process.exitCode = 1 })
