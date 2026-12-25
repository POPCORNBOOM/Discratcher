<template>
  <p v-if="images.length > 1" class="small muted many">{{ t('holo.pickedPictures', { n: images.length }) }}</p>

  <!-- For an animation the frames come first: which is picked decides what the rest is for. -->
  <InspectorBlock v-if="moving" :title="t('holo.animation')">
    <div v-if="spin" class="notice warn">
      <UiIcon :path="mdiAlertOutline" />
      <div class="grow">{{ t('holo.animationSpin') }}</div>
    </div>
    <HoloFrames :image="image" :picked="frame" :spin="spin" :thumbnails="thumbnails" :history="history" @pick="$emit('frame', $event)" @add="$emit('addFrames')" @remove="$emit('removeFrame', $event)" />
    <template v-if="frame === null && !spin">
      <HoloTiltSlider :tilt-deg="image.tiltDeg" @pointerdown="$emit('edit')" @change="image.tiltDeg = $event" />
      <template v-if="relief">
        <UiSlider :model-value="relief.angleDeg" :label="t('depth.angle')" v-bind="RELIEF_ANGLE" :format="(v) => `${Math.round(v)}°`" @update:model-value="$emit('relief', { angleDeg: $event })" />
        <p v-if="relief.angleDeg > WIDE_RELIEF_DEG" class="small muted">{{ t('depth.wide') }}</p>
        <UiAdvanced>
          <UiSlider :model-value="relief.focus" :label="t('depth.focus')" :min="0" :max="1" :step="0.05" :ends="[t('depth.focusFar'), t('depth.focusNear')]" @update:model-value="$emit('relief', { focus: $event })" />
          <UiSlider :model-value="relief.frames" :label="t('video.frames')" :min="5" :max="MAX_ANIMATION_FRAMES" :step="1" :format="(n) => String(n)" @update:model-value="$emit('relief', { frames: $event })" />
        </UiAdvanced>
      </template>
    </template>
  </InspectorBlock>

  <InspectorBlock :title="t('inspect.look')">
    <UiSegmented v-if="!moving" :model-value="image.colour ? 'colour' : 'mono'" :options="colours" @update:model-value="$emit('colour', $event === 'colour')" />
    <UiSlider v-if="image.colour" :model-value="image.exposure ?? DEFAULT_PICTURE_EXPOSURE" :label="t('holo.pictureExposure')" :min="0.3" :max="1.5" :step="0.05" :ends="[t('holo.pictureExposureLow'), t('holo.pictureExposureHigh')]" @pointerdown="$emit('edit')" @update:model-value="$emit('exposure', $event)" />
    <div v-if="tooDark" class="notice warn">
      <UiIcon :path="mdiAlertOutline" />
      <div class="grow">
        {{ t('carve.darkWarn') }}
        <a role="button" tabindex="0" @click="$emit('invert')" @keydown.enter="$emit('invert')">{{ t('carve.invertWhite') }}</a>
      </div>
    </div>
    <UiAdvanced :label="t('holo.toneEffects')">
      <div class="part" @pointerdown.capture="$emit('edit')"><LayerLook :layer="layer" /></div>
    </UiAdvanced>
  </InspectorBlock>

  <InspectorBlock>
    <div @pointerdown.capture="$emit('edit')"><LayerPlace :layer="layer" @reset="$emit('reset')" /></div>
  </InspectorBlock>

  <InspectorBlock v-if="!moving && !spin && images.length < 2" :title="t('inspect.motion')">
    <p class="small muted">{{ t('inspect.motionHint') }}</p>
    <div class="ways">
      <UiButton :icon="mdiLayersTripleOutline" :busy="reliefBusy" :data-tooltip="t('depth.hint')" @click="$emit('depth')">{{ t('depth.make') }}</UiButton>
      <UiButton :icon="mdiPlus" @click="$emit('addFrames')">{{ t('holo.framesAdd') }}</UiButton>
    </div>
  </InspectorBlock>
</template>

<script setup lang="ts">
// The settings of the selected picture, the first of `images`, and of those picked with it: how it
// looks, where it lies, and how it moves. Place and tone are changed on `layer` itself.
import { mdiAlertOutline, mdiLayersTripleOutline, mdiPlus } from '@mdi/js'
import { computed } from 'vue'
import { isAnimation, MAX_ANIMATION_FRAMES } from '../holo/animation'
import { DEFAULT_PICTURE_EXPOSURE } from '../holo/constants'
import { RELIEF_ANGLE, WIDE_RELIEF_DEG, type ReliefLook } from '../holo/relief'
import type { HoloImage } from '../holo/scene'
import { t } from '../i18n'
import type { Layer } from '../types'
import HoloFrames from './HoloFrames.vue'
import HoloTiltSlider from './HoloTiltSlider.vue'
import InspectorBlock from './InspectorBlock.vue'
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
  /** By path. */
  thumbnails: Record<string, string>
  /** Read as a dark picture, better inverted. */
  dark: boolean
  /** How its depth was made, when it was made here. */
  relief: ReliefLook | null
  reliefBusy: boolean
  history: { begin: () => void; finish: (changed: boolean) => void }
}>()
defineEmits<{
  /** A control is taken hold of. */
  edit: []
  colour: [on: boolean]
  exposure: [v: number]
  invert: []
  reset: []
  frame: [k: number | null]
  addFrames: []
  removeFrame: [frameId: string]
  /** Give it depth. */
  depth: []
  relief: [change: Partial<ReliefLook>]
}>()

const image = computed(() => props.images[0])
const moving = computed(() => isAnimation(image.value))
const tooDark = computed(() => props.dark && !image.value.colour && !props.layer.invert)
const colours = computed(() => [
  { value: 'colour', label: t('holo.pictureColour') },
  { value: 'mono', label: t('holo.pictureMono') },
])
</script>

<style scoped>
.many { margin-bottom: calc(-1 * var(--oc-space-md)); }
.part { display: flex; flex-direction: column; gap: var(--oc-space-md); }
.ways { display: flex; flex-wrap: wrap; gap: var(--oc-space-xs); }
a { color: var(--oc-fg-accent); cursor: pointer; }
</style>
