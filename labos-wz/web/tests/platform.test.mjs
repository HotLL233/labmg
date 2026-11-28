import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
const sql = fs.readFileSync(new URL('../../sql/001-platform.sql', import.meta.url), 'utf8')
test('bootstrap does not drop existing data or enable a known-password account', () => {
  assert.doesNotMatch(sql, /\bDROP\s+TABLE|\bTRUNCATE\s+TABLE/i)
  assert.doesNotMatch(sql, /7JB720yubVSZvUI0rEqK/)
  assert.match(sql, /'00','','1','0','bootstrap'/)
})
test('runtime uses PostgreSQL dialect and no enabled Druid console', () => {
  const config = fs.readFileSync(new URL('../../backend/ruoyi-admin/src/main/resources/application.yml', import.meta.url), 'utf8')
  const db = fs.readFileSync(new URL('../../backend/ruoyi-admin/src/main/resources/application-druid.yml', import.meta.url), 'utf8')
  assert.match(config, /helperDialect: postgresql/)
  assert.match(db, /driverClassName: org.postgresql.Driver/)
  assert.match(db, /statViewServlet:\s+enabled: false/)
})
test('new login does not prefill or persist passwords', () => {
  const login = fs.readFileSync(new URL('../src/views/login.vue', import.meta.url), 'utf8')
  assert.doesNotMatch(login, /admin123|Cookies\.set|localStorage\.setItem\([^,]*password/i)
  assert.match(login, /password: ''/)
})
