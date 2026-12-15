export interface GlobalComponentConfig {
  name: string
  key: string
  component: any
  enabled?: boolean
}

export const globalComponentsConfig: GlobalComponentConfig[] = []
export const getEnabledGlobalComponents = () =>
  globalComponentsConfig.filter(component => component.enabled !== false)
export const getGlobalComponentByKey = (key: string) =>
  globalComponentsConfig.find(component => component.key === key)
