// Verify the real overdue selector and scoped result in a disposable staged server.
const assert = require('node:assert/strict'), path = require('node:path')
const { chromium } = require('playwright')
const base=process.env.LABOS_UI_URL, token=process.env.LABOS_UI_TOKEN, id=process.env.LABOS_UI_OVERDUE_ID
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(base || '') || !token || !/^[1-9]\d*$/.test(id || '')) throw Error('isolated UI configuration required')
;(async()=>{
  const browser=await chromium.launch({channel:'msedge',headless:true})
  try {
    const page=await browser.newPage({viewport:{width:1440,height:900}}), errors=[]
    page.on('pageerror', e=>errors.push(e.message))
    await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
    await page.goto(base+'/#/materials/issues')
    await page.getByRole('combobox',{name:'业务状态'}).locator('xpath=ancestor::div[contains(@class,"el-select__wrapper")][1]').click()
    await page.getByRole('option',{name:'借用已逾期',exact:true}).click()
    await page.getByRole('button',{name:'查询',exact:true}).click()
    await page.waitForURL(/status=overdue/)
    const row=page.locator('tr').filter({hasText:'隔离借用'})
    await row.getByText('已逾期',{exact:true}).waitFor()
    assert.deepEqual(errors,[])
    console.log('PASS actual browser overdue selector and matching row')
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
