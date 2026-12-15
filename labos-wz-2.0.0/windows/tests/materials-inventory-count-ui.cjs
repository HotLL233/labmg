// Isolated browser regression: physical count and stale stock versions must never overwrite newer stock.
const assert=require('node:assert/strict'), path=require('node:path'), crypto=require('node:crypto')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_UI_TOKEN,catalog=Number(process.env.LABOS_UI_COUNT_CATALOG),region=Number(process.env.LABOS_UI_COUNT_REGION),stock=Number(process.env.LABOS_UI_COUNT_STOCK)
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!token||![catalog,region,stock].every(Number.isSafeInteger))throw Error('isolated UI configuration required')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try{
  const page=await browser.newPage({viewport:{width:1440,height:900}}),errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
  const url=base+'/#/materials/tools?mode=batches&catalogId='+catalog+'&regionId='+region+'&warehouse=MAIN&batch=COUNT-UI&expiryDate='
  let returnHintChecked=false
  const open=async()=>{
    await page.goto(url);const row=page.locator('tr').filter({hasText:'COUNT-UI'});await row.getByRole('button',{name:'调整',exact:true}).click()
    const dialog=page.getByRole('dialog',{name:'库存调整'}),kind=dialog.getByRole('combobox',{name:'登记类别'}).locator('xpath=ancestor::div[contains(@class,"el-select__wrapper")][1]');await kind.click()
    if(!returnHintChecked){await page.getByRole('option',{name:'退库',exact:true}).click();await dialog.getByText(/借用物资请从原借用单办理/).waitFor();returnHintChecked=true;await kind.click()}
    await page.getByRole('option',{name:'盘点',exact:true}).click();return dialog
  }
  let dialog=await open();await dialog.getByLabel('实盘数量').fill('2');await dialog.getByLabel('差异含税总金额（元）').fill('0');await dialog.getByLabel('原因').fill('隔离盘点')
  await dialog.getByRole('button',{name:'保存',exact:true}).click();await dialog.getByText(/实盘与账面一致/).waitFor()
  await dialog.getByLabel('实盘数量').fill('1');await dialog.getByLabel('差异含税总金额（元）').fill('10')
  await dialog.getByLabel('厂家', {exact:true}).fill('其他厂家');await dialog.getByRole('button',{name:'保存',exact:true}).click();await dialog.getByText(/所选批次或厂家已改变/).waitFor();await dialog.getByLabel('厂家', {exact:true}).fill('')
  const change=await page.request.post(base+'/api/lab/materials/stock/adjustments',{headers:{Authorization:'Bearer '+token},data:{catalogId:catalog,regionId:region,warehouse:'MAIN',batch:'COUNT-UI',expiryDate:'',manufacturer:'',stockId:stock,date:'2026-11-20',adjustKind:'inventory',direction:'increase',quantity:'1',amount:'10',reason:'并发入库模拟',requestIdempotencyKey:crypto.randomUUID()}})
  const changed=await change.json();assert.equal(changed.code,200,changed.msg)
  const [conflict]=await Promise.all([page.waitForResponse(r=>r.url().includes('/stock/adjustments')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'保存',exact:true}).click()])
  const stale=await conflict.json();assert.equal(stale.code,409,stale.msg);assert.equal(conflict.request().postDataJSON().stockId,stock);assert.equal(conflict.request().postDataJSON().quantity,'1')
  await dialog.getByText(/库存版本已变化/).waitFor();page.once('dialog',d=>d.accept());await dialog.getByRole('button',{name:'取消',exact:true}).click()
  await page.reload();dialog=await open();await dialog.getByLabel('实盘数量').fill('1');await dialog.getByLabel('差异含税总金额（元）').fill('20');await dialog.getByLabel('原因').fill('隔离盘点')
  const [saved]=await Promise.all([page.waitForResponse(r=>r.url().includes('/stock/adjustments')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'保存',exact:true}).click()])
  const result=await saved.json(),body=saved.request().postDataJSON();assert.equal(result.code,200,result.msg);assert.equal(body.direction,'decrease');assert.equal(body.quantity,'2');assert.equal(body.stockId,stock);assert.ok(body.stockVersion);assert.equal(body.physicalCount,true);assert.equal(body.countedQuantity,'1')
  await dialog.waitFor({state:'hidden'});await page.reload();dialog=await open();await dialog.getByLabel('实盘数量').fill('2');await dialog.getByLabel('差异含税总金额（元）').fill('10');await dialog.getByLabel('原因').fill('隔离盘盈')
  const [surplus]=await Promise.all([page.waitForResponse(r=>r.url().includes('/stock/adjustments')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'保存',exact:true}).click()])
  const surplusResult=await surplus.json(),surplusBody=surplus.request().postDataJSON();assert.equal(surplusResult.code,200,surplusResult.msg);assert.equal(surplusBody.direction,'increase');assert.equal(surplusBody.quantity,'1');assert.equal(surplusBody.stockId,stock);assert.equal(surplusBody.physicalCount,true);assert.equal(surplusBody.countedQuantity,'2')
  assert.deepEqual(errors,[]);console.log('PASS count UI calculates shortage and surplus, blocks no-op and stale version, then posts after refresh')
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
