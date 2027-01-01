// Full browser workflow on isolated stock only: task draft, no difference, shortage and confirmation.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_UI_TOKEN,name=process.env.LABOS_UI_TASK_NAME
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!token||!name)throw Error('isolated UI configuration required')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try{
  const page=await browser.newPage({viewport:{width:1440,height:900}}),errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
  await page.goto(base+'/#/materials/inventory-counts');await page.locator('.count-page').getByRole('heading',{name:'库存盘点'}).waitFor()
  await page.getByRole('button',{name:'新建盘点单'}).click();const picker=page.getByRole('dialog',{name:'新建盘点单'})
  await picker.getByLabel('盘点主题').fill('浏览器盘点'+name);await picker.getByLabel('搜索批次').fill('测试物资'+name);await picker.getByRole('button',{name:'查询'}).click()
  for(const batch of ['COUNT-TASK-A','COUNT-TASK-B']){const row=picker.getByRole('row').filter({hasText:batch});await row.locator('.el-checkbox__inner').click()}
  const [created]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/inventory-counts')&&r.request().method()==='POST'),picker.getByRole('button',{name:'创建盘点单'}).click()]);const createdData=await created.json();assert.equal(createdData.code,200,createdData.msg);const id=createdData.data.id
  await page.getByText('浏览器盘点'+name,{exact:false}).first().waitFor();await picker.waitFor({state:'hidden'})
  if(process.env.LABOS_UI_TASK_SCREENSHOT)await page.screenshot({path:process.env.LABOS_UI_TASK_SCREENSHOT,fullPage:true})
  await page.getByRole('button',{name:'追加批次',exact:true}).click();const addPicker=page.getByRole('dialog',{name:'追加盘点批次'})
  await addPicker.getByLabel('搜索批次').fill('测试物资'+name);await addPicker.getByRole('button',{name:'查询'}).click()
  const existing=addPicker.getByRole('row').filter({hasText:'COUNT-TASK-A'});assert.equal(await existing.getByRole('checkbox').isDisabled(),true)
  const extra=addPicker.getByRole('row').filter({hasText:'COUNT-TASK-C'});await extra.locator('.el-checkbox__inner').click()
  const [added]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/inventory-counts/'+id+'/lines')&&r.request().method()==='POST'),addPicker.getByRole('button',{name:'追加批次',exact:true}).click()]);assert.equal((await added.json()).code,200);await addPicker.waitFor({state:'hidden'})
  const addedRow=page.getByRole('row').filter({hasText:'COUNT-TASK-C'});await addedRow.getByRole('button',{name:'更多操作'}).click();page.once('dialog',d=>d.accept())
  const [removed]=await Promise.all([page.waitForResponse(r=>r.url().includes('/inventory-counts/'+id+'/lines/')&&r.url().endsWith('/remove')),page.getByRole('menuitem',{name:'移除'}).click()]);assert.equal((await removed.json()).code,200);await addedRow.waitFor({state:'hidden'})
  for(const [batch,quantity,money] of [['COUNT-TASK-A','1',null],['COUNT-TASK-B','0','10']]){
   const row=page.getByRole('row').filter({hasText:batch});await row.getByRole('button',{name:'填写'}).click();const editor=page.getByRole('dialog',{name:'填写实盘'});await editor.getByLabel('实盘数量').fill(quantity)
   if(money!==null){await editor.getByLabel('差异含税总金额（元）').fill(money);await editor.getByLabel('差异原因').fill('浏览器盘点差异')}
   const [saved]=await Promise.all([page.waitForResponse(r=>r.url().includes('/inventory-counts/'+id+'/lines/')&&r.request().method()==='PUT'),editor.getByRole('button',{name:'保存实盘'}).click()]);const result=await saved.json();assert.equal(result.code,200,result.msg);await editor.waitFor({state:'hidden'})
  }
  page.once('dialog',d=>d.accept());const [submitted]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/inventory-counts/'+id+'/submit')&&r.request().method()==='POST'),page.getByRole('button',{name:'确认盘点并入账'}).click()]);const done=await submitted.json();assert.equal(done.code,200,done.msg);assert.equal(done.data.status,'completed');assert.equal(done.data.lines.length,2);assert.equal(done.data.lines.filter(x=>x.adjustmentId===null).length,1)
  await page.getByText('盘点已确认，差异已入账，无差异明细已留存。').waitFor();assert.deepEqual(errors,[])
  console.log('PASS browser count task adds/removes batches, saves zero/shortage and confirms atomically')
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
