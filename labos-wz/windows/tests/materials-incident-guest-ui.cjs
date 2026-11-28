// Verify a guest with no remaining borrowed items can start again without silently losing the prior claim.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,code=process.env.LABOS_UI_GUEST_CODE,claim=process.env.LABOS_UI_GUEST_CLAIM
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!/^[0-9a-f-]{36}$/i.test(code||'')||!/^[0-9a-f-]{36}$/i.test(claim||''))throw Error('isolated guest configuration required')
;(async()=>{const browser=await chromium.launch({channel:'msedge',headless:true});try{
 const page=await browser.newPage({viewport:{width:390,height:844}});await page.addInitScript(({code,claim})=>localStorage.setItem('labos.guestBorrow.stock.'+code,claim),{code,claim});await page.goto(base+'/#/borrow/stock/'+code)
 await page.getByText('异常已登记，负责人处理中').waitFor();assert.equal(await page.getByRole('button',{name:'提交归还申请'}).count(),0);const next=page.getByRole('button',{name:'新建借用申请'});await next.waitFor()
 page.once('dialog',d=>d.dismiss());await next.click();assert.equal(await page.evaluate(code=>localStorage.getItem('labos.guestBorrow.stock.'+code),code),claim)
 page.once('dialog',d=>d.accept());await next.click();await page.getByLabel('借用人姓名').waitFor();assert.equal(await page.evaluate(code=>localStorage.getItem('labos.guestBorrow.stock.'+code),code),null)
 console.log('PASS guest can start a new request after incident only after explicit claim-removal confirmation')
 }finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1})
