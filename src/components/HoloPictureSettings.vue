<template>
  <div v-if="images.length > 1" class="small muted">{{ t('holo.pickedPictures', { n: images.length }) }}</div>
  <section v-if="moving" class="section">
    <div class="title">{{ frame !== null ? t('holo.frameN', { n: frame + 1 }) : relief ? t('depth.title') : clip ? t('video.kind') : t('holo.animation') }}</div>
    <div v-if="spin" class="notice warn">
      <UiIcon :path="mdiAlertOutline" />
      <div class="grow">{{ t('holo.animationSpin') }}</div>
    </div>
    <div v-if="relief" class="part">
      <UiSlider :model-value="relief.depthMm" :label="t('holo.depth')" :min="-30" :max="30" :step="0.5" :format="(v) => formatDepthWords(v, t)" @pointerdown="$emit('edit')" @update:model-value="$emit('depth', round1($event))" />
      <UiSlider :model-value="relief.thickness * longMm" :label="t('holo.sizeZ')" :min="0" :max="60" :step="1" :format="(v) => t('holo.distanceUnit', { n: Math.round(v) })" @update:model-value="$emit('relief', { thickness: Math.min(MAX_THICKNESS, $event / longMm) })" />
      <HoloMotionPick :preset="relief.motion" :presets="['spinY', 'tiltX']" :vars="[{ name: 'angle', value: relief.angleDeg }]" @preset="$emit('relief', { motion: $event as ReliefLook['motion'] })" @value="(_, v) => $emit('relief', { angleDeg: Math.min(RELIEF_ANGLE.max, Math.max(RELIEF_ANGLE.min, v)) })" />
      <p v-if="isWide(relief)" class="small muted">{{ t('depth.wide') }}</p>
      <UiAdvanced>
        <UiSlider :model-value="relief.frames" :label="t('video.frames')" :min="5" :max="MAX_ANIMATION_FRAMES" :step="1" :format="(n) => String(n)" @update:model-value="$emit('relief', { frames: $event })" />
      </UiAdvanced>
    </div>
    <p v-else-if="clip" class="small muted">{{ t('video.from', { name: fileName(clip.path), start: clip.startS.toFixed(2), end: clip.endS.toFixed(2) }) }}</p>
    <p v-else-if="frame === null" class="small muted">{{ t('holo.framesHint') }}</p>
    <div v-if="images.length < 2 && image.made" class="part">
      <UiButton v-if="clip" :icon="mdiContentCut" @click="$emit('clip')">{{ t('video.repick') }}</UiButton>
      <UiButton v-else :icon="mdiImageOutline" @click="$emit('flatten')">{{ t('depth.undo') }}</UiButton>
      <UiButton v-if="!spin" :icon="mdiFilmstrip" :data-tooltip="t('holo.framesCopyHint')" @click="$emit('copyFrames')">{{ t('holo.framesCopy') }}</UiButton>
    </div>
  </section>
  <UiButton v-else-if="!spin && images.length < 2" :icon="mdiLayersTripleOutline" :busy="reliefBusy" :data-tooltip="t('depth.hint')" @click="$emit('raise')">{{ t('depth.make') }}</UiButton>
  <UiSegmented v-if="!moving" :model-value="image.colour ? 'colour' : 'mono'" :options="colours" @update:model-value="$emit('colour', $event === 'colour')" />
  <UiSlider v-if="image.colour" :model-value="image.exposure ?? DEFAULT_PICTURE_EXPOSURE" :label="t('holo.pictureExposure')" :min="0.3" :max="1.5" :step="0.05" :ends="[t('holo.pictureExposureLow'), t('holo.pictureExposureHigh')]" @pointerdown="$emit('edit')" @update:model-value="$emit('exposure', $event)" />
  <div v-if="tooDark" class="notice warn">
    <UiIcon :path="mdiAlertOutline" />
    <div class="grow">
      {{ t('carve.darkWarn') }}
      <a role="button" tabindex="0" @click="$emit('invert')" @keydown.enter="$emit('invert')">{{ t('carve.invertWhite') }}</a>
    </div>
  </div>
  <div class="part" @pointerdown.capture="$emit('edit')">
    <LayerPlace :layer="layer" @reset="$emit('reset')" />
    <UiAdvanced :label="t('holo.toneEffects')">
      <LayerLook :layer="layer" />
    </UiAdvanced>
    <slot />
  </div>
</template>

<script setup lang="ts">
// The settings of the selected picture, the first of `images`, and of those picked with it: how it
// looks, where it lies, and how it moves. Place and tone are changed on `layer` itself. The slot
// is for what goes with it but is the whole design's.
import { mdiAlertOutline, mdiContentCut, mdiFilmstrip, mdiImageOutline, mdiLayersTripleOutline } from '@mdi/js'
import { computed } from 'vue'
import { isAnimation, MAX_ANIMATION_FRAMES } from '../holo/animation'
import { DEFAULT_PICTURE_EXPOSURE } from '../holo/constants'
import { isWide, MAX_THICKNESS, RELIEF_ANGLE, type ReliefLook } from '../holo/relief'
import { formatDepthWords, round1, type HoloImage } from '../holo/scene'
import { t } from '../i18n'
import { fileName } from '../layers'
import type { Layer } from '../types'
import HoloMotionPick from './HoloMotionPick.vue'
import LayerLook from './LayerLook.vue'
import LayerPlace from './LayerPlace.vue'
import UiAdvanced from './UiAdvanced.vue'
import UiButton from './UiButton.vue'
import UiIcon from './UiIcon.vue'
import UiSegmented from './UiSegmented.vue'
import UiSlider from './UiSlider.vue'

const props = defineProps<{
  images: HoloImage[]
  /** What place and tone change: the picked frame, the whole animation, or the picture. */
  layer: Layer
  /** The frame picked, by its place; null for all of them, or a still picture. */
  frame: number | null
  /** Its group is seen from every angle. */
  spin: boolean
  /** Read as a dark picture, better inverted. */
  dark: boolean
  /** How its depth is set, when it has any. */
  relief: ReliefLook | null
  reliefBusy: boolean
  /** The disc's diameter, mm. */
  acrossMm: number
}>()
defineEmits<{
  /** A control is taken hold of. */
  edit: []
  colour: [on: boolean]
  exposure: [v: number]
  invert: []
  reset: []
  /** Give it depth. */
  raise: []
  relief: [change: Partial<ReliefLook>]
  /** How far off the disc it stands, mm. */
  depth: [mm: number]
  /** Back to the still picture. */
  flatten: []
  /** Another part of its video. */
  clip: []
  /** A sequence of its frames, to work on one by one. */
  copyFrames: []
}>()

const image = computed(() => props.images[0])
const moving = computed(() => isAnimation(image.value))
const clip = computed(() => (image.value.made?.kind === 'video' ? image.value.made : null))
/** The picture's long edge on the disc, which its depth is a share of. */
const longMm = computed(() => image.value.size * props.acrossMm)
const tooDark = computed(() => props.dark && !image.value.colour && !props.layer.invert)
const colours = computed(() => [
  { value: 'colour', label: t('holo.pictureColour') },
  { value: 'mono', label: t('holo.pictureMono') },
])
</script>

<style scoped>
.part { display: flex; flex-direction: column; gap: var(--oc-space-md); }
</style>
