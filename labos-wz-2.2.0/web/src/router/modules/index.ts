import type { AppRouteRecord } from '@/types/router'
import { managementSections } from '@/api/native-navigation'

export const routeModules: AppRouteRecord[] = [{
  path: '/materials',
  name: 'Materials',
  component: '/index/index',
  redirect: '/materials/inventory-reagent',
  meta: { title: '物资管理', icon: 'ri:archive-line' },
  children: [
    {
      path: 'notifications', name: 'MaterialNotifications', component: '/materials/notifications',
      meta: { title: '站内通知', isHide: true, keepAlive: false }
    },
    {
      path: 'requests/new/workbench', name: 'NewRequestWorkbench', component: '/materials/workbench',
      meta: { title: '新建物资申报', isHide: true, activePath: '/materials/requests' }
    },
    {
      path: 'requests/:id/workbench', name: 'RequestWorkbench', component: '/materials/workbench',
      meta: { title: '物资申报办理', isHide: true, activePath: '/materials/requests' }
    },
    {
      path: 'acceptance/:id/workbench', name: 'AcceptanceWorkbench', component: '/materials/workbench',
      meta: { title: '本次验收', isHide: true, activePath: '/materials/acceptance' }
    },
    {
      path: 'prices', name: 'MaterialPrices', component: '/materials/prices',
      meta: { title: '入库明细', isHide: true, activePath: '/materials/tools' }
    },
    {
      path: 'guest-borrows', name: 'GuestBorrowList', component: '/materials/guest-borrows',
      meta: { title: '无账号领用申请', isHide: true, activePath: '/materials/issues' }
    },
    {
      path: 'issues/new/workbench', name: 'NewIssueWorkbench', component: '/materials/workbench',
      meta: { title: '申请领用', isHide: true, activePath: '/materials/issues' }
    },
    {
      path: 'issues/:id/workbench', name: 'IssueWorkbench', component: '/materials/workbench',
      meta: { title: '领用办理', isHide: true, activePath: '/materials/issues' }
    },
    {
      path: 'original/:id', name: 'RequestOriginal', component: '/materials/request-original',
      meta: { title: '固定修订原单', isHide: true, activePath: '/materials/requests' }
    },
    {
      path: 'quick-opening', name: 'QuickOpening', component: '/materials/quick-opening',
      meta: { title: '期初快速建库', isHide: true, activePath: '/materials/inventory' }
    },
    {
      path: 'tools', name: 'MaterialTools', component: '/materials/tools',
      meta: { title: '物资维护', icon: 'ri:settings-3-line', keepAlive: false }
    },
    {
      path: 'incidents', name: 'MaterialIncidents', component: '/materials/incidents',
      meta: { title: '物资异常处理', isHide: true, activePath: '/materials/inventory' }
    },
    {
      path: 'inventory-counts', name: 'MaterialInventoryCounts', component: '/materials/inventory-counts',
      meta: { title: '库存盘点', isHide: true, activePath: '/materials/inventory' }
    },
    {
      path: 'families', name: 'MaterialFamilies', component: '/materials/families',
      meta: { title: '品种汇总', isHide: true, activePath: '/materials/inventory' }
    },
    {
      path: 'inventory-reagent', name: 'InventoryReagent', component: '/materials/list',
      meta: { title: '试剂耗材台账', icon: 'ri:flask-line', warehouse: 'REAGENT_CONSUMABLE', keepAlive: false }
    },
    {
      path: 'inventory-consumable', name: 'InventoryConsumable', redirect: '/materials/inventory-reagent',
      meta: { title: '耗材库存台账', isHide: true }
    },
    {
      path: 'inventory-office', name: 'InventoryOffice', component: '/materials/list',
      meta: { title: '办公劳保台账', icon: 'ri:printer-line', warehouse: 'OFFICE', keepAlive: false }
    },
    {
      path: 'inventory', name: 'Inventory', component: '/materials/list',
      meta: { title: '全部库存台账', isHide: true, keepAlive: false }
    },
    {
      path: 'catalog', name: 'Catalog', component: '/materials/list',
      meta: { title: '物资信息库', icon: 'ri:book-2-line', activePath: '/materials/inventory', keepAlive: false }
    },
    {
      path: 'purchase-catalog', name: 'PurchaseCatalog', component: '/materials/purchase-catalog',
      meta: { title: '公司存货档案', icon: 'ri:book-2-line', keepAlive: false }
    },
    {
      path: 'requests', name: 'RequestList', component: '/materials/workflow',
      meta: { title: '物资申报', icon: 'ri:file-list-3-line', keepAlive: false }
    },
    {
      path: 'acceptance', name: 'AcceptanceList', component: '/materials/workflow',
      meta: { title: '到货验收', icon: 'ri:checkbox-circle-line', keepAlive: false }
    },
    {
      path: 'issues', name: 'IssueList', component: '/materials/workflow',
      meta: { title: '领用记录', icon: 'ri:hand-coin-line', keepAlive: false }
    },
    {
      path: 'requests/:id', name: 'RequestDetail', component: '/materials/workflow',
      meta: { title: '申报详情', isHide: true, activePath: '/materials/requests' }
    },
    {
      path: 'acceptance/:id', name: 'AcceptanceDetail', component: '/materials/workflow',
      meta: { title: '验收单据', isHide: true, activePath: '/materials/acceptance' }
    },
    {
      path: 'issues/:id', name: 'IssueDetail', component: '/materials/workflow',
      meta: { title: '领用详情', isHide: true, activePath: '/materials/issues' }
    },
    {
      path: 'catalog/:id', name: 'CatalogDetail', component: '/materials/detail',
      meta: { title: '物资详情', isHide: true, activePath: '/materials/catalog' }
    },
    {
      path: 'inventory/detail', name: 'StockDetail', component: '/materials/detail',
      meta: { title: '库存详情', isHide: true, activePath: '/materials/inventory' }
    }
  ]
}, {
  path: '/records/:module', name: 'BusinessRecords', component: '/records/index',
  meta: { title: '设备与模板', isHide: true, keepAlive: false }
}, {
  path: '/datahub', name: 'DataHub', component: '/datahub/index',
  meta: { title: '导出与备份', icon: 'ri:download-cloud-line', keepAlive: false }
}, {
  path: '/management', name: 'Management', component: '/index/index', redirect: '/management/accounts',
  meta: { title: '系统管理', icon: 'ri:settings-3-line' },
  children: [
    ...managementSections.map(({ key: section, label }) => ({
      path: section, name: 'Management' + section, component: '/management/index',
      meta: { title: label, keepAlive: false }
    })),
    { path: 'permissions', name: 'ManagementPermissionsAlias', redirect: '/management/roles', meta: { title: '角色权限', isHide: true } }
  ]
}, {
  path: '/audit', name: 'Audit', component: '/audit/index',
  meta: { title: '审计日志', icon: 'ri:history-line', keepAlive: false }
}, {
  path: '/trash', name: 'Trash', component: '/trash/index',
  meta: { title: '回收站', icon: 'ri:delete-bin-line', keepAlive: false }
}]
