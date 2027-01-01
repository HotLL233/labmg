import { expect, test } from '@playwright/test'

const stock = {
  id: 15, catalogId: 7, regionId: 1, warehouse: 'MAIN', active: true,
  code: 'CS-07', name: '列设置样品', spec: '50 mL', unit: '瓶', manufacturer: '测试厂家',
  qtyM: 2000, regionName: '一区', location: '一号架', categoryName: '耗材', trackingMode: 'quantity'
}
const pendingReceipt = { ...stock, date: '2026-12-05', receiptId: 9, priceVersion: 1, sourceKind: 'receipt', state: 'pending' }
const mockMaterials = {
  '/stock/batches': { items: [stock], total: 1 },
  '/catalog': { items: [stock], total: 1 },
  '/inventory-counts': { items: [], total: 0 },
  '/inbound': { items: [pendingReceipt], total: 1 },
  '/receipts': { items: [{ ...pendingReceipt, id: 9, type: 'acceptance', snapshot: stock }], total: 1 },
  '/meta': {
    capabilities: { createIssue: true, advancedRead: true, viewAmount: true, adjustStock: true },
    regions: [{ id: 1, name: '一区' }], categories: [{ id: 1, name: '耗材' }],
    warehouses: [{ code: 'MAIN', name: '主仓库' }], openingClosed: true, quantityScale: 1000, amountScale: 100
  }
}

async function mockSession(page) {
  const identity = { id: 101 }
  await page.route(url => url.pathname.startsWith('/api/'), async route => {
    const path = new URL(route.request().url()).pathname
    if (path === '/api/getInfo') {
      await route.fulfill({ json: { code: 200, user: { userId: identity.id, userName: `test-${identity.id}` }, roles: ['admin'], permissions: ['*:*:*'] } })
    } else {
      await route.fulfill({ json: { code: 200, data: mockMaterials[path.replace('/api/lab/materials', '')] || [] } })
    }
  })
  return identity
}

const button = scope => scope.getByRole('button', { name: '显示列', exact: true })
const settings = page => page.getByRole('dialog', { name: '显示列', exact: true })
const checkbox = (panel, name) => panel.getByRole('checkbox', { name, exact: true })
const toggle = (panel, name) => panel.getByText(name, { exact: true }).click()
const header = (page, name) => page.locator('.el-table__header').getByText(name, { exact: true })

test('列设置即时生效，按账号和列表保存，可恢复默认', async ({ page }) => {
  const identity = await mockSession(page)
  await page.setViewportSize({ width: 1760, height: 960 })
  await page.goto('/#/materials/inventory')
  await expect(page.getByRole('button', { name: stock.name })).toBeVisible()
  const headerCells = page.locator('.el-table__header th .cell')
  const defaultOrder = await headerCells.allTextContents()
  const panel = settings(page)
  await button(page).focus()
  await page.keyboard.press('Enter')
  await expect(panel).toBeVisible()
  await expect(checkbox(panel, '操作')).toBeDisabled()
  await expect(checkbox(panel, '物资名称')).toBeDisabled()
  await expect(checkbox(panel, '规格')).toBeChecked()
  await toggle(panel, '规格')
  await expect(header(page, '规格')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '申请领用或借用' })).toBeVisible()
  await page.reload()
  await expect(page.getByRole('button', { name: stock.name })).toBeVisible()
  await expect(header(page, '规格')).toHaveCount(0)
  await page.goto('/#/materials/catalog')
  await expect(header(page, '规格')).toBeVisible()
  identity.id = 102
  await page.goto('/#/materials/inventory')
  await page.reload()
  await expect(header(page, '规格')).toBeVisible()
  identity.id = 101
  await page.reload()
  await button(page).click()
  await expect(checkbox(panel, '规格')).not.toBeChecked()
  await panel.getByRole('button', { name: '恢复默认' }).click()
  await expect(header(page, '规格')).toBeVisible()
  await expect(checkbox(panel, '规格')).toBeChecked()
  await expect(headerCells).toHaveText(defaultOrder)
})

