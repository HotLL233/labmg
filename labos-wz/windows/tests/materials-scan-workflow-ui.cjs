const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')
const { LABOS_UI_URL: base, LABOS_UI_TOKEN: token, LABOS_SCAN_LABEL: label, LABOS_SCAN_ISSUE: issue, LABOS_SCAN_UI_MODE: mode, LABOS_SCAN_CODE1: code1, LABOS_SCAN_CODE2: code2, LABOS_SCAN_WRONG_CODE: wrong, LABOS_SCAN_SCREENSHOT: screenshot } = process.env
assert.match(base || '', /^http:\/\/127\.0\.0\.1:\d+$/)
assert.ok(token && label && issue && code1 && code2 && wrong)
;(async () => {
  const browser = await chromium.launch({channel:'msedge', headless:true, args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream']})
  try {
    const page = await browser.newPage({viewport:{width:390,height:844}, isMobile:true, hasTouch:true})
    page.on("pageerror", error => console.error(error.message))
    await page.context().addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
    let writes = 0
    page.on('request', r => {if (r.method()==='POST' && /\/(dispatch|return-borrow|stock\/adjustments)$/.test(r.url())) writes++})
    const button = name => page.getByRole('button',{name,exact:true})
    const link = `${base}/#/borrow/unit/${label}`
    const posted = async (suffix, click) => {
      const [response] = await Promise.all([page.waitForResponse(r => r.request().method()==='POST' && r.url().endsWith(suffix)), click()])
      const payload = await response.json(); assert.equal(payload.code,200,payload.msg)
    }
    if (mode==='dispatch') {
      await page.goto(`${base}/#/materials/issues/${issue}/workbench`)
      await button('批准并发放').click()
      await button('扫描单件码').click()
      const scanner=page.getByRole('dialog',{name:'扫描条码 / 二维码'})
      await scanner.waitFor()
      await page.waitForFunction(() => document.querySelector('video[aria-label="摄像头预览"]')?.srcObject?.getVideoTracks().length===1)
      const code=scanner.locator('input[type=text]')
      const scan = async value => { await code.fill(value); await button('使用此条码').click() }
      await scan(code1); await scanner.getByText(/已扫 1 \/ 2/).waitFor()
      await scan(code1); await scanner.getByText(/请勿重复扫描/).waitFor()
      await scan(wrong); await scanner.getByText(/与本次领用不一致/).waitFor()
      assert.equal(writes,0)
      await scan(code2); await scanner.waitFor({state:'hidden'})
      await page.getByText(/已登记 2 \/ 2 件/).waitFor()
      assert.equal(writes,0)
      await posted('/dispatch',()=>button('确认发放').click())
      await page.getByText(/库存已扣减/).waitFor()
      assert.equal(writes,1)
    } else {
      await page.goto(link)
      if (mode==='available') {
        await button('领用').waitFor(); assert.equal(await button('归还').count(),0)
      } else {
        await button('归还').waitFor(); assert.equal(await button('领用').count(),0)
        assert.equal(writes,0)
        await button('归还').click()
        if (mode==='ordinary') {
          const dialog=page.getByRole('dialog',{name:'领用退库'});await dialog.waitFor()
          assert.equal(await dialog.getByLabel('原领用单编号').inputValue(),issue)
          assert.equal(writes,0)
          await dialog.getByLabel('含税总金额（元）').fill('10')
          await posted('/stock/adjustments',()=>dialog.getByRole('button',{name:'确认退库',exact:true}).click())
          await page.getByText('操作已保存。',{exact:true}).waitFor()
          await button('领用').waitFor()
          assert.equal(await button('归还').count(),0)
        } else {
          await page.getByRole('heading',{name:'确认借用归还'}).waitFor()
          assert.equal(await page.getByLabel('本次归还单件编号（空白或换行分隔）').inputValue(),code1)
          assert.equal(writes,0)
          await posted('/return-borrow',()=>button('确认办理').click())
          await page.getByText(/库存已恢复/).waitFor()
        }
        assert.equal(writes,1)
      }
    }
    const overflows = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)
    assert.equal(overflows,false,`mobile page overflows in ${mode}`)
    if (screenshot) await page.screenshot({path:screenshot,fullPage:true})
    console.log(`PASS browser scan: ${mode}`)
  } finally { await browser.close() }
})().catch(e=>{console.error(e);process.exitCode=1})
