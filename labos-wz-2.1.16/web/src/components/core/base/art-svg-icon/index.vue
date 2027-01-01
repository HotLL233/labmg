<template>
  <Icon v-if="icon" :icon="icon" v-bind="$attrs" class="art-svg-icon" />
</template>
<script setup lang="ts">
import { Icon, addCollection } from '@iconify/vue'
import remixIcons from '@/assets/ri-icons.json'
// Bundle the Remix icons used by this application: no network is needed at runtime.
addCollection(remixIcons)
defineOptions({ name: 'ArtSvgIcon', inheritAttrs: false })
defineProps<{ icon?: string }>()
</script>
