import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import pg from 'pg'
import { randomBytes } from 'node:crypto'
const url = process.env.LABOS_TEST_DATABASE_URL
test('PostgreSQL bootstrap, identities, ancestor matching, and idempotent notice reads', { skip: !url }, async () => {
  const client = new pg.Client({ connectionString: url })
  const schema = 'labos_test_' + randomBytes(8).toString('hex')
  await client.connect()
  try {
    await client.query(`CREATE SCHEMA ${schema}`)
    await client.query(`SET search_path TO ${schema}`)
    await client.query(fs.readFileSync(new URL('../../sql/001-platform.sql', import.meta.url), 'utf8'))
    const admin = (await client.query("SELECT password,status FROM sys_user WHERE user_id=1")).rows[0]
    assert.equal(admin.password, '')
    assert.equal(admin.status, '1')
    const role = (await client.query("INSERT INTO sys_role(role_name,role_key,role_sort,status,menu_check_strictly,dept_check_strictly) VALUES('测试角色','test',1,'0',false,true) RETURNING menu_check_strictly,dept_check_strictly")).rows[0]
    assert.equal(role.menu_check_strictly,false)
    assert.equal(role.dept_check_strictly,true)
    const dept = (await client.query("INSERT INTO sys_dept(parent_id,ancestors,dept_name,status,del_flag) VALUES(100,'0,100','测试部门','0','0') RETURNING dept_id")).rows[0]
    assert.ok(Number(dept.dept_id) > 1999)
    assert.equal((await client.query("SELECT count(*) FROM sys_dept WHERE CAST($1 AS text) = ANY(string_to_array(ancestors, ','))", [100])).rows[0].count, '1')
    const notice = (await client.query("INSERT INTO sys_notice(notice_title,notice_type,notice_content,status) VALUES('测试公告','1','正文内容','0') RETURNING notice_id")).rows[0]
    for (let i=0; i<2; i++) await client.query('INSERT INTO sys_notice_read(notice_id,user_id,read_time) VALUES($1,1,CURRENT_TIMESTAMP) ON CONFLICT(notice_id,user_id) DO NOTHING', [notice.notice_id])
    assert.equal((await client.query('SELECT count(*) FROM sys_notice_read')).rows[0].count, '1')
    assert.equal((await client.query('SELECT notice_content::text FROM sys_notice WHERE notice_id=$1',[notice.notice_id])).rows[0].notice_content, '正文内容')
  } finally {
    await client.query('ROLLBACK').catch(() => {})
    await client.query('SET search_path TO public')
    // schema is generated above, never supplied by a caller or read from user data.
    await client.query(`DROP SCHEMA IF EXISTS ${schema} CASCADE`)
    await client.end()
  }
})
