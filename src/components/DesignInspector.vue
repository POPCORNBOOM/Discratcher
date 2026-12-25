<template>
  <div class="inspector">
    <!-- What is being set: the group, then the thing in it. -->
    <nav class="path" :aria-label="t('inspect.label')">
      <template v-if="holder">
        <button type="button" class="up" @click="$emit('up')">{{ holder }}</button>
        <UiIcon :path="mdiChevronRight" :size="14" class="muted" />
      </template>
      <span class="grow ellipsis here" :data-tooltip="title" data-tooltip-overflow aria-current="true">{{ title }}</span>
    </nav>
    <div ref="body" class="body"><slot /></div>
  </div>
</template>

<script setup lang="ts">
// The settings of what is selected, and nothing else.
import { mdiChevronRight } from '@mdi/js'
import { ref, watch } from 'vue'
import { t } from '../i18n'
import UiIcon from './UiIcon.vue'

const props = defineProps<{
  /** What is selected, in words. */
  title: string
  /** The group holding it; empty for a group or the design itself. */
  holder: string
  /** Changes with the selection: another thing's settings start from the top. */
  of: string
}>()
defineEmits<{ up: [] }>()
const body = ref<HTMLElement | null>(null)
watch(() => props.of, () => body.value?.scrollTo(0, 0), { flush: 'post' })
</script>

<style scoped>
.inspector { flex: 0 1 auto; min-height: 0; display: flex; flex-direction: column; border: 1px solid var(--oc-border-muted); border-radius: var(--oc-radius-surface); background: var(--oc-bg-glass); box-shadow: var(--oc-glass-edge); backdrop-filter: blur(var(--oc-glass-blur)); overflow: hidden; }
/* The one line here: the settings scroll away under it. */
.path { flex: none; display: flex; align-items: center; gap: 2px; height: var(--oc-size-lg); padding: 0 var(--oc-space-md); border-bottom: 1px solid var(--oc-border-muted); }
.up { flex: none; height: var(--oc-size-sm); margin-left: calc(-1 * var(--oc-space-2xs)); padding: 0 var(--oc-space-2xs); border: 0; border-radius: 4px; background: transparent; color: var(--oc-fg-muted); }
.up:hover { background: var(--oc-bg-hover); color: var(--oc-fg-default); }
.here { font-weight: 600; }
.body { min-height: 0; display: flex; flex-direction: column; gap: 28px; overflow-y: auto; overscroll-behavior: contain; padding: var(--oc-space-md) var(--oc-space-md) var(--oc-space-lg); }
.body > :slotted(*) { flex: none; }
</style>
