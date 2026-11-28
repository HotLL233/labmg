import { test, expect } from '@playwright/test'

const password = process.env.LABOS_TEST_ADMIN_PASSWORD
test.skip(!password, 'Requires an isolated backend and LABOS_TEST_ADMIN_PASSWORD')

async function login(page, username = 'admin', secret = password) {
  await page.goto('/login')
  await expect(page.getByRole('heading', { name: '欢迎登录' })).toBeVisible()
  await expect(page.getByPlaceholder('请输入密码', { exact: true })).toHaveValue('')
  await page.getByPlaceholder('请输入账号', { exact: true }).fill(username)
  await page.getByPlaceholder('请输入密码', { exact: true }).fill(secret)
  await page.getByRole('button', { name: '登录工作台' }).click()
  await expect(page).toHaveURL(/\/index$/)
  await expect(page.getByRole('heading', { name: '常用入口' })).toBeVisible()
  expect(await page.evaluate(value => JSON.stringify({...localStorage, ...sessionStorage}).includes(value), secret)).toBe(false)
  if (username !== 'admin') {
    const reminder = page.getByRole('dialog', { name: '安全提示' })
    await expect(reminder).toBeVisible()
    await reminder.getByRole('button', { name: '取消' }).click()
    await expect(reminder).toBeHidden()
  }
}

async function noPageOverflow(page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1)).toBe(true)
}

test('desktop real login, workbench and management table', async ({ page }, testInfo) => {
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.goto('/login')
  await noPageOverflow(page)
  await page.screenshot({ path: testInfo.outputPath('login-desktop.png'), fullPage: true })
  await login(page)
  await expect(page.getByText('部分数据暂时无法加载，请稍后刷新。')).toHaveCount(0)
  await expect(page.getByRole('link', { name: /用户管理 维护账号/ })).toBeVisible()
  await noPageOverflow(page)
  await expect(page.locator('.tags-view-item.active')).toHaveCSS('background-color', 'rgb(238, 243, 255)')
  await page.screenshot({ path: testInfo.outputPath('workbench-desktop.png'), fullPage: true })
  await page.getByRole('link', { name: /用户管理 维护账号/ }).click()
  await expect(page).toHaveURL(/\/system\/user$/)
  await expect(page.getByRole('cell', { name: 'admin', exact: true })).toBeVisible()
  await noPageOverflow(page)
  await page.screenshot({ path: testInfo.outputPath('users-desktop.png'), fullPage: true })
  await page.goto('/monitor/cache')
  await expect(page.getByText('Redis版本', { exact: true })).toBeVisible()
  await expect(page.locator('canvas')).toHaveCount(2)
  expect(errors).toEqual([])
})

test('mobile real login and workbench fit a 390px screen', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/login')
  await noPageOverflow(page)
  await page.screenshot({ path: testInfo.outputPath('login-mobile.png'), fullPage: true })
  await login(page)
  await noPageOverflow(page)
  await expect(page.getByRole('heading', { name: '实验室业务' })).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('workbench-mobile.png'), fullPage: true })
})

test('ordinary user sees permitted links and reads notices from both entry points', async ({ page, request }) => {
  const api = process.env.LABOS_TEST_API_URL
  test.skip(!api, 'Requires LABOS_TEST_API_URL for isolated test records')
  const admin = await (await request.post(api + '/login', { data: {username:'admin', password} })).json()
  expect(admin.code).toBe(200)
  const headers = { Authorization: 'Bearer ' + admin.token }
  const username = 'ui_' + Date.now().toString(36), secret = 'Ui-Temporary-Password-2026'
  let userId, noticeId
  try {
    expect((await (await request.post(api + '/system/user', {headers, data:{userName:username,nickName:'页面回归账号',password:secret,deptId:100,status:'0',sex:'0',roleIds:[2],postIds:[]}})).json()).code).toBe(200)
    userId = (await (await request.get(api + '/system/user/list?userName=' + username, {headers})).json()).rows[0].userId
    const title = '页面公告_' + username
    expect((await (await request.post(api + '/system/notice', {headers, data:{noticeTitle:title,noticeType:'1',noticeContent:'<p>浏览器回归正文</p><img src=x onerror="window.__noticeXss=true">',status:'0'}})).json()).code).toBe(200)
    noticeId = (await (await request.get(api + '/system/notice/list?noticeTitle=' + title, {headers})).json()).rows[0].noticeId
    await login(page,username,secret)
    await expect(page.locator('.shortcut')).toHaveCount(1)
    await expect(page.locator('.shortcut')).toContainText('个人中心')
    await page.getByRole('button', {name:new RegExp(title)}).click()
    await expect(page.getByRole('dialog').getByText('浏览器回归正文')).toBeVisible()
    await page.getByRole('dialog').getByRole('button', {name:'关闭此对话框'}).click()
    await page.getByRole('button', {name:'打开通知公告'}).click()
    await page.locator('.notice-popover .notice-item-title', {hasText:title}).click()
    await expect(page.locator('.notice-detail-drawer .notice-content')).toHaveText('浏览器回归正文')
    expect(await page.evaluate(() => window.__noticeXss)).toBeUndefined()
    await expect(page.locator('.notice-detail-drawer .notice-content img')).toHaveCount(0)
  } finally {
    if (noticeId) expect((await (await request.delete(api + '/system/notice/' + noticeId, {headers})).json()).code).toBe(200)
    if (userId) expect((await (await request.delete(api + '/system/user/' + userId, {headers})).json()).code).toBe(200)
  }
})
