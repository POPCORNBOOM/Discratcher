<template>
  <div class="burn">
    <!-- Why it cannot be burned, right where the button is that will not press. -->
    <div v-if="reason" class="notice warn">
      <UiIcon :path="mdiAlertOutline" />
      <div class="grow">{{ reason }}</div>
    </div>
    <div class="actions" data-tutorial="holo.burn">
      <UiButton variant="solid" size="lg" :icon="mdiFire" :disabled="!ready" @click="$emit('burn')">{{ t('holo.burn') }}</UiButton>
      <UiButton variant="ghost" size="lg" :disabled="!ready" @click="$emit('export')">{{ t('carve.export') }}</UiButton>
    </div>
  </div>
</template>

<script setup lang="ts">
// What the design is for, at the foot of its panel, clear of everything that edits it.
import { mdiAlertOutline, mdiFire } from '@mdi/js'
import { t } from '../i18n'
import UiButton from './UiButton.vue'
import UiIcon from './UiIcon.vue'

defineProps<{ ready: boolean; reason: string }>()
defineEmits<{ burn: []; export: [] }>()
</script>

<style scoped>
.burn { flex: none; margin-top: auto; display: flex; flex-direction: column; gap: var(--oc-space-xs); padding: var(--oc-space-xs); border-radius: var(--oc-radius-surface); background: var(--oc-bg-glass); box-shadow: var(--oc-glass-edge); backdrop-filter: blur(var(--oc-glass-blur)); }
.actions { display: flex; gap: var(--oc-space-sm); }
</style>
