const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { chromium } = require('playwright')
const { LABOS_UI_URL: base, LABOS_UI_TOKEN: token, LABOS_UI_LAYOUT: mode, LABOS_UI_LAYOUT_OUTPUT: output } = process.env
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.ok(token && output && ['baseline', 'check'].includes(mode))

const code = 'LABOS-CAMERA-QA'
// QR for the test label above, with a quiet zone. The browser decodes it from a camera frame.
const qr = `0000000000000000000000000
0000000000000000000000000
0011111110101110111111100
0010000010001100100000100
0010111010110100101110100
0010111010110010101110100
0010111010100100101110100
0010000010011110100000100
0011111110101010111111100
0000000000000110000000000
0011110010111111001110100
0010010001001110100111100
0011010111001101101100000
0011011100100101001000100
0001110011011011101010100
0000000000101101001011000
0011111110010110010111100
0010000010001000001111100
0010111010011011000101100
0010111010110000110101000
0010111010111010010110000
0010000010101100010000000
0011111110111001101101000
0000000000000000000000000
0000000000000000000000000`.split('\n')
const fixture = path.join(output, 'scanner-qr.y4m')
const width = 640, height = 480, size = 10, left = 195, top = 115
const frame = Buffer.alloc(width * height * 3 / 2, 128)
frame.fill(235, 0, width * height)
qr.forEach((line, y) => [...line].forEach((pixel, x) => {
  if (pixel === '1') for (let dy = 0; dy < size; dy++) {
    const offset = (top + y * size + dy) * width + left + x * size
    frame.fill(16, offset, offset + size)
  }
}))
fs.writeFileSync(fixture, Buffer.concat([Buffer.from(`YUV4MPEG2 W${width} H${height} F30:1 Ip A1:1 C420jpeg\n`), Buffer.from('FRAME\n'), frame]))

async function main() {
  const browser = await chromium.launch({ channel: 'msedge', headless: true,
    args: ['--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream', `--use-file-for-fake-video-capture=${fixture}`] })
  try {
    const trials = []
    for (const decoderDelay of [0, 350]) {
      for (let trial = 0; trial < 3; trial++) {
        const page = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, permissions: ['camera'], reducedMotion: 'reduce' })
        try {
          await page.context().addCookies([{ name: 'LabOS-WZ-Token', value: token, url: base, sameSite: 'Strict' }])
          if (decoderDelay) await page.route('**/zxing_full.wasm', async route => {
            await new Promise(resolve => setTimeout(resolve, decoderDelay))
            await route.continue()
          })
          await page.addInitScript(() => {
            const now = () => performance.now()
            const stats = window.scanStats = { tracks: [] }
            document.addEventListener('click', event => {
              if (event.target.closest('.labos-header-scan')) stats.click = now()
            }, true)
            const media = navigator.mediaDevices
            const getUserMedia = media.getUserMedia.bind(media)
            media.getUserMedia = async constraints => {
              stats.request = now()
              if (stats.cameraDelay) await new Promise(resolve => setTimeout(resolve, stats.cameraDelay))
              const stream = await getUserMedia(constraints)
              stats.stream = now()
              stats.tracks.push(...stream.getVideoTracks())
              return stream
            }
            document.addEventListener('loadeddata', event => { if (event.target instanceof HTMLVideoElement) stats.frame ??= now() }, true)
            const fetchPage = window.fetch
            window.fetch = function (url, ...rest) {
              if (String(url).includes('zxing_full.wasm')) stats.decoder ??= now()
              if (String(url).endsWith('/scan/resolve')) stats.resolve ??= now()
              return fetchPage.call(window, url, ...rest)
            }
          })
          await page.goto(`${base}/#/materials/inventory`)
          const scan = page.locator('.labos-header-scan')
          await Promise.all([
            page.waitForRequest(r => r.url().endsWith('/scan/resolve') && r.postDataJSON().code === code),
            scan.click()
          ])
          const result = await page.evaluate(() => {
            const { click, request, stream, frame, decoder, resolve, tracks } = window.scanStats
            const ms = (start, end) => Math.round(end - start)
            return { requestMs: ms(click, request), streamMs: ms(request, stream), previewMs: ms(click, frame),
              decoderStartMs: ms(click, decoder), recognizedMs: ms(click, resolve), frameToRecognizedMs: ms(frame, resolve), stopped: tracks.every(t => t.readyState === 'ended') }
          })
          assert.ok(Object.values(result).every(value => value !== null && !Number.isNaN(value)), JSON.stringify(result))
          assert.ok(result.stopped, 'camera released after code recognition')
          assert.ok(result.requestMs >= 0 && result.requestMs < 180, JSON.stringify(result))
          if (mode === 'check') assert.ok(result.decoderStartMs < result.previewMs + 100, 'decoder should start without waiting for playback')
          trials.push({ decoderDelay, ...result })
          if (mode === 'check' && decoderDelay === 0 && trial === 0) {
            await page.evaluate(() => { window.scanStats.cameraDelay = 550 })
            await scan.click()
            const dialog = page.getByRole('dialog', { name: '扫描条码 / 二维码' })
            await dialog.getByRole('status').filter({ hasText: '正在打开相机' }).waitFor()
            await dialog.getByRole('button', { name: '关闭此对话框' }).click()
            await page.waitForFunction(() => window.scanStats.tracks.length === 2 && window.scanStats.tracks.every(t => t.readyState === 'ended'))
            await dialog.waitFor({ state: 'hidden' })
          }
        } finally { await page.close() }
      }
    }
    fs.writeFileSync(path.join(output, `${mode}-scanner-timing.json`), JSON.stringify(trials, null, 2))
    console.log(`PASS camera timing ${mode}: ${JSON.stringify(trials)}`)
  } finally { await browser.close() }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
