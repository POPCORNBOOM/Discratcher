<template>
  <div class="field">
    <span class="small muted">{{ t('holo.motionPreset') }}</span>
    <UiSelect :model-value="preset" :label="t('holo.motionPreset')" :options="options" @update:model-value="$emit('preset', $event as MotionPresetId)" />
  </div>
  <div v-if="vars.length || custom" class="field">
    <div class="title row">
      <span class="grow small muted">{{ t('holo.motionVars') }}</span>
      <a v-if="custom" class="action-link" role="button" tabindex="0" @click="$emit('addVar')" @keydown.enter="$emit('addVar')">{{ t('holo.motionAddVar') }}</a>
    </div>
    <div v-for="(mv, i) in vars" :key="i" class="var-row">
      <input v-if="custom" type="text" class="num-input mono" spellcheck="false" autocomplete="off" :value="mv.name" :aria-label="t('holo.motionVarName')" @change="$emit('renameVar', i, $event)" />
      <span v-else class="var-name mono small">{{ mv.name }}</span>
      <input type="number" class="num-input mono" step="any" :value="mv.value" :aria-label="mv.name" @focus="$emit('edit')" @change="setVar(i, $event)" />
      <UiButton v-if="custom" icon-only variant="ghost" :icon="mdiTrashCanOutline" :aria-label="t('holo.delete')" :data-tooltip="t('holo.delete')" @click="$emit('removeVar', i)" />
    </div>
  </div>
</template>

<script setup lang="ts">
// What a model or a relief does as the disc tilts, and the numbers of it.
import { mdiTrashCanOutline } from '@mdi/js'
import { computed } from 'vue'
import type { MotionPresetId, MotionVar } from '../holo/motion'
import { t } from '../i18n'
import UiButton from './UiButton.vue'
import UiSelect, { type UiSelectOption } from './UiSelect.vue'

const props = defineProps<{
  preset: string
  /** The motions it can have. */
  presets: readonly MotionPresetId[]
  vars: MotionVar[]
  /** Its variables are the user's own: named, added and taken away. */
  custom?: boolean
}>()
const emit = defineEmits<{
  /** A number is taken hold of. */
  edit: []
  preset: [MotionPresetId]
  value: [i: number, value: number]
  addVar: []
  renameVar: [i: number, e: Event]
  removeVar: [i: number]
}>()

const PRESET_NAMES: Record<MotionPresetId, string> = {
  none: 'holo.motionNone',
  spinY: 'holo.motionSpinY',
  tiltX: 'holo.motionTiltX',
  slideX: 'holo.motionSlideX',
  grow: 'holo.motionGrow',
  custom: 'holo.motionCustom',
}
const options = computed<UiSelectOption[]>(() => props.presets.map((id) => ({ value: id, label: t(PRESET_NAMES[id]) })))

function setVar(i: number, e: Event) {
  const value = Number((e.target as HTMLInputElement).value)
  if (Number.isFinite(value)) emit('value', i, value)
}
</script>

<style scoped src="./numInput.css"></style>
<style scoped>
.var-row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; align-items: center; gap: var(--oc-space-2xs); }
.var-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--oc-fg-muted); }
</style>
