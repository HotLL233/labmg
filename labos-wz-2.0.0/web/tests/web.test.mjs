import test from 'node:test'
import assert from 'node:assert/strict'

const base = process.env.LABOS_TEST_WEB_URL
test('production SPA, gzip assets, cache headers and API proxy', { skip: !base }, async () => {
  const login = await fetch(base + '/login')
  assert.equal(login.status,200)
  assert.equal(login.headers.get('cache-control'),'no-cache')
  const html = await login.text()
  const script = html.match(/src="(\/static\/js\/[^" ]+\.js)"/)
  assert.ok(script,'Production entry script not found')
  const asset = await fetch(base + script[1], { method:'HEAD', headers:{'Accept-Encoding':'gzip'} })
  assert.equal(asset.status,200)
  assert.equal(asset.headers.get('content-encoding'),'gzip')
  assert.equal(asset.headers.get('cache-control'),'public, max-age=31536000, immutable')
  assert.match((await fetch(base + '/system/user')).headers.get('content-type'),/text\/html/)
  const denied = await (await fetch(base + '/api/system/user/list')).json()
  assert.equal(denied.code,401)
})
