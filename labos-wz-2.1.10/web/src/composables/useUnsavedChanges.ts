import { onBeforeUnmount, toValue, type MaybeRefOrGetter } from 'vue'

interface ChangeGuard {
  dirty: MaybeRefOrGetter<boolean>
  busy: MaybeRefOrGetter<boolean>
  uncertain: MaybeRefOrGetter<boolean>
  onBlocked?: (message: string) => void
}

const guards = new Set<ChangeGuard>()

export function hasUnsavedChanges(): boolean {
  return [...guards].some(guard => toValue(guard.dirty) || toValue(guard.busy) || toValue(guard.uncertain))
}

export function confirmLeave(): boolean {
  for (const guard of guards) {
    if (toValue(guard.busy) || toValue(guard.uncertain)) {
      guard.onBlocked?.(toValue(guard.uncertain)
        ? '本次操作结果待确认，请保留当前输入，先核对最新记录，不要重复提交。'
        : '正在保存，请等待本次操作完成。')
      return false
    }
  }
  return ![...guards].some(guard => toValue(guard.dirty)) || window.confirm('当前输入尚未保存，确定放弃并离开吗？')
}

export function useUnsavedChanges(guard: ChangeGuard) {
  guards.add(guard)
  onBeforeUnmount(() => guards.delete(guard))
  return { canLeave: confirmLeave }
}

export function releaseAfterConfirmedLogout() {
  guards.clear()
}
