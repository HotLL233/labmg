<template>
  <ElDropdown trigger="click" popper-class="labos-row-menu" placement="bottom-end" :disabled="disabled">
    <ElButton link class="labos-row-menu-trigger" :icon="MoreFilled" aria-label="更多操作" title="更多操作" :disabled="disabled" />
    <template #dropdown><ElDropdownMenu><slot /></ElDropdownMenu></template>
  </ElDropdown>
</template>

<script setup lang="ts">
import { MoreFilled } from '@element-plus/icons-vue'
defineProps<{ disabled?: boolean }>()
</script>
