import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import test from 'node:test'

const base = process.env.LABOS_TEST_API_URL
const root = '/api/lab/materials'
const integration = '/api/lab/integration/v1'
const stockDay = new Date(Date.now() + 8 * 3600000).toISOString().slice(0, 10)
const priorDay = new Date(Date.now() - 16 * 3600000).toISOString().slice(0, 10)
const mutation = body => ({ ...body, requestIdempotencyKey: randomUUID() })
let admin, keeper

function http(path, method = 'GET', body, auth = keeper, extra = {}) {
  return fetch(base + path, { method, headers: { ...extra, ...(auth ? { Authorization: `Bearer ${auth}` } : {}), 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
}
async function call(path, method, body, auth, expected = 200, extra) {
  const response = await http(path, method, body, auth, extra)
  const result = await response.json()
  assert.equal(result.code, expected, `${method || 'GET'} ${path}: ${result.msg}`)
  return result.data
}
async function login(username, password) {
  const result = await (await http('/login', 'POST', { username, password }, null)).json()
  assert.equal(result.code, 200, result.msg)
  return result.token
}

test('LabOS: cross-warehouse receipt, price, paper snapshots, scan and partial returns', { skip: !base }, async context => {
  const suffix = randomUUID().slice(0, 8)
  const adminPassword = process.env.LABOS_TEST_ADMIN_PASSWORD
  const temporaryPassword = `Temporary-${suffix}-123`
  admin = await login('admin', adminPassword)
  const account = await call('/api/lab/users', 'POST', { username: `workflow_${suffix}`, display_name: `预览验收 ${suffix}`, role: 'material', password: temporaryPassword }, admin)
  const commonAccount = await call('/api/lab/users', 'POST', { username: `requester_${suffix}`, display_name: `预览申报 ${suffix}`, role: 'common', password: temporaryPassword }, admin)
  let issuedIntegrationToken = false
  try {
    keeper = await login(account.username, temporaryPassword)
    const filer = await login(commonAccount.username, temporaryPassword)
    const meta = await call(root + '/meta')
    const categoryId = meta.categories[0].id, regionId = meta.regions[0].id
    const name = `预览收纳盒-${suffix}`
    const { catalog: master } = await call(root + '/catalog', 'POST', { name, spec: '100 mL', unit: '个', categoryId, trackingMode: 'quantity' })
    const places = await Promise.all(['A仓·一号架', 'B仓·二号架', 'A仓·三号架'].map(name => call(root + '/storage-places', 'POST', { name: `${name}-${suffix}` })))
    const opening = await call(root + '/openings/quick', 'POST', mutation({ catalogId: master.id, quantity: '10', regionId, warehouse: 'SPARE', reason: '隔离测试库存' }))
    assert.equal(opening.amountPending, true)

    const request = await call(root + '/requests/batch-draft', 'POST', mutation({ title: `预览：分批跨仓－${suffix}`, items: [{ catalogId: master.id, name, spec: master.spec, unit: master.unit, categoryId, regionId, quantity: '20', purpose: '样品归档周转' }] }), filer)
    assert.equal(request.items[0].warehouse, '')
    const orderPath = `${root}/requests/${request.id}`
    let order = await call(orderPath + '/submit', 'POST', { requestVersion: request.version })
    const paper = (kind, source = 'blank', auth = keeper) => call(orderPath + '/paper?' + new URLSearchParams({ kind, revision: order.revision, source }), 'GET', undefined, auth)
    const blank = await paper('acceptance')
    assert.match(blank.facts.join(' '), /待填版/)
    assert.deepEqual(blank.rows[0].slice(2), Array(8).fill(''))
    const intake = (quantity, warehouse, location, extras = {}) => mutation({ version: order.version, items: [{
      itemId: order.items[0].id, itemVersion: order.items[0].version, quantity, warehouse, location, locationVersion: 0, batch: `A-${suffix}`, date: priorDay, manufacturerStatus: 'known', ...extras
    }] })
    await call(orderPath + '/receipts/confirm', 'POST', intake('1', 'MAIN', ''), keeper, 400)
    const received = await call(orderPath + '/receipts/confirm', 'POST', intake('10', 'MAIN', places[0].path))
    order = await call(orderPath)
    assert.equal(order.items[0].remainingQtyM, 10000)
    const other = await call(orderPath + '/receipts/batch', 'POST', intake('3', 'CONSUMABLE', places[1].path, { batch: `B-${suffix}`, date: stockDay, rejectedQuantity: '1', rejectedReason: '外盒破损' }))
    await call(orderPath + '/paper?' + new URLSearchParams({ kind: 'acceptance', revision: order.revision, source: `arrival-${other.arrivalId}` }), 'GET', undefined, keeper, 400)
    const preReview = await call(`${root}/receipts?requestId=${order.id}`)
    assert.equal(preReview.items.length, 1)
    const first = preReview.items[0]
    assert.equal(first.amountPending, true)
    assert.equal(first.snapshot.warehouse, 'MAIN')
    await call(`${root}/arrivals/${other.arrivalId}/approve`, 'POST', mutation({ version: other.version }))
    order = await call(orderPath)
    assert.equal(order.items[0].warehouse, '')
    assert.equal(order.items[0].remainingQtyM, 7000)
    const events = (await call(`${root}/receipts?requestId=${order.id}`)).items
    const second = events.find(row => row.arrivalId === other.arrivalId && row.type === 'acceptance')
    const rejection = events.find(row => row.type === 'rejection')
    assert.equal(second.snapshot.warehouse, 'CONSUMABLE')
    assert.equal(rejection.rejectedQtyM, 1000)
    assert.equal((await call(`${root}/stock/batches?receiptId=${rejection.id}`)).total, 0)

    const stockFirst = (await call(`${root}/stock/batches?detail=1&receiptId=${first.id}`)).items[0]
    await call(root + '/stock/location', 'PUT', { catalogId: master.id, regionId, warehouse: 'MAIN', batch: stockFirst.batch, location: places[2].path, version: stockFirst.locationVersion, reason: '验证历史库位不随现址变更' })
    const firstPaper = await paper('acceptance', `arrival-${received.arrivalId}`)
    assert.equal(firstPaper.rows[0][8], places[0].path)
    assert.match(firstPaper.facts.join(' '), new RegExp(`预览申报 ${suffix}.*验收填写人：预览验收 ${suffix}.*复核人：预览验收 ${suffix}`))
    const secondPaper = await paper('acceptance', `arrival-${other.arrivalId}`)
    assert.deepEqual(secondPaper.rows[0].slice(3, 6), [4, 3, 1])
    assert.equal(secondPaper.rows[0][8], places[1].path)
    const applicationPaper = await paper('request', 'blank', filer)
    assert.match(applicationPaper.signatures.join(' '), /申报人签字.*审核人签字/)
    const purchase = await paper('purchase')
    assert.deepEqual(purchase.columns, ['公司存货编码', '物资名称', '规格', '需求数量', '单位', '采购说明'])
    assert.deepEqual(purchase.rows[0], ['未匹配', name, '100 mL', 20, '个', '样品归档周转'])
    for (const kind of ['request', 'acceptance', 'purchase']) {
      const path = orderPath + '/paper.xlsx?' + new URLSearchParams({ kind, revision: order.revision, source: kind === 'acceptance' ? firstPaper.source : 'blank' })
      const response = await http(path)
      assert.match(response.headers.get('content-type'), /spreadsheetml/)
      assert.equal(Buffer.from(await response.arrayBuffer()).subarray(0, 4).toString('hex'), '504b0304')
      assert.equal((await (await http(path, 'GET', undefined, filer)).json()).code, 403)
    }

    const relevant = async () => (await call(root + '/inbound?pageSize=100')).items.filter(row => row.receiptId === first.id || row.receiptId === second.id || row.openingItemId === opening.itemId)
    let inbound = await relevant()
    assert.equal(inbound.length, 3)
    assert.equal(inbound.at(-1).receiptId, first.id)
    assert.equal(inbound.at(-1).date, priorDay)
    assert.ok(inbound.every(row => row.state === 'pending' && row.amountCents === null && row.referenceUnitPrice === null))
    await call(root + '/inbound', 'GET', undefined, filer, 403)
    const pricePath = `${root}/receipts/${first.id}/price`
    const price = await call(pricePath)
    await call(pricePath, 'POST', mutation({ stockId: price.stockId, stockVersion: price.stockVersion, priceVersion: price.priceVersion, amount: '100', reason: '核定样例采购发票' }))
    inbound = await relevant()
    assert.equal(inbound.at(-1).receiptId, first.id)
    assert.equal(inbound.at(-1).amountCents, 10000)
    assert.ok(inbound.every(row => Number(row.referenceUnitPrice) === 10))

    const stockLabel = 'LABOS-STOCK:2:' + JSON.stringify({ stockId: stockFirst.id, catalogId: master.id, catalogCode: master.code })
    const issue = async (quantity, borrow) => {
      const application = (await call(root + '/issues', 'POST', mutation({ catalogId: master.id, regionId, stockId: stockFirst.id, warehouse: 'MAIN', batch: stockFirst.batch, quantity, purpose: '验证台账领用及归还', borrow, ...(borrow ? { expectedReturnDate: stockDay } : {}) }), filer)).issue
      return (await call(`${root}/issues/${application.id}/dispatch`, 'POST', mutation({ version: application.version }))).issue
    }
    let loan = await issue('3', true)
    const used = await issue('2', false)
    const scan = await call(root + '/scan/resolve', 'POST', { code: stockLabel })
    assert.deepEqual(scan.returnOptions.filter(row => row.issueId === loan.id || row.issueId === used.id).map(row => row.issueId), [used.id, loan.id])
    const listPath = usage => `${root}/issues?` + new URLSearchParams({ usage, q: name })
    assert.equal((await call(listPath('returnable'))).total, 2)
    assert.equal((await call(listPath('issue'))).total, 1)
    assert.equal((await call(listPath('borrow'))).total, 1)
    for (let round = 0; round < 2; round++) {
      loan = (await call(`${root}/issues/${loan.id}`)).issue
      const lot = loan.returnLots[0]
      const body = mutation({ version: loan.version, stockVersion: lot.stockVersion, stockId: lot.stockId, quantity: '1' })
      const path = `${root}/issues/${loan.id}/return`
      await call(path, 'POST', { ...body, amount: '0' }, keeper, 400)
      const result = (await call(path, 'POST', body)).issue
      assert.equal(result.returnHistory[0].actorName, `预览验收 ${suffix}`)
      assert.equal((await call(path, 'POST', body)).issue.returnHistory.length, round + 1)
      assert.equal(result.borrowedQtyM, (2 - round) * 1000)
    }
    assert.equal((await call(listPath('returned'))).total, 1)

    const removable = await call(orderPath + '/receipts/confirm', 'POST', intake('1', 'SPARE', places[0].path, { batch: `undo-${suffix}` }))
    order = await call(orderPath)
    const removableEvent = (await call(`${root}/receipts?requestId=${order.id}`)).items.find(row => row.arrivalId === removable.arrivalId)
    const reversePath = `${root}/receipts/${removableEvent.id}/reverse`
    const reversal = mutation({ requestVersion: order.version, version: order.items[0].version, reason: '独立撤销打印条件回归' })
    await call(reversePath, 'POST', reversal, keeper, 403)
    await call(reversePath, 'POST', reversal, admin)
    assert.equal((await call(`${root}/stock/batches?receiptId=${removableEvent.id}`)).total, 0)
    assert.match((await paper('acceptance', `arrival-${removable.arrivalId}`)).rows[0][9], /冲正/)

    const backup = await call(root + '/backup', 'GET', undefined, admin)
    assert.equal(backup.platformFormat, 'ruoyi-pg-v23')
    assert.ok(backup.data.lab_receipt.some(row => row.id === first.id))
    assert.equal(backup.data.lab_stock_adjustment.filter(row => row.issue_id === loan.id && row.kind === 'return').length, 2)
    const manifest = await call(integration + '/manifest', 'GET', undefined, null)
    assert.equal(manifest.apiVersion, 1)
    assert.deepEqual(manifest.datasets, ['material-expenses', 'material-outbound'])
    if (process.env.LABOS_TEST_ENABLE_INTEGRATION_CREDENTIAL === '1') {
      const credentialPath = integration + '/material-expenses/credential'
      const credential = await call(credentialPath, 'POST', undefined, admin)
      issuedIntegrationToken = true
      const headers = { 'X-LabOS-Integration-Token': credential.token }
      const prices = await call(`${manifest.materialExpensesPath}?month=${priorDay.slice(0, 7)}&limit=200`, 'GET', undefined, null, 200, headers)
      assert.equal(prices.items.find(row => Number(row.id) === first.id)?.amountCents, '10000')
      assert.ok(!prices.items.some(row => Number(row.id) === second.id))
      const outbound = await call(`${manifest.materialOutboundPath}?limit=200`, 'GET', undefined, null, 200, headers)
      assert.ok(outbound.items.length > 0 && typeof outbound.nextAfterId === 'string')
    }
    context.diagnostic(`预览申报 #${order.id}，A仓 #${received.arrivalId}，B仓 #${other.arrivalId}，归还原单 #${loan.id} / #${used.id}，标签 ${stockLabel}`)
  } finally {
    if (issuedIntegrationToken) await call(integration + '/material-expenses/credential', 'DELETE', undefined, admin)
    await call(`/api/lab/users/${account.id}`, 'PUT', { active: false }, admin)
    await call(`/api/lab/users/${commonAccount.id}`, 'PUT', { active: false }, admin)
  }
})
