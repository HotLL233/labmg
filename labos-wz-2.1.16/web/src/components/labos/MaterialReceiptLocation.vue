<template>
  <div class="receipt-location">
    <ElSelect v-if="editable" :model-value="location" :disabled="disabled" :aria-label="`${name}存放位置`" filterable allow-create default-first-option clearable placeholder="选择或输入库位" @change="$emit('location', $event)">
      <ElOption v-for="place in places" :key="place" :value="place" :label="place" />
    </ElSelect>
    <span v-else class="labos-secondary">{{ location || '尚未读取库位' }}</span>
  </div>
</template>

<script setup lang="ts">
defineProps<{ name: string; warehouse: string; location: string; warehouses: { code: string; name: string }[]; places: string[]; disabled: boolean; editable: boolean }>()
defineEmits<{ warehouse: [value: string]; location: [value: string] }>()
</script>

<style scoped>
.receipt-location { display: grid; gap: 6px; }
</style>
