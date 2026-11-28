const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')

async function check() {
  const { LABOS_WZ_TEST_URL: base, LABOS_WZ_TEST_TOKEN: token } = process.env
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({ channel: 'msedge', headless: true })
  try {
    const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true })
    await page.context().addCookies([{ name: 'LabOS-WZ-Token', value: token, url: base }])
    await page.goto(base + '/#/materials/purchase-catalog')
    await page.getByRole('button', { name: '导入档案', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: '导入公司存货档案' })
    const picker = dialog.getByLabel('选择公司档案 .xls', { exact: true })
    await picker.setInputFiles({ name: '错误格式.xlsx', mimeType: 'application/octet-stream', buffer: Buffer.from('not an xls') })
    await dialog.getByText('请选择不超过 8 MiB 的 .xls 文件。').waitFor()
    const submit = dialog.getByRole('button', { name: '确认导入档案' })
    assert.ok(await submit.isDisabled())
    await picker.setInputFiles(path.join(__dirname, '../../reference/存货档案11_23.XLS'))
    await dialog.getByText('存货档案11_23.XLS', { exact: true }).waitFor()
    await submit.click()
    await page.getByText('已导入 10,789 条档案。').waitFor({ timeout: 90_000 })
    await page.getByRole('textbox', { name: '查询档案' }).fill('17010101008')
    const [search] = await Promise.all([
      page.waitForResponse(response => new URL(response.url()).searchParams.get('q') === '17010101008'),
      page.getByRole('button', { name: '查询', exact: true }).click()
    ])
    assert.equal((await search.json()).data.items[0].code, '17010101008')
    await page.locator('.el-table__body').getByText('17010101008', { exact: true }).waitFor()
    await page.goto(base + '/#/materials/requests/new/workbench')
    await page.getByRole('button', { name: '添加物资', exact: true }).click()
    const existing = page.getByRole('combobox', { name: '第1项已有物资' })
    const company = page.getByRole('combobox', { name: '查询公司存货档案' })
    assert.ok((await existing.boundingBox()).y < (await company.boundingBox()).y)
    await company.click()
    await company.fill('17010101008')
    await page.getByRole('option', { name: /^17010101008 ·/ }).click()
    const name = page.getByRole('textbox', { name: '第1项物资名称' })
    assert.ok(await name.isDisabled() && (await name.inputValue()).length > 0)
    console.log('PASS mobile browser imports the XLS, queries a company code and uses the reference after the existing catalog lookup')
  } finally {
    await browser.close()
  }
}
check().catch(error => { console.error(error); process.exitCode = 1 })
