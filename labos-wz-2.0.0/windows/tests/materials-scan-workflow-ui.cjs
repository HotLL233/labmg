const assert = require('node:assert/strict')
const fs = require('node:fs/promises')
const os = require('node:os')
const path = require('node:path')
const { createRequire } = require('node:module')
const { pathToFileURL } = require('node:url')
const { chromium } = require('playwright')
const { LABOS_UI_URL: base, LABOS_UI_TOKEN: token, LABOS_SCAN_LABEL: label, LABOS_SCAN_ISSUE: issue, LABOS_SCAN_UI_MODE: mode, LABOS_SCAN_CODE1: code1, LABOS_SCAN_CODE2: code2, LABOS_SCAN_WRONG_CODE: wrong, LABOS_SCAN_SCREENSHOT: screenshot, LABOS_SCAN_DATE: openedDate } = process.env
assert.match(base || '', /^http:\/\/127\.0\.0\.1:\d+$/)
assert.ok(token && label && issue && code1 && code2 && wrong)

async function writeCameraFrame(filename, value) {
  const web = path.resolve(__dirname, '../../web')
  const requireWeb = createRequire(path.join(web, 'package.json'))
  const { createSSRApp, h } = requireWeb('vue')
  const { renderToString } = requireWeb('@vue/server-renderer')
  const { QrcodeSvg } = await import(pathToFileURL(path.join(web, 'node_modules/qrcode.vue/dist/qrcode.vue.esm.js')))
  const svg = await renderToString(createSSRApp({ render: () => h(QrcodeSvg, { value, margin: 0 }) }))
  const modules = Number(svg.match(/viewBox="0 0 (\d+) \d+"/)[1])
  const width = 640, height = 480, cell = Math.min(8, Math.floor((height - 64) / modules))
  const left = Math.floor((width - modules * cell) / 2), top = Math.floor((height - modules * cell) / 2)
  const frame = Buffer.alloc(width * height * 3 / 2, 128)
  frame.fill(235, 0, width * height)
  for (const [, x, y, cells] of svg.matchAll(/M(\d+)[ ,](\d+)\s*h(\d+)v1H\d+z/g)) {
    for (let row = 0; row < cell; row++) {
      const offset = (top + Number(y) * cell + row) * width + left + Number(x) * cell
      frame.fill(16, offset, offset + Number(cells) * cell)
    }
  }
  await fs.writeFile(filename, Buffer.concat([Buffer.from('YUV4MPEG2 W640 H480 F30:1 Ip A1:1 C420jpeg\nFRAME\n'), frame]))
}

