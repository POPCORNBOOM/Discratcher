<template>
  <UiSlider
    :model-value="tiltOrDefault(tiltDeg)"
    :label="t('holo.tiltRange')"
    :min="1"
    :max="MAX_TRANSFORM_TILT_DEG"
    :step="0.5"
    :format="(x) => t('holo.tiltRangeWords', { n: x })"
    :ends="[t('holo.tiltLow'), t('holo.tiltHigh')]"
    @update:model-value="(v) => $emit('change', Math.round(v * 2) / 2)"
  />
</template>

<script setup lang="ts">
// How far the disc tilts either way for what moves with it: a transform model, a tilt animation.
import { MAX_TRANSFORM_TILT_DEG, tiltOrDefault } from '../holo/constants'
import { t } from '../i18n'
import UiSlider from './UiSlider.vue'

/** Absent or 0 takes the default. */
defineProps<{ tiltDeg?: number }>()
defineEmits<{ change: [deg: number] }>()
</script>
