<template>
  <InspectorBlock :title="t('inspect.direction')">
    <UiSwitch :model-value="!!group.spin" :disabled="many" @update:model-value="$emit('spin', $event)">{{ t('holo.positionSpin') }}</UiSwitch>
    <UiSlider v-if="turns" :model-value="group.phiDeg" :label="t('holo.phi')" :min="0" :max="359" :step="1" :format="(v) => `${Math.round(v)}°`" :disabled="many" @pointerdown="$emit('edit')" @update:model-value="$emit('turn', $event)" />
  </InspectorBlock>
</template>

<script setup lang="ts">
// How the disc is turned for a view group.
import type { HoloPosition } from '../holo/scene'
import { t } from '../i18n'
import InspectorBlock from './InspectorBlock.vue'
import UiSlider from './UiSlider.vue'
import UiSwitch from './UiSwitch.vue'

defineProps<{
  group: HoloPosition
  /** Several groups are picked: each keeps its own direction. */
  many: boolean
  /** The turn means something: there is another group to turn from, and this one has a direction. */
  turns: boolean
}>()
defineEmits<{ spin: [on: boolean]; turn: [deg: number]; edit: [] }>()
</script>
