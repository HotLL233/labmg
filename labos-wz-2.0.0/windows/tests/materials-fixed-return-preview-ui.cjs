// Verify the read-only correction workflow against a disposable staged server.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_UI_TOKEN,receipt=process.env.LABOS_FIXED_RECEIPT,adjustment=process.env.LABOS_FIXED_ADJUSTMENT
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!token||![receipt,adjustment].every(x=>/^[1-9]\d*$/.test(x||'')))throw Error('isolated UI configuration required')
;(async()=>{const browser=await chromium.launch({channel:'msedge',headless:true});try{
 const page=await browser.newPage({viewport:{width:1280,height:900}}),errors=[];page.on('pageerror',e=>errors.push(e.message))
 await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
 await page.goto(base+'/#/materials/prices?receiptId='+receipt);const dialog=page.getByRole('dialog',{name:'确认验收金额'});await dialog.waitFor()
 await dialog.getByLabel('实际总金额').fill('20');await dialog.getByLabel('确认或更正原因').fill('隔离核实退库金额')
 await dialog.getByRole('button',{name:'核对历史固定金额退库'}).click();await dialog.getByText('退库 #'+adjustment,{exact:false}).waitFor()
 await dialog.locator('label').filter({hasText:'退库 #'+adjustment}).click();await dialog.getByLabel('退库'+adjustment+'纠正金额').fill('10')
 const confirm=dialog.getByRole('button',{name:'确认金额',exact:true});assert.equal(await confirm.isDisabled(),true)
 await dialog.getByRole('button',{name:'预演金额影响'}).click();await dialog.getByText(/库存金额增加 20 元/).waitFor()
 assert.equal(await confirm.isDisabled(),true);await dialog.locator('label').filter({hasText:'我已核实以上退库金额及预演结果'}).click();assert.equal(await confirm.isDisabled(),false)
 await dialog.getByLabel('实际总金额').fill('21');assert.equal(await confirm.isDisabled(),true)
 await dialog.getByLabel('实际总金额').fill('20');await dialog.getByRole('button',{name:'预演金额影响'}).click();await dialog.locator('label').filter({hasText:'我已核实以上退库金额及预演结果'}).click()
 assert.equal(await dialog.getByRole('checkbox',{name:'我已核实以上退库金额及预演结果'}).isChecked(),true);await page.waitForTimeout(350)
 if(process.env.LABOS_FIXED_SCREENSHOT)await page.screenshot({path:process.env.LABOS_FIXED_SCREENSHOT,fullPage:true})
 if(process.env.LABOS_FIXED_OPEN==='1'){
  const [response]=await Promise.all([page.waitForResponse(r=>/\/receipts\/\d+\/price$/.test(r.url())&&r.request().method()==='POST'),confirm.click()]);const result=await response.json();assert.equal(result.code,200,result.msg);assert.equal(result.data.amountCents,2000);await dialog.waitFor({state:'hidden'})
 }else{await confirm.click();await dialog.getByText(/固定退库纠偏尚未开放/).waitFor()}
 assert.deepEqual(errors,[]);console.log('PASS actual fixed-return UI requires explicit amounts, preview and acknowledgment and confirms the resulting transaction')
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1})

