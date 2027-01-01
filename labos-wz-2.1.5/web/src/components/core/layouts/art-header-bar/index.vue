<!-- Art Design Pro header structure, with LabOS-specific session controls supplied by slots. -->
<template>
  <div class="art-header-bar w-full bg-[var(--default-bg-color)]">
    <div class="art-header-row relative box-border flex-b h-15 leading-15 select-none">
      <div class="flex-c flex-1 min-w-0 leading-15"><slot name="leading" /></div>
      <div class="flex-c gap-2.5"><slot name="session" /></div>
    </div>
    <ArtWorkTab />
  </div>
</template>
<script setup lang="ts">
import ArtWorkTab from '@/components/core/layouts/art-work-tab/index.vue'
defineOptions({ name: 'ArtHeaderBar' })
</script>
