import { test, describe, before } from 'node:test'
import assert from 'node:assert/strict'
import { randomBytes, randomUUID } from 'node:crypto'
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
  async function labOk(path, method, body, auth = token) {
    const result = await request(path, method, body, auth)
    assert.equal(result.code, 200, result.msg)
    return result.data
  }
  async function labUser(username, role, password) {
    return labOk('/api/lab/users', 'POST', { username, display_name: username, role, password })
  }
  async function loginAs(username, password) {
    const result = await request('/login', 'POST', { username, password }, null)
    assert.equal(result.code, 200, result.msg)
    return result.token
  }
  test('LabOS combines business roles and revokes sessions when roles change', async () => {
    const suffix = randomBytes(5).toString('hex'), username = `roles_${suffix}`, temporaryPassword = `Temporary-${suffix}`
    const users = '/api/lab/users'
    const created = await labOk(users, 'POST', { username, roles: ['lab_manager', 'MATERIAL', 'material'], password: temporaryPassword })
    const path = `${users}/${created.id}`
    try {
      assert.deepEqual(created.roles, ['LAB_MANAGER', 'MATERIAL'])
      assert.equal((await request(path, 'PUT', { roles: [] })).code, 400)
      assert.equal((await request(path, 'PUT', { roles: ['common', 'admin'] })).code, 400)
      assert.deepEqual((await labOk(path, 'PUT', { display_name: '兼任测试' })).roles, created.roles)
      const combined = await loginAs(username, temporaryPassword)
      const identity = await request('/getInfo', 'GET', undefined, combined)
      assert.deepEqual(new Set(identity.roles), new Set(created.roles))
      for (const grant of ['materials:request:review', 'materials:request:submit']) assert.ok(identity.permissions.includes(grant))

      await labOk(users + '/import', 'POST', { rows: [{ username, role: 'material、common' }] })
      assert.equal((await request('/getInfo', 'GET', undefined, combined)).code, 401)
      const reloaded = (await labOk(users)).find(account => account.id === created.id)
      assert.deepEqual(reloaded.roles, ['MATERIAL', 'common'])
      const remaining = await request('/getInfo', 'GET', undefined, await loginAs(username, temporaryPassword))
      assert.ok(remaining.permissions.includes('materials:request:submit'))
      assert.ok(!remaining.permissions.includes('materials:request:review'))
    } finally {
      await labOk(path, 'DELETE')
    }
  })
  test('LabOS password change and reset revoke sessions without changing account data', async () => {
    const suffix = randomBytes(5).toString('hex'), username = `pwd_${suffix}`
    const initial = `Initial-${suffix}`, changed = `Changed-${suffix}`, reset = `Reset-${suffix}`
    const user = await labUser(username, 'common', initial)
    const path = '/api/lab/users/me/password', userPath = `/api/lab/users/${user.id}`
    try {
      const first = await loginAs(username, initial), second = await loginAs(username, initial)
      const body = { oldPassword: initial, newPassword: changed }
      assert.equal((await request(path, 'PUT', body, null)).code, 401)
      assert.equal((await request(path, 'PUT', { ...body, oldPassword: 'incorrect' }, first)).code, 400)
      assert.equal((await request(path, 'PUT', { ...body, newPassword: initial }, first)).code, 400)
      assert.equal((await request(path, 'PUT', { ...body, newPassword: '中'.repeat(25) }, first)).code, 400)
      assert.equal((await request('/getInfo', 'GET', undefined, first)).code, 200)
      await labOk(path, 'PUT', body, first)
      for (const expired of [first, second]) assert.equal((await request('/getInfo', 'GET', undefined, expired)).code, 401)
      const signedIn = await loginAs(username, changed)
      assert.equal((await request(path, 'PUT', { oldPassword: initial, newPassword: reset }, signedIn)).code, 400)
      assert.equal((await request(userPath, 'PUT', { password: reset }, signedIn)).code, 403)
      assert.equal((await request('/api/lab/users/1', 'PUT', { password: reset })).code, 403)
      const updated = await labOk(userPath, 'PUT', { password: reset })
      for (const field of ['username', 'display_name', 'role', 'active']) assert.equal(updated[field], user[field])
      assert.equal((await request('/getInfo', 'GET', undefined, signedIn)).code, 401)
      const resetSession = await loginAs(username, reset)
      assert.equal((await request(path, 'PUT', { oldPassword: changed, newPassword: initial }, resetSession)).code, 400)
      const legacyChange = `Legacy-${suffix}`
      await labOk('/system/user/profile/updatePwd', 'PUT', { oldPassword: reset, newPassword: legacyChange }, resetSession)
      assert.equal((await request('/getInfo', 'GET', undefined, resetSession)).code, 401)
      await loginAs(username, legacyChange)
      assert.equal((await request('/login', 'POST', { username, password: reset }, null)).code, 400)
      const audit = await labOk(`/api/lab/audit?entity=users&entityId=${user.id}`)
      assert.equal(audit.filter(event => event.action === 'CHANGE_PASSWORD').length, 2)
      const logs = await request('/monitor/operlog/list?operName=' + username)
      assert.equal(logs.code, 200)
      assert.ok(logs.rows.some(row => row.operUrl === path))
      for (const password of [initial, changed, reset, legacyChange]) assert.ok(!JSON.stringify([audit, logs.rows]).includes(password))
    } finally {
      await labOk(userPath, 'DELETE')
    }
  })
  test('LabOS request review, withdrawal and delete respect roles and versions', async () => {
    const suffix = randomBytes(5).toString('hex'), password = `Temporary-${suffix}`
    const accountIds = [], root = '/api/lab/materials', orders = `${root}/requests`
    async function actor(label, role) {
      const user = await labUser(label + '_' + suffix, role, password)
      accountIds.push(user.id)
      return loginAs(user.username, password)
    }
    const requestVersion = row => ({ requestVersion: row.version })
    const reviewBody = row => ({ ...requestVersion(row), requestIdempotencyKey: randomUUID() })
    try {
      const filer = await actor('filer', 'common'), director = await actor('director', 'lab_manager'), keeper = await actor('keeper', 'material')
      const categoryId = (await labOk(root + '/categories', 'POST', { name: `回归分类-${suffix}` })).id
      const regionId = (await labOk(root + '/regions', 'POST', { name: `回归区域-${suffix}` })).id
      const line = { name: '回归收纳盒', spec: '小号', unit: '个', categoryId, regionId, warehouse: 'MAIN', quantity: '2' }
      const make = async (label, auth) => labOk(orders + '/batch-draft', 'POST', {
        title: `${label}-${suffix}`, items: [line], requestIdempotencyKey: randomUUID()
      }, auth)
      const remove = (row, auth) => request(`${orders}/${row.id}`, 'DELETE', { ...requestVersion(row), reason: '隔离回归验证' }, auth)
      const review = (row, action, auth, extra) => request(`${orders}/${row.id}/review/${action}`, 'POST', { ...reviewBody(row), ...extra }, auth)

      const draft = await make('回归删除附件', filer), draftPath = `${orders}/${draft.id}`
      const { attachment } = await labOk(draftPath + '/attachments', 'POST', { ...requestVersion(draft), name: '回归附件.pdf', mimeType: 'application/pdf', content: Buffer.from('%PDF-1.4\n%%EOF\n').toString('base64') }, filer)
      assert.equal((await remove(draft, filer)).code, 409)
      const current = await labOk(draftPath, 'GET', undefined, filer)
      assert.equal(current.canDelete, true)
      const sent = await review(current, 'request', keeper)
      assert.equal(sent.code, 200, sent.msg); assert.equal(sent.data.canDelete, false)
      assert.equal((await remove(sent.data, filer)).code, 409)
      const withdrawn = await review(sent.data, 'withdraw', keeper)
      assert.equal(withdrawn.code, 200, withdrawn.msg); assert.equal(withdrawn.data.canDelete, true)
      assert.equal((await remove(withdrawn.data, filer)).code, 200)
      assert.equal((await request(draftPath, 'GET', undefined, filer)).code, 404)
      assert.equal((await request(`${root}/attachments/${attachment.id}/download`, 'GET', undefined, filer)).code, 404)
      const draftAudit = await labOk(`/api/lab/audit?entity=material_request&entityId=${draft.id}`)
      assert.ok(draftAudit.some(event => event.action === 'DELETE_DRAFT' && event.detail.includes('隔离回归验证')))

      const order = await make('回归三角色审核', filer), path = `${orders}/${order.id}`
      const initial = await labOk(path + '/review/request', 'POST', reviewBody(order), keeper)
      assert.equal(initial.reviewState, 'pending_review')
      assert.equal((await review(initial, 'approve', filer)).code, 403)
      assert.equal((await request(path + '/submit', 'POST', requestVersion(initial), keeper)).code, 409)
      const returned = await labOk(path + '/review/return', 'POST', { ...reviewBody(initial), reason: '核对规格后重新送审' }, director)
      assert.equal(returned.reviewState, 'returned'); assert.equal(returned.reviewReturnReason, '核对规格后重新送审')
      assert.equal((await review(initial, 'approve', director)).code, 409)
      const resent = await labOk(path + '/review/request', 'POST', reviewBody(returned), keeper)
      const approved = await labOk(path + '/review/approve', 'POST', reviewBody(resent), director)
      assert.equal(approved.reviewState, 'review_approved'); assert.equal(approved.canSubmit, false)
      assert.ok(approved.reviewApprovedName && approved.reviewApprovedAt)
      const submitted = await labOk(path + '/submit', 'POST', requestVersion(approved), keeper)
      assert.equal(submitted.status, 'submitted'); assert.equal(submitted.progress.status, 'pending')
      assert.ok(submitted.submittedName && submitted.submittedAt)
      assert.equal((await remove(submitted, keeper)).code, 409)
      await labOk(path + '/cancel', 'POST', { ...requestVersion(submitted), reason: '隔离回归结束' }, keeper)

      const catalog = await labOk(root + '/catalog', 'POST', { name: `收纳盒-${suffix}`, spec: '小号', unit: '个', categoryId, trackingMode: 'quantity' })
      const direct = await labOk(orders + '/batch-draft', 'POST', { title: `回归直接提交-${suffix}`, items: [{ ...line, catalogId: catalog.id }], requestIdempotencyKey: randomUUID() }, keeper)
      const ready = await labOk(`${orders}/${direct.id}/submit`, 'POST', requestVersion(direct), keeper)
      const place = await labOk(root + '/storage-places', 'POST', { name: `审核回归库位-${suffix}` }, keeper)
      await labOk(`${orders}/${direct.id}/receipts/confirm`, 'POST', {
        version: ready.version, requestIdempotencyKey: randomUUID(), items: [{ itemId: ready.items[0].id, itemVersion: ready.items[0].version,
          quantity: '2', warehouse: 'MAIN', location: place.path, manufacturerStatus: 'known', date: new Date().toISOString().slice(0, 10), locationVersion: 0, batch: suffix }]
      }, keeper)
      const accepted = await labOk(`${orders}/${direct.id}`, 'GET', undefined, keeper)
      assert.equal(accepted.progress.status, 'done'); assert.equal(accepted.canDelete, false); assert.equal(accepted.canCancel, false)
      assert.equal((await remove(accepted, keeper)).code, 409)
      assert.equal((await request(`${orders}/${direct.id}/cancel`, 'POST', { ...requestVersion(accepted), reason: '回归检查' }, keeper)).code, 409)

      const shared = await labOk(orders, 'POST', { title: `共同申报回归-${suffix}` }, filer)
      const filled = await labOk(`${orders}/${shared.id}/items`, 'POST', { ...line, ...requestVersion(shared) }, keeper)
      assert.equal((await labOk(`${orders}/${shared.id}`, 'GET', undefined, filer)).canDelete, false)
      assert.equal((await remove(filled, filer)).code, 403)
      assert.equal((await remove(filled, keeper)).code, 200)
    } finally {
      for (const id of accountIds) await labOk(`/api/lab/users/${id}`, 'DELETE')
    }
  })
  test('LabOS departmental collaboration has an optional fill deadline independent of review and submit', async () => {
    const suffix = randomBytes(5).toString('hex'), temporaryPassword = `Temporary-${suffix}`
    const accountIds = [], root = '/api/lab/materials', orders = `${root}/requests`
    const deptName = `协作回归跨部门-${suffix}`
    let outsideDept, outsiderId
    async function actor(label, role) {
      const account = await labUser(`${label}_${suffix}`, role, temporaryPassword)
      accountIds.push(account.id)
      return loginAs(account.username, temporaryPassword)
    }
    const path = row => `${orders}/${row.id}`
    const revision = row => ({ requestVersion: row.version })
    const once = body => ({ ...body, requestIdempotencyKey: randomUUID() })
    const future = new Date(Date.now() + 3600_000).toISOString()
    const format = 'ruoyi-pg-v23'
    try {
      const filer = await actor('collab_filer', 'common'), peer = await actor('collab_peer', 'common')
      const keeper = await actor('collab_keeper', 'material'), director = await actor('collab_director', 'lab_manager')
      await labOk('/system/dept', 'POST', { deptName, parentId: 100, orderNum: 0, status: '0' })
      outsideDept = (await labOk(`/system/dept/list?${new URLSearchParams({ deptName })}`)).find(dept => dept.deptName === deptName).deptId
      const outsideName = `collab_outside_${suffix}`
      await labOk('/system/user', 'POST', { userName: outsideName, nickName: '协作回归跨部门', password: temporaryPassword, deptId: outsideDept, status: '0', sex: '0', roleIds: [2], postIds: [] })
      outsiderId = (await request('/system/user/list?userName=' + outsideName)).rows[0].userId
      const outsider = await loginAs(outsideName, temporaryPassword)
      const { categories, regions } = await labOk(root + '/meta', 'GET', undefined, keeper)
      const line = { name: `协作回归物资-${suffix}`, spec: '普通', unit: '件', categoryId: categories[0].id, regionId: regions[0].id, quantity: '1' }

      const title = `部门协作回归-${suffix}`
      assert.equal((await request(orders, 'POST', { title, collaborativeDeadline: future }, filer)).code, 403)
      let row = await labOk(orders, 'POST', { title }, filer)
      assert.equal(row.collaborativeDepartmentId, 100)
      assert.equal(row.collaborativeDeadline, null)
      const list = auth => labOk(`${orders}?requestId=${row.id}`, 'GET', undefined, auth)
      assert.equal((await list(peer)).total, 1)
      assert.equal((await list(outsider)).total, 0)
      assert.equal((await request(path(row), 'GET', undefined, outsider)).code, 403)
      assert.equal((await request(path(row) + '/items', 'POST', { ...revision(row), ...line }, outsider)).code, 403)
      assert.equal((await request(path(row) + '/reopen', 'POST', { ...revision(row), collaborativeDeadline: future }, filer)).code, 403)
      row = await labOk(path(row) + '/items', 'POST', { ...revision(row), ...line }, filer)
      row = await labOk(path(row) + '/items', 'POST', { ...revision(row), ...line }, peer)
      assert.notEqual(row.items[0].authorId, row.items[1].authorId)
      assert.equal(row.items[0].canEdit, false)
      assert.equal(row.items[1].canEdit, true)

      const setDeadline = time => labOk(path(row) + '/reopen', 'POST', { ...revision(row), collaborativeDeadline: time }, keeper)
      row = await setDeadline(future)
      assert.equal(row.canRequestReview, true)
      assert.equal(row.canSubmit, true)
      row = await setDeadline(null)
      assert.equal(row.collaborativeDepartmentId, 100)
      assert.equal(row.collaborativeDeadline, null)
      assert.equal((await list(peer)).total, 1)
      const backup = await labOk(root + '/backup')
      assert.equal(backup.platformFormat, format)
      const saved = backup.data.lab_request.find(entry => entry.id === row.id)
      assert.equal(saved.collaborative_department_id, 100)
      assert.equal(saved.collaborative_deadline, null)
      await labOk(root + '/backup/preflight', 'POST', backup)

      const review = (order, action, auth) => labOk(path(order) + '/review/' + action, 'POST', once(revision(order)), auth)
      const started = await labOk(orders + '/batch-draft', 'POST', once({ title: title + ' · 截止前', items: [line], collaborativeDeadline: future, requestReview: true }), keeper)
      assert.equal(started.reviewState, 'pending_review')
      assert.equal(started.collaborativeOpen, true)
      assert.equal((await request(path(started) + '/items', 'POST', { ...revision(started), ...line }, peer)).code, 409)
      assert.equal((await request(path(started) + '/submit', 'POST', revision(started), keeper)).code, 409)
      const approved = await review(started, 'approve', director)
      assert.equal((await labOk(path(approved) + '/submit', 'POST', revision(approved), keeper)).status, 'submitted')

      const expiresAt = Date.now() + 3500
      row = await setDeadline(new Date(expiresAt).toISOString())
      await new Promise(resolve => setTimeout(resolve, Math.max(0, expiresAt - Date.now() + 200)))
      const afterDeadline = await labOk(path(row), 'GET', undefined, peer)
      assert.equal(afterDeadline.collaborativeOpen, false)
      assert.equal(afterDeadline.canAddItem, false)
      assert.equal((await request(path(row) + '/items', 'POST', { ...revision(row), ...line }, peer)).code, 409)
      const sent = await review(row, 'request', keeper)
      const checked = await review(sent, 'approve', director)
      assert.equal((await labOk(path(checked) + '/submit', 'POST', revision(checked), keeper)).status, 'submitted')
    } finally {
      if (outsiderId) await labOk('/system/user/' + outsiderId, 'DELETE')
      if (outsideDept) await labOk('/system/dept/' + outsideDept, 'DELETE')
      for (const id of accountIds) await labOk('/api/lab/users/' + id, 'PUT', { active: false })
    }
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
