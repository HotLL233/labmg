// Temporary fixture only: verify pending amounts are not rendered as zero in the actual UI.
const assert=require('node:assert/strict'),path=require('node:path')
const {chromium}=require('playwright')
const base=process.env.LABOS_UI_URL,token=process.env.LABOS_UI_TOKEN,catalog=process.env.LABOS_PENDING_UI_CATALOG,region=process.env.LABOS_PENDING_UI_REGION,order=process.env.LABOS_PENDING_UI_ORDER,issue=process.env.LABOS_PENDING_UI_ISSUE
if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(base||'')||!token||![catalog,region,order,issue].every(x=>/^[1-9]\d*$/.test(x||'')))throw Error('isolated UI configuration required')
;(async()=>{
 const browser=await chromium.launch({channel:'msedge',headless:true})
 try{
  const page=await browser.newPage({viewport:{width:1440,height:900}}),errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
  const query=new URLSearchParams({stockCatalogId:catalog,stockRegionId:region,stockWarehouse:'MAIN',stockBatch:'HISTORY-PENDING-UI',stockExpiryDate:'',stockManufacturer:''})
  await page.goto(base+'/#/materials/inventory/detail?'+query);await page.getByText('金额待补',{exact:true}).waitFor()
  if(process.env.LABOS_PENDING_UI_SCREENSHOT)await page.screenshot({path:process.env.LABOS_PENDING_UI_SCREENSHOT,fullPage:true})
  await page.goto(base+'/#/materials/requests/'+order+'/workbench');await page.getByRole('button',{name:'验收历史',exact:true}).click();await page.getByText('金额待补',{exact:true}).waitFor()
  await page.getByRole('button',{name:'到货复核与资料',exact:true}).click();await page.getByText(/金额待补/).first().waitFor()
  await page.goto(base+'/#/materials/issues/'+issue+'/workbench');await page.getByText('金额待补',{exact:true}).waitFor()
  assert.deepEqual(errors,[]);console.log('PASS pending amount appears as pending in stock, receipt and issue UI')
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
