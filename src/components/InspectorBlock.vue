<template>
  <section class="block">
    <div v-if="title || $slots.actions" class="head">
      <span class="grow title">{{ title }}</span>
      <slot name="actions" />
    </div>
    <slot />
  </section>
</template>

<script setup lang="ts">
// Settings that belong together, in the inspector: close to each other, well clear of the next block.
defineProps<{ title?: string }>()
</script>

<style scoped>
/* The distances say what goes with what: 10 within a block, 28 between blocks (`DesignInspector`). */
.block { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
.head { display: flex; align-items: center; gap: var(--oc-space-sm); min-height: 20px; }
/* Headings stand out from the names of the settings under them, in the shared parts too. */
.block :deep(.title) { color: var(--oc-fg-strong); font-weight: 600; }
</style>
