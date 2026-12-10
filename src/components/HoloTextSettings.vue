<template>
  <label class="field">
    <span>{{ t('holo.text') }}</span>
    <input class="text-input" :value="text.text" :maxlength="MAX_TEXT_LENGTH" autocomplete="off" spellcheck="false" @change="setWords($event.target as HTMLInputElement)" @keydown.enter.prevent="($event.target as HTMLInputElement).blur()" />
  </label>
  <UiSelect :model-value="text.font" :label="t('holo.textFont')" :options="fonts" @update:model-value="$emit('draw', { font: $event as TextFont }, true)" />
  <UiSlider :model-value="place.sizeMm" :label="t('holo.textSize')" :min="1" :max="20" :step="0.1" :format="mm" @pointerdown="$emit('edit')" @update:model-value="lay({ sizeMm: $event })" />
  <UiSwitch :model-value="arc" @update:model-value="bend">{{ t('holo.textArc') }}</UiSwitch>
  <template v-if="arc">
    <UiSlider :model-value="place.radiusMm" :label="t('holo.textRadius')" :min="10" :max="outerMm" :step="0.1" :format="mm" @pointerdown="$emit('edit')" @update:model-value="lay({ radiusMm: $event })" />
    <UiSwitch :model-value="place.inward" @update:model-value="turnIn">{{ t('holo.textInward') }}</UiSwitch>
  </template>
  <section class="section">
    <div class="title row">
      <span class="grow">{{ t('carve.position') }}</span>
      <a class="action-link" role="button" tabindex="0" @click="reset" @keydown.enter="reset">{{ t('carve.reset') }}</a>
    </div>
    <UiSlider :model-value="place.deg" :label="t(arc ? 'holo.textAngle' : 'carve.rotate')" :min="-180" :max="180" :step="0.5" :format="(v) => `${v.toFixed(1)}°`" @pointerdown="$emit('edit')" @update:model-value="lay({ deg: $event })" />
    <UiSlider :model-value="image.x * acrossMm" :label="t('carve.x')" :min="-outerMm" :max="outerMm" :step="0.1" :format="mm" @pointerdown="$emit('edit')" @update:model-value="image.x = $event / acrossMm" />
    <UiSlider :model-value="image.y * acrossMm" :label="t('carve.y')" :min="-outerMm" :max="outerMm" :step="0.1" :format="mm" @pointerdown="$emit('edit')" @update:model-value="image.y = $event / acrossMm" />
  </section>
  <UiAdvanced>
    <UiSlider :model-value="text.outline" :label="t('holo.textOutline')" :min="0" :max="MAX_TEXT_OUTLINE" :step="0.01" :format="(v) => `${Math.round(v * 100)}%`" @pointerdown="$emit('edit')" @update:model-value="$emit('draw', { outline: $event }, false)" />
    <UiSwitch :model-value="image.invert" @update:model-value="invert">{{ t('carve.invert') }}</UiSwitch>
  </UiAdvanced>
</template>

<script setup lang="ts">
// A text on the disc: its words and letters, and where it lies, in a line or along an arc.
import { computed } from 'vue'
import { bendText, layText, MAX_TEXT_LENGTH, MAX_TEXT_OUTLINE, TEXT_FONTS, textPlace, type DiscText, type TextFont, type TextPlace } from '../holo/discText'
import type { HoloImage } from '../holo/scene'
import { t } from '../i18n'
import UiAdvanced from './UiAdvanced.vue'
import UiSelect from './UiSelect.vue'
import UiSlider from './UiSlider.vue'
import UiSwitch from './UiSwitch.vue'

const props = defineProps<{ image: HoloImage; text: DiscText; outerMm: number; /** Where a text starts, from the centre. */ midMm: number }>()
const emit = defineEmits<{
  /** Just before a change of one step. */
  step: []
  /** A slider is taken hold of. */
  edit: []
  /** The picture has to be drawn again; `step` when that is a step of its own. */
  draw: [change: Partial<DiscText>, step: boolean]
}>()

const acrossMm = computed(() => 2 * props.outerMm)
const place = computed(() => textPlace(props.image, props.text, acrossMm.value))
const arc = computed(() => place.value.radiusMm > 0)
const fonts = computed(() => TEXT_FONTS.map((f) => ({ value: f, label: t(`holo.textFont.${f}`) })))
const mm = (v: number) => `${v.toFixed(1)} mm`

const lay = (change: Partial<TextPlace>) => layText(props.image, props.text, { ...place.value, ...change }, acrossMm.value)
function setWords(field: HTMLInputElement) {
  const words = field.value.trim()
  field.value = words || props.text.text
  if (words && words !== props.text.text) emit('draw', { text: words }, true)
}
function bend(on: boolean) {
  emit('step')
  bendText(props.image, props.text, on, acrossMm.value, props.midMm)
}
function turnIn(inward: boolean) {
  emit('step')
  lay({ inward })
}
function invert(on: boolean) {
  emit('step')
  props.image.invert = on
}
function reset() {
  emit('step')
  Object.assign(props.image, { x: 0, y: arc.value ? 0 : -props.midMm / acrossMm.value })
  lay({ deg: arc.value && place.value.inward ? 180 : 0 })
}
</script>

<style scoped>
.field { display: flex; flex-direction: column; gap: var(--oc-space-2xs); }
.text-input { width: 100%; min-width: 0; height: var(--oc-size-md); padding: 0 var(--oc-space-sm); border: 0; border-radius: var(--oc-radius-control); background: var(--oc-bg-input); color: var(--oc-fg-default); }
</style>
