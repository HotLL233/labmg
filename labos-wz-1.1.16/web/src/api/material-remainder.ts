import { scaledDecimal } from './material-workbench'

export const remainderPackage = (tracking: unknown, unit: unknown) =>
  tracking === 'quantity' && ['瓶','袋','包','罐','桶','盒','支','管','套','件'].includes(String(unit))

// Only infer an unambiguous single-package specification, never a kit, range or concentration.
export function remainderPreset(spec: unknown) {
  const match = /^(\d+(?:\.\d{1,3})?)\s*(ml|l|mg|g|kg|毫升|升|毫克|克|千克|公斤)(?:\s*[/／]\s*[瓶袋包罐桶盒支管套件])?$/i.exec(String(spec || '').trim())
  if (!match) return { measureUnit: '', packageCapacity: '' }
  const aliases: Record<string, string> = { 毫升: 'ml', 升: 'l', 毫克: 'mg', 克: 'g', 千克: 'kg', 公斤: 'kg' }
  const unit = aliases[match[2]] || match[2].toLowerCase()
  const value = Number(match[1]) * (unit === 'l' || unit === 'kg' ? 1000 : unit === 'mg' ? 0.001 : 1)
  if (!Number.isFinite(value) || value <= 0 || value > Number.MAX_SAFE_INTEGER / 1000 || (unit === 'mg' && !/^\d+(?:\.0+)?$/.test(match[1]))) return { measureUnit: '', packageCapacity: '' }
  return { measureUnit: unit.endsWith('l') ? 'mL' : 'g', packageCapacity: value.toFixed(3).replace(/\.?0+$/, '') }
}

export function remainderBody(data: Record<string, any>) {
  const capacity = String(data.packageCapacity ?? '').trim(), measured = String(data.measuredRemainder ?? '').trim()
  if (scaledDecimal(measured, 3, '实测余量') > scaledDecimal(capacity, 3, '单包装净含量')) throw Error('实测余量不能超过单包装净含量。')
  if (!data.bottleOpenedOn) throw Error('请填写开封日期。')
  return { bottleOpenedOn: data.bottleOpenedOn, measureUnit: data.measureUnit, packageCapacity: capacity, measuredRemainder: measured }
}
