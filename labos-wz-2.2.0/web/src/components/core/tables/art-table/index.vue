<!-- 表格组件 -->
<!-- 支持：el-table 全部属性、事件、插槽，同官方文档写法 -->
<!-- 扩展功能：分页组件、渲染自定义列、loading、表格全局边框、斑马纹、表格尺寸、表头背景配置 -->
<!-- 获取 ref：默认暴露了 elTableRef 外部通过 ref.value.elTableRef 可以调用 el-table 方法 -->
<template>
  <div class="art-table" :class="{ 'is-empty': isEmpty, 'has-column-tools': Boolean(columnSettingsKey && columnOptions.length), 'is-compact-cards': compactCards }" :style="containerHeight">
    <div v-if="columnSettingsKey && columnOptions.length" ref="columnToolsRef" class="art-column-tools">
      <ElPopover
        title="显示列"
        role="dialog"
        trigger="click"
        placement="bottom-end"
        :width="220"
        :append-to="columnPopoverTarget"
        @after-enter="focusColumnOptions"
      >
        <template #reference>
          <ElButton
            size="small"
            :circle="!compactCards"
            :text="!compactCards"
            :icon="Operation"
            title="显示列"
            aria-label="显示列"
            class="art-column-btn"
          ><template v-if="compactCards">显示字段</template></ElButton>
        </template>
        <div ref="columnOptionsRef">
          <div class="art-column-options">
            <ElCheckbox
              v-for="column in columnOptions"
              :key="columnKey(column)"
              :model-value="isColumnShown(column)"
              :disabled="isColumnLocked(column)"
              @update:model-value="setColumnShown(column, $event === true)"
            >{{ column.label || '选择' }}</ElCheckbox>
          </div>
          <div class="art-column-reset">
            <ElButton link type="primary" @click="columnPreferences = {}">恢复默认</ElButton>
          </div>
        </div>
      </ElPopover>
    </div>
    <ElTable ref="elTableRef" v-loading="!!loading" v-bind="mergedTableProps" @header-dragend="handleHeaderDragend">
      <template v-for="col in cleanedColumns" :key="col.key">
        <!-- 渲染全局序号列 -->
        <ElTableColumn v-if="col.raw.type === 'globalIndex'" v-bind="col.props">
          <template #default="{ $index }">
            <span>{{ getGlobalIndex($index) }}</span>
          </template>
        </ElTableColumn>

        <!-- 渲染展开行 -->
        <ElTableColumn v-else-if="col.raw.type === 'expand'" v-bind="col.props">
          <template #default="{ row }">
            <component :is="col.raw.formatter ? col.raw.formatter(row) : null" />
          </template>
        </ElTableColumn>

        <!-- 渲染普通列 -->
        <ElTableColumn v-else v-bind="col.props">
          <template v-if="col.raw.useHeaderSlot && col.raw.prop" #header="headerScope">
            <slot
              :name="col.raw.headerSlotName || `${col.raw.prop}-header`"
              v-bind="{ ...headerScope, prop: col.raw.prop, label: col.raw.label }"
            >
              {{ col.raw.label }}
            </slot>
          </template>
          <template v-if="col.raw.useSlot && col.raw.prop" #default="slotScope">
            <slot
              v-if="shouldRenderSlotScope(slotScope)"
              :name="col.raw.slotName || col.raw.prop"
              v-bind="{
                ...slotScope,
                prop: col.raw.prop,
                value: col.raw.prop ? slotScope.row[col.raw.prop] : undefined
              }"
            />
          </template>
        </ElTableColumn>
      </template>

      <template v-if="$slots.default" #default><slot /></template>

      <template #empty>
        <div v-if="loading"></div>
        <div v-else-if="emptyHeight === 'auto'" class="art-empty-compact">
          <span>{{ emptyText }}</span>
        </div>
        <ElEmpty v-else :description="emptyText" :image-size="88" />
      </template>
    </ElTable>

    <div
      class="pagination custom-pagination"
      v-if="showPagination"
      :class="mergedPaginationOptions?.align"
      ref="paginationRef"
    >
      <ElPagination
        v-bind="mergedPaginationOptions"
        :total="pagination?.total"
        :disabled="loading"
        :page-size="pagination?.size"
        :current-page="pagination?.current"
        @size-change="handleSizeChange"
        @current-change="handleCurrentChange"
      />
    </div>
  </div>
