// Exercises a borrowed item's damage and repair through the manager page in a disposable instance.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_UI_TOKEN,issue=process.env.LABOS_UI_INCIDENT_ISSUE
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!token||!/^[1-9]\d*$/.test(issue||''))throw Error('isolated UI configuration required')
;(async()=>{const browser=await chromium.launch({channel:'msedge',headless:true});try{
 const page=await browser.newPage({viewport:{width:1440,height:900}}),errors=[];page.on('pageerror',e=>errors.push(e.message));await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
 await page.goto(base+'/#/materials/incidents?issueId='+issue);await page.getByRole('button',{name:'登记损坏或丢失'}).click();const dialog=page.getByRole('dialog',{name:'登记损坏或丢失'});await dialog.getByLabel('异常数量').fill('1');await dialog.getByLabel('异常原因').fill('借用损坏验证')
 const [response]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/incidents/issues/'+issue+'/report')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'确认登记'}).click()]);const saved=await response.json();assert.equal(saved.code,200,saved.msg);assert.equal(saved.data.borrowedQtyM,1000);assert.equal(saved.data.damagedQtyM,1000);await dialog.waitFor({state:'hidden'});await page.getByText(/借用人尚持有/).waitFor()
 const row=page.getByRole('row').filter({hasText:'借用损坏验证'});await row.getByRole('button',{name:'维修 / 报废'}).click();const resolve=page.getByRole('dialog',{name:'处理损坏物资'});await resolve.getByLabel('异常原因').fill('借用维修验证')
 const [response2]=await Promise.all([page.waitForResponse(r=>r.url().includes('/incidents/issues/'+issue+'/reports/')&&r.url().endsWith('/resolve')),resolve.getByRole('button',{name:'确认登记'}).click()]);const repaired=await response2.json();assert.equal(repaired.code,200,repaired.msg);assert.equal(repaired.data.borrowedQtyM,1000);assert.equal(repaired.data.returnedQtyM,1000);await resolve.waitFor({state:'hidden'});await row.getByText('已结束').waitFor();assert.deepEqual(errors,[])
 console.log('PASS browser borrowed damage and repair preserve the remaining borrower-held quantity')
 }finally{await browser.close()}})().catch(e=>{console.error(e);process.exitCode=1})
