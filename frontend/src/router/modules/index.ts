import type { AppRouteRecord } from '@/types/router'

export const routeModules: AppRouteRecord[] = [{
  path: '/dashboard', name: 'Dashboard', component: '/dashboard/index',
  meta: { title: '工作台', icon: 'ri:dashboard-line', keepAlive: false }
}, {
  path: '/materials',
  name: 'Materials',
  component: '/index/index',
  redirect: '/materials/inventory',
  meta: { title: '物资管理', icon: 'ri:archive-line' },
  children: [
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
      path: 'tools', name: 'MaterialTools', component: '/materials/tools',
      meta: { title: '物资维护', icon: 'ri:settings-3-line', keepAlive: false }
    },
    {
      path: 'inventory', name: 'Inventory', component: '/materials/list',
      meta: { title: '库存台账', icon: 'ri:stack-line', keepAlive: false }
    },
    {
      path: 'catalog', name: 'Catalog', component: '/materials/list',
      meta: { title: '物资信息库', icon: 'ri:book-2-line', keepAlive: false }
    },
    {
      path: 'requests', name: 'RequestList', component: '/materials/workflow',
      meta: { title: '物资申报', icon: 'ri:file-list-3-line', keepAlive: false }
    },
    {
      path: 'acceptance', name: 'AcceptanceList', component: '/materials/workflow',
      meta: { title: '验收待办', icon: 'ri:checkbox-circle-line', keepAlive: false }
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
  meta: { title: '业务档案', isHide: true, keepAlive: false }
}, {
  path: '/datahub', name: 'DataHub', component: '/datahub/index',
  meta: { title: '导出与备份', icon: 'ri:download-cloud-line', keepAlive: false }
}, {
  path: '/management', name: 'Management', component: '/index/index', redirect: '/management/accounts',
  meta: { title: '系统管理', icon: 'ri:settings-3-line' },
  children: ['accounts', 'roles', 'navigation', 'dashboard'].map((section, index) => ({
    path: section, name: 'Management' + section, component: '/management/index',
    meta: { title: ['人员账号', '角色权限', '导航配置', '工作台配置'][index], keepAlive: false }
  }))
}, {
  path: '/audit', name: 'Audit', component: '/audit/index',
  meta: { title: '审计日志', icon: 'ri:history-line', keepAlive: false }
}, {
  path: '/trash', name: 'Trash', component: '/trash/index',
  meta: { title: '回收站', icon: 'ri:delete-bin-line', keepAlive: false }
}]