</template>

<script lang="ts">
  import { useWindowSize as useSharedWinSize } from '@vueuse/core'
  const sharedWindowSize = useSharedWinSize()
</script>
<script setup lang="ts">
  import { ref, computed, nextTick, onBeforeUnmount, watchEffect, getCurrentInstance, useAttrs } from 'vue'
  import type { ElTable, TableProps } from 'element-plus'
  import { Operation } from '@element-plus/icons-vue'
  import { storeToRefs } from 'pinia'
  import type { ColumnOption } from '@/types'
  import { useTableStore } from '@/store/modules/table'
  import { useUserStore } from '@/store/modules/user'
  import { useCommon } from '@/hooks/core/useCommon'
  import { getColumnKey, getColumnVisibility } from '@/hooks/core/useTableColumns'
  import { useTableHeight } from '@/hooks/core/useTableHeight'
  import { useLocalStorage, useMutationObserver, useResizeObserver } from '@vueuse/core'

  defineOptions({ name: 'ArtTable' })

  const { width } = sharedWindowSize
  const elTableRef = ref<InstanceType<typeof ElTable> | null>(null)
  const paginationRef = ref<HTMLElement>()
  const tableHeaderRef = ref<HTMLElement>()
  const tableStore = useTableStore()
  const { isBorder, isZebra, tableSize, isFullScreen, isHeaderBackground } = storeToRefs(tableStore)

  /** 分页配置接口 */
  interface PaginationConfig {
    /** 当前页码 */
    current: number
    /** 每页显示条目个数 */
    size: number
    /** 总条目数 */
    total: number
  }

  /** 分页器配置选项接口 */
  interface PaginationOptions {
    /** 每页显示个数选择器的选项列表 */
    pageSizes?: number[]
    /** 分页器的对齐方式 */
    align?: 'left' | 'center' | 'right'
    /** 分页器的布局 */
    layout?: string
    /** 是否显示分页器背景 */
    background?: boolean
    /** 只有一页时是否隐藏分页器 */
    hideOnSinglePage?: boolean
    /** 分页器的大小 */
    size?: 'small' | 'default' | 'large'
    /** 分页器的页码数量 */
    pagerCount?: number
  }

  /** ArtTable 组件的 Props 接口 */
  interface ArtTableProps extends TableProps<Record<string, any>> {
    /** 加载状态 */
    loading?: boolean
    /** 列渲染配置 */
    columns?: ColumnOption[]
    columnSettingsKey?: string
    /** 分页状态 */
    pagination?: PaginationConfig
    /** 分页配置 */
    paginationOptions?: PaginationOptions
    /** 空数据表格高度 */
    emptyHeight?: string
    /** 空数据时显示的文本 */
    emptyText?: string
    /** 是否开启 ArtTableHeader，解决表格高度自适应问题 */
    showTableHeader?: boolean
  }

  const props = withDefaults(defineProps<ArtTableProps>(), {
    columns: () => [],
    fit: true,
    showHeader: true,
    stripe: undefined,
    border: undefined,
    size: undefined,
    emptyHeight: '100%',
    emptyText: '暂无数据',
    showTableHeader: true
  })
  const instance = getCurrentInstance()
  const attrs = useAttrs()
  const userStore = useUserStore()
  const columnPreferenceKey = computed(() =>
    `labos:table-columns:${userStore.info.userId ?? 'guest'}:${props.columnSettingsKey ?? ''}`
  )
  const columnPreferences = useLocalStorage<Record<string, boolean>>(columnPreferenceKey, {}, {
    writeDefaults: false,
    flush: 'sync'
  })
  const columnToolsRef = ref<HTMLElement>()
  const columnOptionsRef = ref<HTMLElement>()
  const columnPopoverTarget = computed(() => columnToolsRef.value?.closest<HTMLElement>('.el-dialog') ?? 'body')
  const tableElement = computed(() => elTableRef.value?.$el as HTMLElement | undefined)
  const compactCards = ref(false)
  const updateCompactCards = () => {
    compactCards.value = tableElement.value?.classList.contains('el-table--scrollable-x') ?? false
  }
  useMutationObserver(tableElement, updateCompactCards, { attributes: true, attributeFilter: ['class'] })

  const isActionColumn = (column: ColumnOption) => column.prop === 'actions'
  const isDataColumn = (column: ColumnOption) => !column.type && !isActionColumn(column)
  const isRequiredColumn = (column: ColumnOption) =>
    column.disabled || isActionColumn(column) || column.type === 'selection' || column.type === 'expand'
  const columnKey = (column: ColumnOption) => getColumnKey(column) || column.type || ''
  const columnPreference = (column: ColumnOption) => columnPreferences.value?.[columnKey(column)]
  const isVisibleColumn = (column: ColumnOption) => {
    const preferred = columnPreference(column)
    return !isRequiredColumn(column) && typeof preferred === 'boolean' ? preferred : getColumnVisibility(column)
  }
  const renderedColumns = computed(() => {
    if (!props.columnSettingsKey) return props.columns
    const dataColumns = props.columns.filter(isDataColumn)
    const fallback = dataColumns.some(isVisibleColumn) ? undefined : dataColumns.find(getColumnVisibility) ?? dataColumns[0]
    return props.columns.filter(column => column === fallback || isVisibleColumn(column))
  })
  const columnOptions = computed(() => props.columns.filter(column => column.label || column.type === 'selection'))
  const isCompactHidden = (column: ColumnOption) => column.compactHidden && columnPreference(column) !== true
  const isColumnShown = (column: ColumnOption) =>
    renderedColumns.value.includes(column) && !(compactCards.value && isCompactHidden(column))
  const shownDataCount = computed(() => renderedColumns.value.filter(column => isDataColumn(column) && isColumnShown(column)).length)
  const isColumnLocked = (column: ColumnOption) =>
    isRequiredColumn(column) || (isDataColumn(column) && isColumnShown(column) && shownDataCount.value <= 1)

  const setColumnShown = (column: ColumnOption, visible: boolean) => {
    if (isColumnLocked(column)) return
    columnPreferences.value = { ...columnPreferences.value, [columnKey(column)]: visible }
  }

  const focusColumnOptions = () => {
    updateCompactCards()
    nextTick(() => columnOptionsRef.value?.querySelector<HTMLElement>('input:not(:disabled), button')?.focus({ preventScroll: true }))
  }

  const LAYOUT = {
    MOBILE: 'prev, pager, next, sizes, jumper, total',
    IPAD: 'prev, pager, next, jumper, total',
    DESKTOP: 'total, prev, pager, next, sizes, jumper'
  }

  const layout = computed(() => {
    if (width.value < 768) {
      return LAYOUT.MOBILE
    } else if (width.value < 1024) {
      return LAYOUT.IPAD
    } else {
      return LAYOUT.DESKTOP
    }
  })

  // 默认分页常量
  const DEFAULT_PAGINATION_OPTIONS: PaginationOptions = {
    pageSizes: [10, 20, 30, 50, 100],
    align: 'center',
    background: true,
    layout: layout.value,
    hideOnSinglePage: false,
    size: 'default',
    pagerCount: width.value > 1200 ? 7 : 5
  }

  // 合并分页配置
  const mergedPaginationOptions = computed(() => ({
    ...DEFAULT_PAGINATION_OPTIONS,
    layout: layout.value,
    ...props.paginationOptions
  }))

  // 边框 (优先级：props > store)
  const border = computed(() => props.border ?? isBorder.value)
  // 斑马纹
  const stripe = computed(() => props.stripe ?? isZebra.value)
  // 表格尺寸
  const size = computed(() => props.size ?? tableSize.value)
  // 数据是否为空
  const isEmpty = computed(() => props.data?.length === 0)

  const paginationHeight = ref(0)
  const tableHeaderHeight = ref(0)

  // 使用 useResizeObserver 监听分页器高度变化
  useResizeObserver(paginationRef, (entries) => {
    const entry = entries[0]
    if (entry) {
      // 使用 requestAnimationFrame 避免 ResizeObserver loop 警告
      requestAnimationFrame(() => {
        paginationHeight.value = entry.contentRect.height
      })
    }
  })

  // 使用 useResizeObserver 监听表格头部高度变化
  useResizeObserver(tableHeaderRef, (entries) => {
    const entry = entries[0]
    if (entry) {
      // 使用 requestAnimationFrame 避免 ResizeObserver loop 警告
      requestAnimationFrame(() => {
        tableHeaderHeight.value = entry.contentRect.height
      })
    }
  })

  // 分页器与表格之间的间距常量（计算属性，响应 showTableHeader 变化）
  const PAGINATION_SPACING = computed(() => (props.showTableHeader ? 6 : 15))

  // 使用表格高度计算 Hook
  const { containerHeight } = useTableHeight({
    showTableHeader: computed(() => props.showTableHeader),
    paginationHeight,
    tableHeaderHeight,
    paginationSpacing: PAGINATION_SPACING
  })

  // 表格高度逻辑
  const height = computed(() => {
    // 全屏模式下占满全屏
    if (isFullScreen.value) return '100%'
    // 空数据且非加载状态时固定高度
    if (isEmpty.value && !props.loading) return props.emptyHeight
    // 使用传入的高度
    if (props.height) return props.height
    // 默认占满容器高度
    return undefined
  })

  // 表头背景颜色样式
  const headerCellStyle = computed(() => ({
    background: isHeaderBackground.value
      ? 'var(--el-fill-color-lighter)'
      : 'var(--default-box-color)',
    ...(props.headerCellStyle || {}) // 合并用户传入的样式
  }))

  // 只有显式传入时才覆盖 ElTable 的原生默认值，避免继承的 Boolean props 把官方默认值冲掉。
  const hasExplicitTableProp = (propName: string): boolean => {
    const rawProps = (instance?.vnode.props || {}) as Record<string, unknown>
    const kebabName = propName.replace(/[A-Z]/g, (match) => `-${match.toLowerCase()}`)
    return propName in rawProps || kebabName in rawProps
  }

  const mergedTableProps = computed(() => ({
    ...attrs,
    ...props,
    columnSettingsKey: undefined,
    height: height.value,
    stripe: stripe.value,
    border: border.value,
    size: size.value,
    headerCellStyle: headerCellStyle.value,
    // Element Plus 默认值为 true，未显式传入时不应被 ArtTable 覆盖成 false。
    selectOnIndeterminate: hasExplicitTableProp('selectOnIndeterminate')
      ? props.selectOnIndeterminate
      : undefined
  }))

  // 是否显示分页器
  const showPagination = computed(() => props.pagination &&
    (props.pagination.current > 1 || props.pagination.total > props.pagination.size))

  // Element Plus 在部分场景会先用 $index = -1 进行预渲染。
  // 这对普通展示无影响，但会让 ElForm 错误注册出 lineList.-1.xxx 这类字段。
  const shouldRenderSlotScope = (slotScope: { $index?: number }) => {
    return slotScope.$index === undefined || slotScope.$index >= 0
  }

  // 清理列属性并随 renderedColumns 缓存，避免每次渲染重建对象
  const cleanedColumns = computed(() =>
    renderedColumns.value.map((col) => {
      const columnProps = { ...col }
      if (props.columnSettingsKey && isCompactHidden(col)) {
        columnProps.className = [col.className, 'art-column-compact-hidden'].filter(Boolean).join(' ')
      }
      delete columnProps.compactHidden
      delete columnProps.disabled
      delete columnProps.visible
      delete columnProps.checked
      delete columnProps.useHeaderSlot
      delete columnProps.headerSlotName
      delete columnProps.useSlot
      delete columnProps.slotName
      return { key: columnKey(col), raw: col, props: columnProps }
    })
  )

  // 分页大小变化
  const handleSizeChange = (val: number) => {
    emit('pagination:size-change', val)
  }

  // 分页当前页变化
  const handleCurrentChange = (val: number) => {
    emit('pagination:current-change', val)
    scrollToTop() // 页码改变后滚动到表格顶部
  }

  const { scrollToTop: scrollPageToTop } = useCommon()

  // 滚动表格内容到顶部，并可以联动页面滚动到顶部
  const scrollToTop = () => {
    nextTick(() => {
      elTableRef.value?.setScrollTop(0) // 滚动 ElTable 内部滚动条到顶部
      scrollPageToTop() // 调用公共 composable 滚动页面到顶部
    })
  }

  // 全局序号
  const getGlobalIndex = (index: number) => {
    if (!props.pagination) return index + 1
    const { current, size } = props.pagination
    return (current - 1) * size + index + 1
  }

  const emit = defineEmits<{
    (e: 'pagination:size-change', val: number): void
    (e: 'pagination:current-change', val: number): void
  }>()

  // 查找并绑定表格头部元素 - 使用 VueUse 优化
  const findTableHeader = () => {
    if (!props.showTableHeader) {
      tableHeaderRef.value = undefined
      return
    }

    const tableHeader = document.getElementById('art-table-header')
    if (tableHeader) {
      tableHeaderRef.value = tableHeader
    } else {
      // 如果找不到表格头部，设置为 undefined，useElementSize 会返回 0
      tableHeaderRef.value = undefined
    }
  }

  let labelRaf = 0
  const applyLabelsNow = () => {
    labelRaf = 0
    const root = elTableRef.value?.$el as HTMLElement | undefined
    if (!root) return
    const labels = [...root.querySelectorAll('thead th:not(.gutter)')].map(node => node.textContent?.trim() || '')
    root.querySelectorAll('tbody tr').forEach(row => {
      const cells = [...row.children]
      if (cells.length !== labels.length || cells.some(cell => Number(cell.getAttribute('colspan') || 1) > 1)) return
      cells.forEach((cell, index) => {
        if (cell.getAttribute('data-label') !== labels[index]) cell.setAttribute('data-label', labels[index])
      })
    })
  }
  const labelRenderedRows = () => {
    if (labelRaf) return
    labelRaf = requestAnimationFrame(applyLabelsNow)
  }
  onBeforeUnmount(() => {
    if (labelRaf) { cancelAnimationFrame(labelRaf); labelRaf = 0 }
  })

  // Element Plus can render initial rows after this wrapper has finished mounting.
  const tableBodyElement = computed(() => {
    const root = elTableRef.value?.$el as HTMLElement | undefined
    return root?.querySelector('tbody') || tableElement.value
  })
  useMutationObserver(tableBodyElement, labelRenderedRows, { childList: true, subtree: true })

  watchEffect(
    () => {
      // 访问响应式数据以建立依赖追踪
      void props.data?.length // 追踪数据变化
      void props.data
      void renderedColumns.value.map(column => column.label)
      void width.value
      nextTick(labelRenderedRows)
      const shouldShow = props.showTableHeader

      // 只有在需要显示表格头部时才查找
      if (shouldShow) {
        nextTick(() => {
          findTableHeader()
        })
      } else {
        // 不显示时清空引用
        tableHeaderRef.value = undefined
      }
    },
    { flush: 'post' }
  )

  const handleHeaderDragend = (_newWidth: number, _oldWidth: number, column: any) => {
    nextTick(() => {
      const table = elTableRef.value as any
      const el = table?.$el as HTMLElement | undefined
      const cols = table?.store?.states?.columns?.value as any[] | undefined
      if (!el || !cols?.length) return
      const containerWidth = el.clientWidth
      if (!containerWidth) return
      const totalWidth = cols.reduce(
        (sum, c) => sum + (Number(c.realWidth || c.width || c.minWidth) || 0),
        0
      )
      if (totalWidth < containerWidth) {
        const diff = containerWidth - totalWidth
        const target =
          cols.find((c) => c !== column && !c.width && c.minWidth) ||
          cols.find((c) => c !== column && c.property !== 'actions') ||
          cols.find((c) => c !== column) ||
          column
        if (target) {
          const base = Number(target.realWidth || target.width || target.minWidth) || 80
          target.width = base + diff
          table.doLayout?.()
        }
      }
    })
  }

  defineExpose({
    scrollToTop,
    elTableRef
  })
</script>

<style lang="scss" scoped>
  @use './style';
</style>
