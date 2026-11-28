// The test account has a role with no materials:read/apply grants. Run only against isolated smoke data.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_BASIC_TOKEN
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'') || !token) throw Error('isolated UI configuration required')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try {
  const page=await browser.newPage({viewport:{width:1440,height:900}});const errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
  await page.goto(base+'/#/materials/inventory');await page.getByRole('button',{name:'按品种汇总'}).waitFor()
  await page.getByRole('columnheader',{name:'在库',exact:true}).waitFor()
  await page.locator('.labos-count').filter({hasText:/共 \d+ 条记录/}).waitFor()
  if(process.env.LABOS_BASIC_SCREENSHOT) await page.screenshot({path:process.env.LABOS_BASIC_SCREENSHOT,fullPage:true})
  await page.getByRole('button',{name:'扫描条码'}).click()
  const scanner=page.getByRole('dialog',{name:'扫描条码 / 二维码'});await scanner.getByLabel('条码内容').waitFor()
  await scanner.getByRole('button',{name:'关闭此对话框'}).click();await scanner.waitFor({state:'hidden'})
  await page.goto(base+'/#/materials/requests/new/workbench');await page.getByRole('button',{name:'添加物资',exact:true}).waitFor()
  await page.goto(base+'/#/materials/issues/new/workbench');await page.getByRole('button',{name:'提交领用申请',exact:true}).waitFor()
  const code=process.env.LABOS_BASIC_LABEL_CODE
  if (code) {
    assert.match(code,/^[0-9a-f-]{36}$/)
    await page.goto(base+'/#/borrow/stock/'+code)
    const action=page.getByRole('button',{name:'借用',exact:true});await action.waitFor();assert.equal(await action.isEnabled(),true)
    await action.click();await page.getByRole('button',{name:'提交借用申请',exact:true}).waitFor()
  }
  assert.deepEqual(errors,[])
  console.log('PASS finance-only account can reach inventory, scan, request and issue workbenches')
 } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
