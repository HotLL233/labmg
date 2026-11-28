const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')

// Only used against the loopback ports allocated by staged-smoke.py.
module.exports = async function seed(base, token, keeperToken) {
  async function api(path, body, bearer = token) {
    const response = await fetch(base + '/api' + path, {
      method: body ? 'POST' : 'GET',
      headers: { authorization: `Bearer ${bearer}`, 'content-type': 'application/json' },
      body: body && JSON.stringify(body)
    })
    const result = await response.json()
    assert.equal(result.code, 200, `${path}: ${result.msg}`)
    return result.data
  }
  const material = (path, body, bearer) => api('/lab/materials' + path, body, bearer)
  const key = () => ({ requestIdempotencyKey: randomUUID() })
  const today = new Date().toLocaleDateString('sv-SE', { timeZone: 'Asia/Shanghai' })
  const returnDate = new Date(Date.now() + 7 * 86400000).toLocaleDateString('sv-SE', { timeZone: 'Asia/Shanghai' })
  const categoryId = (await material('/categories', { name: 'UI 布局测试' })).id
  const regionId = (await material('/regions', { name: '分析实验室' })).id
  const manufacturer = '界面验证厂家'
  const location = '分析实验室 / 试剂库 / 防火柜 A / 第二层 / 带有较长库位描述的测试架'
  const note = '这是一段完整库存备注，用于验证在详情里仍可读取的多行内容。\n'.repeat(5).trim()
  const spec = '500 mL / 瓶 · 分析纯 · 长规格测试：' + 'REF-2026-1234567890'.repeat(4)
  const purpose = '跨步骤复测，用途保留完整，用于验证长文本不会撑开工作台。'.repeat(4)
  const warehouse = 'MAIN'
  const identities = { regionId, warehouse, manufacturer }
  const create = async (name, trackingMode, unit, size) => ({ name, ...await material('/catalog', { name, spec: size, unit, categoryId, trackingMode }) })
  const reagent = await create('界面试剂', 'quantity', '瓶', spec)
  const tool = await create('界面检测夹具', 'unit', '件', '不锈钢 150 mm')
  const lot = (catalogId, batch, expiryDate = '') => ({ ...identities, catalogId, batch, expiryDate })
  const reagentLot = lot(reagent.id, 'LAYOUT-REAGENT', returnDate)
  const toolLot = lot(tool.id, 'LAYOUT-TOOLS')
  const quick = (identity, quantity, extra) => material('/openings/quick', { ...identity, quantity, ...extra, ...key() })
  const opened = await quick(reagentLot, '4', { location, note, amount: '40' })
  const units = await quick(toolLot, '3', { location: '工具柜 B / 第三格', amount: '180' })
  await quick(lot(reagent.id, 'LAYOUT-OTHER'), '2', { amountPending: true })
  const reagentStock = () => material(`/stock/batches?detail=1&stockId=${opened.stockId}`).then(r => r.items[0])
  const issue = (identity, stockId, extra = {}) => material('/issues', { ...identity, stockId, purpose, quantity: '1', ...extra, ...key() }).then(r => r.issue)
  for (const measuredRemainder of ['300', '180']) {
    const created = await issue(reagentLot, opened.stockId)
    await material(`/issues/${created.id}/dispatch`, { version: created.version, ...key() })
    await material('/stock/adjustments', {
      ...reagentLot, stockId: opened.stockId, stockVersion: (await reagentStock()).version,
      date: today, issueId: created.id, adjustKind: 'return', direction: 'increase', reason: '界面开封归还',
      bottleOpenedOn: today, measureUnit: 'mL', packageCapacity: '500', measuredRemainder, ...key()
    })
  }
  const remaining = await reagentStock()
  assert.deepEqual(remaining.openedBottles.map(bottle => bottle.measuredRemainder), ['300', '180'])
  const borrow = await issue(toolLot, units.stockId, { quantity: '2', borrow: true, expectedReturnDate: returnDate })
  const issued = (await material(`/issues/${borrow.id}/dispatch`, { version: borrow.version, unitCodes: units.units.slice(0, 2).map(u => u.code), ...key() })).issue
  await material(`/incidents/issues/${borrow.id}/report`, { version: issued.version, unitCodes: [units.units[0].code], kind: 'damage', quantity: '1', reason: '隔离夹具磨损', ...key() })
  const count = await material('/inventory-counts', { title: '界面测试盘点', stockIds: [opened.stockId, units.stockId], ...key() })
  const order = await material('/requests/batch-draft', {
    title: '界面测试申报', items: [{ catalogId: reagent.id, categoryId, regionId, warehouse, manufacturer, quantity: '3', purpose }], ...key()
  }, keeperToken)
  const submitted = await material(`/requests/${order.id}/submit`, { requestVersion: order.version }, keeperToken)
  const item = submitted.items[0]
  await material(`/requests/${order.id}/receipts/confirm`, {
    version: submitted.version, ...key(), items: [{ itemId: item.id, itemVersion: item.version, quantity: '1', amount: '6', date: today,
      manufacturerStatus: 'known', manufacturer, batch: 'LAYOUT-ARRIVAL', expiryDate: '', location: '', note, rejectedQuantity: '0' }]
  })
  await api('/lab/records', { module: 'assets', title: '界面校准设备', status: '使用中',
    data: { asset_stage: 'filing', asset_no: 'UI-EQUIP-01', model: '台式测试仪 QA-150', custodian: '设备负责人', location, calibration_due: returnDate } })
  return { reagent, tool, opened, units, reagentLot, toolLot, manufacturer, note, location, spec, purpose, count, order, item, returnDate }
}
