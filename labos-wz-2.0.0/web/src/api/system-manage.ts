import { routeModules } from '@/router/modules'
import { staticRoutes } from '@/router/routes/staticRoutes'
import type { AppRouteRecord } from '@/types/router'
import { useUserStore } from '@/store/modules/user'
import { canOpenModule, inventoryViewerOnly, recordModules, pathModule } from './native-navigation'

export async function fetchGetMenuList() {
  const permissions = useUserStore().info.buttons || []
  const viewerOnly = inventoryViewerOnly(permissions)
  const allowed = routeModules.filter(route => route.name === 'BusinessRecords'
    ? recordModules.some(module => canOpenModule(module, permissions))
    : canOpenModule(pathModule(route.path), permissions))
    .map(route => route.name === 'Materials' && viewerOnly && route.children
      ? { ...route, children: route.children.filter(child => ['inventory-reagent', 'inventory-consumable', 'inventory-office'].includes(child.path)) }
      : route)
  // Art requires a nonempty route list; a valid account with no business grants may only land on the existing denial page.
  return allowed.length ? allowed : staticRoutes.filter(route => route.name === 'Exception403') as AppRouteRecord[]
}
