import { routeModules } from '@/router/modules'
import { useUserStore } from '@/store/modules/user'
import { canOpenModule, recordModules, pathModule } from './native-navigation'

export async function fetchGetMenuList() {
  const permissions = useUserStore().info.buttons || []
  return routeModules.filter(route => route.name === 'BusinessRecords'
    ? recordModules.some(module => canOpenModule(module, permissions))
    : canOpenModule(pathModule(route.path), permissions))
}
