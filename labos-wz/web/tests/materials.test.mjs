import { test } from 'node:test'
import assert from 'node:assert/strict'
import { randomUUID, randomBytes } from 'node:crypto'
import pg from 'pg'
const base = process.env.LABOS_TEST_API_URL
const database = process.env.LABOS_TEST_DATABASE_URL

test('materials: real partial receipts, idempotency, isolation, stock locks, ledger and decimal validation', { skip: !base || !database }, async () => {
  let token
  async function req(path, method = 'GET', body, auth = token, key = randomUUID()) {
    return (await fetch(base + path, { method, headers: { 'Content-Type': 'application/json', 'Idempotency-Key': key, ...(auth ? { Authorization: 'Bearer ' + auth } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) })).json()
  }
  const ok = result => { assert.equal(result.code, 200, result.msg); return result.data }
  const login = await req('/login', 'POST', { username: 'admin', password: process.env.LABOS_TEST_ADMIN_PASSWORD }, null)
  ok(login); token = login.token
  const suffix = randomBytes(5).toString('hex'), roleKey = 'mat_' + suffix, users = []
  let roleId
  const client = new pg.Client({ connectionString: database }); await client.connect()
  try {
    assert.equal((await req('/materials/stock', 'GET', undefined, null)).code, 401)
    ok(await req('/system/role', 'POST', { roleName: roleKey, roleKey, roleSort: 9, status: '0', menuIds: [3000, 3002], deptIds: [], menuCheckStrictly: true, deptCheckStrictly: true }))
    roleId = (await req('/system/role/list?roleKey=' + roleKey)).rows.find(r => r.roleKey === roleKey).roleId
    async function user(label, role) {
      const username = 'mat_' + label + suffix, password = 'Temporary-' + suffix + '-Password'
      ok(await req('/system/user', 'POST', { userName: username, nickName: label, password, deptId: 100, status: '0', sex: '0', roleIds: [role], postIds: [] }))
      const id = (await req('/system/user/list?userName=' + username)).rows.find(u => u.userName === username).userId
      users.push(id)
      const login = await req('/login', 'POST', { username, password }, null); ok(login)
      return { token: login.token, id }
    }
    const alice = await user('alice', roleId), bob = await user('bob', roleId), noAccess = await user('none', 2)
    assert.equal((await req('/materials/stock', 'GET', undefined, noAccess.token)).code, 403)
    assert.equal((await req('/materials/catalog', 'POST', { code: 'X', name: 'X', unit: '瓶', specification: '' }, alice.token)).code, 403)
    const material = ok(await req('/materials/catalog', 'POST', { code: 'TEST-' + suffix.toUpperCase(), name: '隔离回归试剂', specification: '100ml', unit: '瓶' })).id
    assert.equal((await req('/materials/requests', 'POST', { title: '错误精度', purpose: 'test', lines: [{ materialId: material, quantity: '1.0001' }] })).code, 400)
    const order = ok(await req('/materials/requests', 'POST', { title: '验收回归 ' + suffix, purpose: '隔离业务测试', lines: [{ materialId: material, quantity: '10.000' }] }, alice.token)).id
    assert.equal((await req('/materials/requests/' + order, 'GET', undefined, bob.token)).code, 403)
    assert.ok(!ok(await req('/materials/requests', 'GET', undefined, bob.token)).rows.some(r => r.id === order))
    let detail = ok(await req('/materials/requests/' + order))
    const line = detail.lines[0], snapshot = JSON.parse(line.snapshot)
    assert.equal(snapshot.name, '隔离回归试剂'); assert.equal(detail.revision, 1)
    const receipt = { version: detail.version, lineId: line.id, quantity: '4.000', amount: '40.01', warehouse: '隔离中文仓库', batch: suffix }
    assert.equal((await req(`/materials/requests/${order}/receipts`, 'POST', receipt, alice.token)).code, 403)
    const key = randomUUID()
    const results = await Promise.all([req(`/materials/requests/${order}/receipts`, 'POST', receipt, token, key), req(`/materials/requests/${order}/receipts`, 'POST', receipt, token, key)])
    assert.equal(ok(results[0]).receiptId, ok(results[1]).receiptId)
    assert.equal((await req(`/materials/requests/${order}/receipts`, 'POST', { ...receipt, amount: '40.02' }, token, key)).code, 409)
    assert.equal((await req(`/materials/requests/${order}/receipts`, 'POST', receipt)).code, 409)
    detail = ok(await req('/materials/requests/' + order)); assert.equal(detail.status, 'partial'); assert.equal(Number(detail.lines[0].received), 4)
    assert.equal((await req(`/materials/requests/${order}/receipts`, 'POST', { ...receipt, version: detail.version, quantity: '7' })).code, 409)
    const last = ok(await req(`/materials/requests/${order}/receipts`, 'POST', { ...receipt, version: detail.version, quantity: '6', amount: '60' }))
    detail = ok(await req('/materials/requests/' + order)); assert.equal(detail.status, 'completed'); assert.equal(Number(detail.lines[0].received), 10)
    assert.equal(JSON.parse(detail.lines[0].snapshot).name, snapshot.name)
    const stockId = last.stockId
    const first = ok(await req('/materials/issues', 'POST', { stockId, quantity: '6', purpose: '并发领用甲' }, alice.token)).id
    const second = ok(await req('/materials/issues', 'POST', { stockId, quantity: '6', purpose: '并发领用乙' }, bob.token)).id
    assert.ok(!ok(await req('/materials/issues', 'GET', undefined, alice.token)).rows.some(r => r.id === second))
    assert.equal((await req(`/materials/issues/${first}/issue`, 'POST', { version: 1, reason: '' }, alice.token)).code, 403)
    const dispatched = await Promise.all([req(`/materials/issues/${first}/issue`, 'POST', { version: 1, reason: '' }), req(`/materials/issues/${second}/issue`, 'POST', { version: 1, reason: '' })])
    assert.deepEqual(dispatched.map(r => r.code).sort(), [200, 409])
    let stock = ok(await req('/materials/stock?search=TEST-' + suffix.toUpperCase())).rows.find(s => s.id === stockId)
    assert.equal(Number(stock.quantity), 4); assert.equal(Number(stock.amount), 40)
    const remains = ok(await req('/materials/issues', 'POST', { stockId, quantity: '4', purpose: '清零尾差' }, alice.token)).id
    ok(await req(`/materials/issues/${remains}/issue`, 'POST', { version: 1, reason: '' }))
    stock = ok(await req('/materials/stock?search=TEST-' + suffix.toUpperCase())).rows.find(s => s.id === stockId)
    assert.equal(Number(stock.quantity), 0); assert.equal(Number(stock.amount), 0)
    const pending = dispatched[0].code === 409 ? first : second
    const pendingOwner = pending === first ? alice : bob, other = pending === first ? bob : alice
    assert.equal((await req(`/materials/issues/${pending}/cancel`, 'POST', { version: 1, reason: '测试取消' }, other.token)).code, 403)
    ok(await req(`/materials/issues/${pending}/cancel`, 'POST', { version: 1, reason: '测试取消' }, pendingOwner.token))
    const movements = ok(await req(`/materials/stock/${stockId}/movements`)); assert.equal(movements.length, 4)
    const balance = (await client.query('SELECT s.quantity=SUM(m.quantity) AND s.amount=SUM(m.amount) AS balanced FROM lab_stock s JOIN lab_movement m ON m.stock_id=s.id WHERE s.id=$1 GROUP BY s.id', [stockId])).rows[0]
    assert.equal(balance.balanced, true)
    assert.equal((await client.query('SELECT count(*)::int AS n FROM lab_receipt WHERE line_id=$1', [line.id])).rows[0].n, 2)
    assert.equal((await req('/materials/stock?pageSize=999')).data.rows.length <= 100, true)
  } finally {
    // Audited business facts deliberately remain in this disposable database; never erase production ledgers.
    for (const id of users) ok(await req('/system/user/' + id, 'DELETE'))
    if (roleId) ok(await req('/system/role/' + roleId, 'DELETE'))
    await client.end()
  }
})
