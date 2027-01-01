const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const base=process.env.LABOS_UI_URL, token=process.env.LABOS_UI_TOKEN, id=process.env.LABOS_UI_OVERDUE_ID
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(base || '') || !token || !/^[1-9]\d*$/.test(id || '')) throw Error('isolated UI configuration required')
;(async()=>{
  const browser=await chromium.launch({channel:'msedge',headless:true})
  try {
    const page=await browser.newPage({viewport:{width:1440,height:900}}), errors=[]
    page.on('pageerror', e=>errors.push(e.message))
    await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
    await page.goto(base+'/#/materials/issues?status=overdue&usage=borrow')
    const row=page.getByRole('row').filter({hasText:`JY-${id}`})
    await row.getByText('已发放',{exact:true}).waitFor()
    assert.equal(await page.getByRole('columnheader',{name:'应还日期',exact:true}).count(),0)
    await page.getByRole('combobox',{name:'业务状态'}).locator('xpath=ancestor::div[contains(@class,"el-select__wrapper")][1]').click()
    await page.getByRole('option',{name:'已发放',exact:true}).waitFor()
    assert.equal(await page.getByRole('option',{name:/逾期/}).count(),0)
    assert.deepEqual(errors,[])
    console.log('PASS old filters open the unified issue list without overdue status or columns')
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
