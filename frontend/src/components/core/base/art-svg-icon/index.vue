<template>
  <ElIcon v-bind="$attrs"><component :is="selectedIcon" /></ElIcon>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { ElIcon } from 'element-plus'
import {
  Menu, Box, Collection, ArrowDown, ArrowRight, Refresh, Fold, Expand,
  Search, Close, Document, Setting, List, CircleCheck, TakeawayBox
} from '@element-plus/icons-vue'

defineOptions({ name: 'ArtSvgIcon', inheritAttrs: false })
const props = defineProps<{ icon?: string }>()
const icons: Record<string, typeof Box> = {
  'ri:archive-line': Box, 'ri:stack-line': Box, 'ri:book-2-line': Collection,
  'ri:file-list-3-line': List, 'ri:checkbox-circle-line': CircleCheck, 'ri:hand-coin-line': TakeawayBox,
  'ri:arrow-down-s-line': ArrowDown, 'ri:arrow-right-s-line': ArrowRight,
  'ri:menu-2-fill': Menu, 'ri:menu-line': Menu,
  'ri:refresh-line': Refresh, 'ri:search-line': Search,
  'ri:close-line': Close, 'ri:settings-line': Setting,
  'ri:arrow-left-wide-fill': Fold, 'ri:arrow-right-wide-fill': Expand,
  'ri:arrow-left-right-fill': Expand
}
const selectedIcon = computed(() => icons[props.icon || ''] || Document)
</script>
