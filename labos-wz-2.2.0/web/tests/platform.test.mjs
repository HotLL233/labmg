import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
const sql = fs.readFileSync(new URL('../../sql/001-platform.sql', import.meta.url), 'utf8')
test('bootstrap does not drop existing data or enable a known-password account', () => {
  assert.doesNotMatch(sql, /\bDROP\s+TABLE|\bTRUNCATE\s+TABLE/i)
  assert.doesNotMatch(sql, /7JB720yubVSZvUI0rEqK/)
  assert.match(sql, /'00','','1','0','bootstrap'/)
})
test('runtime uses Rust tokio-postgres backend without legacy Druid console', () => {
  const cargo = fs.readFileSync(new URL('../../backend-rust/Cargo.toml', import.meta.url), 'utf8')
  const config = fs.readFileSync(new URL('../../backend-rust/src/config.rs', import.meta.url), 'utf8')
  const db = fs.readFileSync(new URL('../../backend-rust/src/db.rs', import.meta.url), 'utf8')
  assert.match(cargo, /tokio-postgres/)
  assert.match(cargo, /deadpool-postgres/)
  assert.match(config, /jdbc:postgresql:\/\//)
  assert.match(db, /deadpool_postgres/)
  assert.equal(fs.existsSync(new URL('../../backend/ruoyi-admin', import.meta.url)), false)
})
test('storage recommendation migration is pure DDL with zero pre-seeded rows', () => {
  const migration = fs.readFileSync(new URL('../../sql/094-storage-recommendation.sql', import.meta.url), 'utf8')
  assert.doesNotMatch(migration, /^\s*INSERT\s+INTO\b/im)
  assert.match(migration, /^BEGIN;\s*$/m)
  assert.match(migration, /^COMMIT;\s*$/m)
})
test('new login does not prefill or persist passwords', () => {
  const login = fs.readFileSync(new URL('../src/views/auth/login/index.vue', import.meta.url), 'utf8')
  assert.doesNotMatch(login, /admin123|Cookies\.set|localStorage\.setItem\([^,]*password/i)
  assert.match(login, /password: ''/)
})
