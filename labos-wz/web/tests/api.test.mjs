import { test, describe, before } from 'node:test'
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
const base = process.env.LABOS_TEST_API_URL
let token
async function request(path, method='GET', body, auth=token) {
  const response = await fetch(base+path, { method, headers: { 'Content-Type':'application/json', ...(auth ? {Authorization:'Bearer '+auth}: {}) }, body: body === undefined ? undefined : JSON.stringify(body) })
  return response.json()
}
describe('real PostgreSQL + Redis + Java API', {skip: !base}, () => {
  before(async () => {
    const result=await request('/login','POST',{username:'admin',password:process.env.LABOS_TEST_ADMIN_PASSWORD},null)
    assert.equal(result.code,200,result.msg)
    token=result.token
  })
  test('requires authentication',async()=>assert.equal((await request('/system/user/list','GET',undefined,null)).code,401))
  test('loads real identity and backend-generated menus',async()=>{
    const info=await request('/getInfo');assert.equal(info.code,200);assert.equal(info.user.userName,'admin');assert.ok(info.permissions.includes('*:*:*'))
    const menus=await request('/getRouters');assert.equal(menus.code,200);assert.ok(menus.data.some(x=>x.path==='/system'))
  })
  for (const path of ['/system/user/list?pageNum=1&pageSize=1','/system/role/list?pageNum=1&pageSize=1','/system/dept/list','/system/dept/list/exclude/100','/system/config/list','/system/dict/type/list','/system/dict/data/type/sys_normal_disable','/system/post/list','/system/notice/listTop','/monitor/operlog/list','/monitor/logininfor/list']) {
    test(path,async()=>{const r=await request(path);assert.equal(r.code,200,r.msg)})
  }
  test('date filters use PostgreSQL date casts',async()=>{
    for(const path of ['/system/user/list','/system/config/list','/system/role/list','/system/dict/type/list','/monitor/operlog/list','/monitor/logininfor/list']) {
      const r=await request(path+'?'+new URLSearchParams({'params[beginTime]':'2020-01-01','params[endTime]':'2030-01-01',pageNum:'1',pageSize:'5'}))
      assert.equal(r.code,200,r.msg)
    }
  })
  test('ordinary accounts cannot use management APIs',async()=>{
    const suffix=Date.now().toString(36), username=('smoke_'+suffix).padEnd(30,'x'), password=('Temporary-'+suffix+'-Password').padEnd(64,'x')
    const create=await request('/system/user','POST',{userName:username,nickName:'隔离回归账号',password,deptId:100,status:'0',sex:'0',roleIds:[2],postIds:[]})
    assert.equal(create.code,200,create.msg)
    const users=await request('/system/user/list?userName='+username)
    const id=users.rows.find(x=>x.userName===username).userId
    try {
      const login=await request('/login','POST',{username,password},null);assert.equal(login.code,200,login.msg)
      const denied=await request('/system/user/list','GET',undefined,login.token)
      assert.equal(denied.code,403)
    } finally { assert.equal((await request('/system/user/'+id,'DELETE')).code,200) }
  })
  test('notice reading is authenticated, published-only, and idempotent', async () => {
    const suffix = randomBytes(6).toString('hex')
    const ids = []
    let userId
    try {
      for (const status of ['0', '1']) {
        const title = 'notice_' + status + '_' + suffix
        assert.equal((await request('/system/notice', 'POST', {noticeTitle:title, noticeType:'1', noticeContent:'<p>回归公告正文</p>', status})).code, 200)
        const notices = await request('/system/notice/list?noticeTitle=' + title)
        ids.push(notices.rows.find(n => n.noticeTitle === title).noticeId)
      }
      const username = 'notice_' + suffix, password = 'Temporary-' + suffix + '-Password'
      assert.equal((await request('/system/user','POST',{userName:username,nickName:'公告回归用户',password,deptId:100,status:'0',sex:'0',roleIds:[2],postIds:[]})).code,200)
      userId = (await request('/system/user/list?userName=' + username)).rows[0].userId
      const login = await request('/login','POST',{username,password},null)
      assert.equal(login.code,200,login.msg)
      const published = '/system/notice/published/' + ids[0]
      assert.equal((await request(published,'GET',undefined,null)).code,401)
      const read = await request(published,'GET',undefined,login.token)
      assert.equal(read.code,200,read.msg)
      assert.equal(read.data.noticeContent,'<p>回归公告正文</p>')
      assert.equal((await request('/system/notice/published/' + ids[1],'GET',undefined,login.token)).code,404)
      assert.equal((await request('/system/notice/' + ids[1],'GET',undefined,login.token)).code,403)
      for (let i=0;i<2;i++) assert.equal((await request('/system/notice/markRead?noticeId=' + ids[0],'POST',undefined,login.token)).code,200)
      const readUsers = await request('/system/notice/readUsers/list?noticeId=' + ids[0])
      assert.equal(readUsers.code,200,readUsers.msg)
      assert.equal(readUsers.rows.filter(u => Number(u.userId) === userId).length,1)
      assert.equal(readUsers.rows.find(u => Number(u.userId) === userId).userName,username)
      const top = await request('/system/notice/listTop','GET',undefined,login.token)
      assert.ok(top.data.find(n => n.noticeId === ids[0]).isRead)
      assert.ok(!top.data.some(n => n.noticeId === ids[1]))
    } finally {
      if (userId) assert.equal((await request('/system/user/' + userId,'DELETE')).code,200)
      if (ids.length) assert.equal((await request('/system/notice/' + ids.join(','),'DELETE')).code,200)
    }
  })
  test('all five data scopes and reparented descendant departments work on PostgreSQL', async () => {
    const prefix = 'scope_' + randomBytes(5).toString('hex')
    const depts = [], users = []
    let roleId
    async function dept(label,parentId) {
      const deptName = prefix + label
      assert.equal((await request('/system/dept','POST',{deptName,parentId,orderNum:0,status:'0'})).code,200)
      const id = (await request('/system/dept/list?deptName=' + deptName)).data.find(d => d.deptName === deptName).deptId
      depts.push(id)
      return id
    }
    async function user(label,deptId,role) {
      const username = prefix + label, password = 'Temporary-' + prefix + '-Password'
      assert.equal((await request('/system/user','POST',{userName:username,nickName:'数据范围回归',password,deptId,status:'0',sex:'0',roleIds:[role],postIds:[]})).code,200)
      const id = (await request('/system/user/list?userName=' + username)).rows.find(u => u.userName === username).userId
      users.push(id)
      return { id, username, password }
    }
    try {
      const a = await dept('_a',100), b = await dept('_b',100)
      const child = await dept('_child',a), grandchild = await dept('_grand',child)
      const roleKey = prefix + '_role'
      assert.equal((await request('/system/role','POST',{roleName:roleKey,roleKey,roleSort:1,status:'0',dataScope:'4',menuIds:[1,100,1000],deptIds:[],menuCheckStrictly:true,deptCheckStrictly:true})).code,200)
      roleId = (await request('/system/role/list?roleKey=' + roleKey)).rows.find(r => r.roleKey === roleKey).roleId
      const reader = await user('_reader',a,roleId), peer = await user('_peer',a,2)
      const cUser = await user('_child',child,2), gUser = await user('_grand',grandchild,2), outsider = await user('_outside',b,2)
      async function scope(dataScope,expected,deptIds=[]) {
        assert.equal((await request('/system/role/dataScope','PUT',{roleId,dataScope,deptIds,deptCheckStrictly:true})).code,200)
        const login = await request('/login','POST',reader,null)
        assert.equal(login.code,200,login.msg)
        const list = await request('/system/user/list?userName=' + prefix,'GET',undefined,login.token)
        assert.equal(list.code,200,list.msg)
        assert.deepEqual(list.rows.map(u => u.userName).sort(),expected.map(u => u.username).sort())
        return login.token
      }
      await scope('4',[reader,peer,cUser,gUser])
      await scope('3',[reader,peer])
      const self = await scope('5',[reader])
      assert.notEqual((await request('/system/user/' + outsider.id,'GET',undefined,self)).code,200)
      await scope('2',[outsider],[b])
      await scope('1',[reader,peer,cUser,gUser,outsider])
      assert.equal((await request('/system/dept','PUT',{deptId:child,deptName:prefix + '_child',parentId:b,orderNum:0,status:'0'})).code,200)
      const moved = await request('/system/dept/' + grandchild)
      assert.equal(moved.code,200,moved.msg)
      assert.equal(moved.data.ancestors,'0,100,' + b + ',' + child)
      await scope('4',[reader,peer])
    } finally {
      if (users.length) assert.equal((await request('/system/user/' + users.join(','),'DELETE')).code,200)
      if (roleId) assert.equal((await request('/system/role/' + roleId,'DELETE')).code,200)
      for (const id of depts.reverse()) assert.equal((await request('/system/dept/' + id,'DELETE')).code,200)
    }
  })
  test('least-privilege runtime can clean isolated logs', {skip:process.env.LABOS_TEST_ALLOW_LOG_CLEAN !== '1'}, async () => {
    for (const path of ['/monitor/operlog/clean','/monitor/logininfor/clean']) {
      const result = await request(path,'DELETE')
      assert.equal(result.code,200,result.msg)
    }
  })

})
