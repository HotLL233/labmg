// Browser secure-context and camera API check, using only an isolated HTTPS instance and fake video device.
const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')
const base=process.env.LABOS_HTTPS_TEST_URL, pin=process.env.LABOS_HTTPS_TEST_SPKI, token=process.env.LABOS_HTTPS_UI_TOKEN, catalog=process.env.LABOS_HTTPS_UI_CATALOG, expected=process.env.LABOS_HTTPS_UI_EXPECTED
if (!/^https:\/\/127\.0\.0\.1:\d+$/.test(base || '') || !/^[A-Za-z0-9+/]{43}=$/.test(pin || '') || !token || !/^[1-9]\d*$/.test(catalog || '') || !/^https:\/\/192\.168\.1\.10:\d+$/.test(expected || '')) throw Error('isolated HTTPS configuration required')
;(async()=>{
  const browser=await chromium.launch({channel:'msedge',headless:true,args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream','--ignore-certificate-errors-spki-list='+pin]})
  try {
    const page=await browser.newPage();await page.goto(base+'/',{waitUntil:'domcontentloaded'})
    const result=await page.evaluate(async()=>{const secure=window.isSecureContext;const media=await navigator.mediaDevices.getUserMedia({video:true});const tracks=media.getVideoTracks().length;media.getTracks().forEach(track=>track.stop());return {secure,tracks}})
    assert.equal(result.secure,true);assert.equal(result.tracks,1)
    console.log('PASS HTTPS browser secure context and fake camera')
    await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
    await page.addInitScript(()=>localStorage.setItem('labos.publicBorrowBase','https://stale.example:8443'))
    await page.goto(base+'/#/materials/tools?mode=batches&catalogId='+catalog+'&batch=HTTPS-LABEL')
    await page.reload();if(process.env.LABOS_HTTPS_UI_SCREENSHOT){await page.waitForTimeout(1500);await page.screenshot({path:process.env.LABOS_HTTPS_UI_SCREENSHOT,fullPage:true})}
    const row=page.getByRole('row').filter({hasText:'HTTPS-LABEL'});await row.getByRole('button',{name:'更多操作'}).click();await page.getByRole('menuitem',{name:'手机扫码标签',exact:true}).click()
    const dialog=page.getByRole('dialog',{name:'生成手机扫码标签'}),input=dialog.getByLabel('手机可访问的系统地址');await input.waitFor()
    assert.equal(await input.inputValue(),expected);await dialog.getByText(/已按服务器 HTTPS 设置预填/).waitFor()
    if(process.env.LABOS_HTTPS_UI_SCREENSHOT)await dialog.screenshot({path:process.env.LABOS_HTTPS_UI_SCREENSHOT.replace(/\.png$/,'-dialog.png'),animations:'disabled'})
    await input.fill('https://override.example:8443');assert.equal(await input.inputValue(),'https://override.example:8443');await input.fill(expected)
    const [prepared]=await Promise.all([page.waitForResponse(r=>r.url().endsWith('/guest-borrows/labels/prepare')&&r.request().method()==='POST'),dialog.getByRole('button',{name:'启用并打开标签',exact:true}).click()]);const payload=await prepared.json();assert.equal(payload.code,200,payload.msg)
    await page.getByRole('dialog',{name:'标签与打印'}).waitFor();await page.locator('.native-label-edit [aria-label="二维码"] svg').first().waitFor({state:'attached'})
    await page.addScriptTag({url:base+'/vendor/zxing-wasm/3.1.5/index.js'})
    const decoded=await page.evaluate(async()=>{
      const svg=document.querySelector('.native-label-edit [aria-label="二维码"] svg');if(!svg)throw Error('QR SVG missing')
      const xml=new XMLSerializer().serializeToString(svg),blob=new Blob([xml],{type:'image/svg+xml'}),url=URL.createObjectURL(blob)
      try{const img=new Image();img.src=url;await img.decode();const canvas=document.createElement('canvas');canvas.width=512;canvas.height=512;const ctx=canvas.getContext('2d');ctx.fillStyle='white';ctx.fillRect(0,0,512,512);ctx.drawImage(img,0,0,512,512)
        const z=window.ZXingWASM;await z.prepareZXingModule({overrides:{locateFile:name=>'/vendor/zxing-wasm/3.1.5/'+name.split('/').pop()}});return (await z.readBarcodes(ctx.getImageData(0,0,512,512),{formats:['QRCode']})).map(x=>x.text)
      }finally{URL.revokeObjectURL(url)}
    })
    assert.ok(decoded.includes(expected+'/#/borrow/stock/'+payload.data.code),JSON.stringify(decoded))
    console.log('PASS HTTPS configured address overrides stale local setting and label preview QR decodes to configured origin')
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