;(async () => {
  const args = ['--use-fake-device-for-media-stream', '--use-fake-ui-for-media-stream']
  const cameraValue = mode === 'ordinary' ? code1 : mode === 'legacy-batch' ? label : ''
  const cameraDir = cameraValue ? await fs.mkdtemp(path.join(os.tmpdir(), 'labos-scan-camera-')) : undefined
  const fixture = cameraDir && path.join(cameraDir, 'camera.y4m')
  let browser
  try {
    if (fixture) {
      await writeCameraFrame(fixture, cameraValue)
      args.push(`--use-file-for-fake-video-capture=${fixture}`)
    }
    browser = await chromium.launch({ channel: 'msedge', headless: true, args })
    const context = await browser.newContext({ viewport: { width: 360, height: 800 }, isMobile: true, hasTouch: true, permissions: ['camera'], reducedMotion: 'reduce' })
    await context.addCookies([{name:'LabOS-WZ-Token',value:token,url:base,sameSite:'Strict'}])
    const writes = []
    context.on('request', r => {if (r.method()==='POST' && /\/(dispatch|return|return-borrow|stock\/adjustments)$/.test(r.url())) writes.push(r.postData())})
    let page = await context.newPage()
    const button = name => page.getByRole('button',{name,exact:true})
    const link = `${base}/#/borrow/${mode==='batch' ? 'stock' : 'unit'}/${label}`
    const scanView = `${base}/#/materials/tools?mode=scan`
    const workbench = `${base}/#/materials/issues/${issue}/workbench`
    const endpoint = `/issues/${issue}/return`
    const units = () => page.getByLabel('本次归还单件编号（空白或换行分隔）')
    const returned = () => page.getByText('已确认归还，库存已恢复。',{exact:true}).waitFor()
    const capture = async phase => {
      if (screenshot) await page.screenshot({ path: screenshot.replace(/\.png$/, `-${phase}.png`), animations: 'disabled' })
    }
    const checkReturnView = async (fromScan, title, phase) => {
      await page.getByRole('heading', { name: title, exact: true }).waitFor()
      const form = page.locator('form').filter({ has: button('确认办理') })
      await form.waitFor()
      assert.ok(fromScan ? page.url().startsWith(scanView) : page.url() === workbench, page.url())
      assert.equal(await page.locator('.native-workbench').count(), fromScan ? 0 : 1)
      const labels = await form.locator('label').allTextContents()
      assert.ok(labels.length && labels.every(text => !text.includes('金额')), labels.join(', '))
      await capture(phase)
      console.log(`PASS ${mode}/${phase}: ${new URL(page.url()).hash.split('?')[0]} · ${labels.join(' · ')}`)
    }
    const chooseBatch = async () => {
      const chooser = page.getByRole('dialog', { name: '选择原出库单' })
      const choices = chooser.getByRole('button', { name: /^领用退库 LY-/ })
      await chooser.waitFor()
      await capture('choose')
      assert.equal(await choices.count(), 2)
      const quantities = await choices.evaluateAll(buttons => buttons.map(button => {
        const { left, right, top, bottom } = button.getBoundingClientRect()
        const visible = [...button.querySelectorAll('strong, span > span')].every(label => {
          const range = document.createRange()
          range.selectNodeContents(label)
          return [...range.getClientRects()].every(rect => rect.left >= left && rect.right <= right && rect.top >= top && rect.bottom <= bottom && rect.right <= innerWidth)
        })
        return { visible, text: button.textContent.trim().match(/待退\s+\d+(?:\.\d+)?\s+瓶/)?.[0] }
      }))
      assert.ok(quantities.every(choice => choice.visible && choice.text), JSON.stringify(quantities))
      const selected = chooser.getByRole('button', { name: new RegExp(`^领用退库 LY-${issue}(?:\\s|$)`) })
      const other = choices.filter({ hasNotText: new RegExp(`^领用退库 LY-${issue}(?!\\d)`) })
      return { chooser, selected, other, quantities }
    }
    const posted = async (suffix, click) => {
      const [response] = await Promise.all([page.waitForResponse(r => r.request().method()==='POST' && r.url().endsWith(suffix)), click()])
      const payload = await response.json(); assert.equal(payload.code,200,payload.msg)
      return payload.data
    }
    const loseResponse = async () => {
      let movementId
      await page.route(`**${endpoint}`, async route => {
        const response = await route.fetch({maxRetries:0})
        const payload = await response.json()
        if (response.ok() && payload.code===200) movementId = payload.data.return.movementId
        await route.abort('connectionreset')
      })
      await button('确认办理').click()
      await button('按原内容重试').waitFor()
      assert.ok(movementId,'the server committed before the browser lost its response')
      return movementId
    }
    const reopen = async target => {
      await page.close()
      page = await context.newPage()
      await page.goto(target)
    }
    const replayReturn = async movementId => {
      const replay = await posted(endpoint,()=>button('按原内容重试').click())
      await returned()
      assert.equal(replay.return.movementId,movementId)
      assert.equal(writes[1],writes[0])
    }
    const nextReturn = async (fill, movementId, title, phase) => {
      await button('确认归还').click()
      await fill()
      await checkReturnView(false, title, phase)
      const next = await posted(endpoint,()=>button('确认办理').click())
      await returned()
      assert.notEqual(next.return.movementId,movementId)
      assert.notEqual(JSON.parse(writes[2]).requestIdempotencyKey,JSON.parse(writes[0]).requestIdempotencyKey)
      assert.equal(writes.length,3)
    }
    if (mode==='dispatch') {
      await page.goto(workbench)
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
      assert.equal(writes.length,0)
      await scan(code2); await scanner.waitFor({state:'hidden'})
      await page.getByText(/已登记 2 \/ 2 件/).waitFor()
      assert.equal(writes.length,0)
      await posted('/dispatch',()=>button('确认发放').click())
      await page.getByText(/库存已扣减/).waitFor()
      assert.equal(writes.length,1)
    } else if (mode==='borrow-retry') {
      const fill = () => page.getByLabel('本次归还数量（瓶）').fill('1')
      await page.goto(workbench)
      await button('确认归还').click()
      await fill()
      await checkReturnView(false, '确认借用归还', 'original')
      const movementId = await loseResponse()
      await reopen(workbench)
      await replayReturn(movementId)
      await nextReturn(fill, movementId, '确认借用归还', 'next')
    } else if (mode==='multi-batch') {
      await page.goto(workbench)
      await button('确认归还').click()
      await page.locator('.el-select').filter({has:page.getByRole('combobox',{name:'原发放批次'})}).click()
      await page.getByRole('option',{name:/RETURN-LOT-B/}).click()
      await button('全部退回').click()
      await posted(endpoint,()=>button('确认办理').click())
      await returned()
      assert.equal(writes.length,1)
    } else {
      if (cameraValue) {
        if (mode === 'legacy-batch') assert.ok(cameraValue.startsWith('LABOS-STOCK:1:'))
        await page.goto(`${base}/#/materials/inventory`)
        const [decoded] = await Promise.all([
          page.waitForRequest(r => r.url().endsWith('/scan/resolve') && r.postDataJSON()?.code === cameraValue),
          button('扫码').click()
        ])
        assert.equal(decoded.postDataJSON().code, cameraValue)
        console.log(`PASS ${mode}: browser camera decoded QR frame`)
      } else await page.goto(link)
      if (mode==='available') {
        await button('领用').waitFor(); assert.equal(await button('归还').count(),0)
      } else {
        await button('归还').click()
        const title = mode==='borrow' ? '确认借用归还' : '确认领用退库'
        if (mode==='batch' || mode==='legacy-batch') {
          const { chooser, selected, other, quantities } = await chooseBatch()
          assert.deepEqual(quantities.map(choice => choice.text).sort(), mode === 'legacy-batch' ? ['待退 1 瓶', '待退 2 瓶'] : ['待退 1 瓶', '待退 1 瓶'])
          if (mode === 'legacy-batch') {
            const otherNo = (await other.locator('strong').textContent()).match(/LY-\d+/)[0]
            await other.click()
            await page.getByText(`原单 ${otherNo}`, { exact: false }).waitFor()
            await button('取消').click()
            await button('归还').click()
            await chooser.waitFor()
          }
          await selected.click()
          await chooser.waitFor({ state: 'hidden' })
          console.log(`PASS ${mode} chooser: ${quantities.map(choice => choice.text).join(' / ')}`)
        }
        await checkReturnView(true, title, 'confirm')
        assert.equal(writes.length,0)
        if (mode==='batch') {
          await page.getByLabel('开封日期（未开封不填）').fill(openedDate)
          await page.locator('.el-select').filter({ has: page.getByRole('combobox', { name: '余量填写方式' }) }).click()
          await page.getByRole('option',{name:'按体积（mL）',exact:true}).click()
          await page.getByLabel('单包装净含量（mL）').fill('500')
          await page.getByLabel('实测余量（mL）').fill('300')
          await posted(endpoint,()=>button('确认办理').click())
          await returned()
        } else if (mode==='legacy-batch') {
          await page.getByLabel('本次归还数量（瓶）').fill('1')
          await posted(endpoint,()=>button('确认办理').click())
          await returned()
        } else if (mode==='ordinary') {
          assert.equal(await units().inputValue(),code1)
          const movementId = await loseResponse()
          const target = page.url()
          await page.reload()
          await button('按原内容重试').waitFor()
          assert.equal(writes.length,1)
          await reopen(target)
          await button('按原内容重试').waitFor()
          assert.ok(page.url().startsWith(scanView))
          await capture('reopen')
          await reopen(link)
          await button('领用').waitFor() // The committed unit is now in stock.
          await button('归还').click()
          await replayReturn(movementId)
          assert.ok(page.url().startsWith(scanView))
          await page.goto(workbench)
          await nextReturn(() => units().fill(code2), movementId, title, 'original')
          console.log('PASS camera and lost response: scan confirmation, refresh, reopen, legacy-link recovery, exact-body replay and new partial return in the original issue')
        } else {
          assert.equal(await units().inputValue(),code1)
          await posted(endpoint,()=>button('确认办理').click())
          await returned()
        }
        assert.equal(writes.length,mode==='ordinary' ? 3 : 1)
        if (mode !== 'ordinary') assert.ok(page.url().startsWith(scanView), page.url())
      }
    }
    const dimensions = await page.evaluate(() => [innerWidth, innerHeight, document.documentElement.scrollWidth])
    assert.deepEqual(dimensions, [360, 800, 360], `viewport or page width differs in ${mode}`)
    if (screenshot) await page.screenshot({path:screenshot,fullPage:true})
    console.log(`PASS browser scan: ${mode} (360 × 800)`)
  } finally {
    await browser?.close()
    if (fixture) await fs.rm(fixture, { force: true })
    if (cameraDir) await fs.rmdir(cameraDir)
  }
})().catch(e=>{console.error(e);process.exitCode=1})
