const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,admin=process.env.LABOS_UI_TOKEN,material=process.env.LABOS_MATERIAL_TOKEN
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!admin||!material)throw Error('isolated UI configuration required')
;(async()=>{const browser=await chromium.launch({channel:'msedge',headless:true});try{
 for(const [token,allowed] of [[material,false],[admin,true]]){const context=await browser.newContext();try{await context.addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}]);const page=await context.newPage();await page.goto(base+'/#/materials/tools?mode=openings');await page.locator('.labos-list-toolbar').getByRole('button',{name:'快速存量补录',exact:true}).waitFor();const button=page.locator('.labos-list-toolbar').getByRole('button',{name:'重新开启期初',exact:true});if(allowed)await button.waitFor();assert.equal(await button.count(),allowed?1:0)
 if(allowed){await button.click();const dialog=page.getByRole('dialog',{name:'重新开启期初'});await dialog.getByLabel('原因').fill('管理员界面重新开启');const [response]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/stock/opening/reopen')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'确认执行'}).click()]);const result=await response.json();assert.equal(result.code,200,result.msg);await dialog.waitFor({state:'hidden'});await page.getByRole('button',{name:'关闭期初'}).waitFor()}
 }finally{await context.close()}}
 console.log('PASS reopening UI shown to admin but not material administrator; reason submitted and state refreshed')
}finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1})