test('库存卡片可显示默认收起的列，盘点不丢已选批次', async ({ page }) => {
  await mockSession(page)
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/#/materials/inventory')
  const manufacturer = page.locator('.el-table__body td[data-label="厂家"]')
  await expect(page.getByRole('button', { name: stock.name })).toBeVisible()
  const panel = settings(page)
  await button(page).click()
  await expect(checkbox(panel, '厂家')).not.toBeChecked()
  await toggle(panel, '厂家')
  await expect(manufacturer).toBeVisible()
  await page.reload()
  await expect(manufacturer).toBeVisible()
  await page.goto('/#/materials/inventory-counts')
  await page.getByRole('button', { name: '新建盘点单', exact: true }).click()
  const picker = page.getByRole('dialog', { name: '新建盘点单', exact: true })
  await picker.locator('.el-table__body label.el-checkbox').click()
  await expect(picker.getByRole('status')).toContainText('已选 1 项')
  await button(picker).click()
  await expect(checkbox(panel, '选择')).toBeDisabled()
  await toggle(panel, '厂家')
  await expect(picker.getByRole('status')).toContainText('已选 1 项')
  await expect(picker.locator('.el-table__body input[type="checkbox"]')).toBeChecked()
})

test('隐藏金额列后仍可补填，结束录入后恢复个人设置', async ({ page }) => {
  await mockSession(page)
  await page.goto('/#/materials/prices')
  const panel = settings(page)
  await button(page).click()
  await toggle(panel, '入库金额（元）')
  await expect(header(page, '入库金额（元）')).toHaveCount(0)
  await button(page).click()
  await page.getByRole('button', { name: '补填金额', exact: true }).click()
  const input = page.getByRole('textbox', { name: `${stock.name}实际入库总额` })
  await input.fill('50.00')
  await button(page).click()
  await expect(checkbox(panel, '入库金额（元）')).toBeDisabled()
  await toggle(panel, '参考单价（元）')
  await expect(input).toHaveValue('50.00')
  await button(page).click()
  await page.getByRole('button', { name: '取消', exact: true }).click()
  await expect(header(page, '入库金额（元）')).toHaveCount(0)
})

test('验收历史调整列后保留打印标签入口', async ({ page }) => {
  await mockSession(page)
  await page.goto('/#/materials/acceptance?view=events')
  await expect(page.getByRole('button', { name: '打印标签', exact: true })).toBeVisible()
  const panel = settings(page)
  await button(page).click()
  await expect(checkbox(panel, '标签')).toBeDisabled()
  await toggle(panel, '物资编码')
  await expect(header(page, '物资编码')).toHaveCount(0)
  await expect(page.getByRole('button', { name: '打印标签', exact: true })).toBeVisible()
})

test('库存快捷领用在原页提交，借用才需要归还日期', async ({ page }) => {
  await mockSession(page)
  let submitted
  await page.route('**/api/lab/materials/issues', async route => {
    submitted = route.request().postDataJSON()
    await route.fulfill({ json: { code: 200, data: { issue: { id: 12 } } } })
  })
  await page.goto('/#/materials/inventory?page=1')
  await page.getByRole('button', { name: '申请领用或借用' }).click()
  const dialog = page.getByRole('dialog', { name: '领用／借用' })
  await expect(dialog.getByLabel('预计归还日期')).toHaveCount(0)
  await dialog.getByLabel('申请数量').fill('1')
  await dialog.getByLabel('用途').fill('实验使用')
  await dialog.getByRole('button', { name: '提交申请' }).click()
  await expect(dialog).toBeHidden()
  expect(submitted.stockId).toBe(15)
  expect(submitted.quantity).toBe('1')
  expect(submitted.borrow).toBeUndefined()
  await expect(page).toHaveURL(/inventory/)
  await page.getByRole('button', { name: '申请领用或借用' }).click()
  await dialog.getByText('借用', { exact: true }).click()
  await expect(dialog.getByLabel('预计归还日期')).toBeVisible()
})

test('验收标签原地预览并保留列表', async ({ page }) => {
  await mockSession(page)
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/#/materials/acceptance?view=events')
  await page.getByRole('button', { name: '打印标签', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: '打印验收标签' })
  await expect(dialog.getByRole('button', { name: '打印 / PDF' })).toBeVisible()
  await expect(dialog.getByRole('button', { name: '调整标签设置' })).toBeVisible()
  expect(new URL(page.url()).hash).toBe('#/materials/acceptance?view=events')
  const bounds = await dialog.locator('.el-dialog').boundingBox()
  expect(bounds.height).toBeLessThanOrEqual(844)
})
