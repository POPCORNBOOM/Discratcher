<template>
  <!-- Which frames the settings below are for: all of them, or the one picked. -->
  <div ref="list" class="frames" role="listbox" :aria-label="t('holo.frames')">
    <button type="button" class="tile all" role="option" :aria-selected="picked === null" :class="{ on: picked === null }" @click="$emit('pick', null)">{{ t('inspect.allFrames') }}</button>
    <button
      v-for="(f, k) in rows"
      :key="f.id"
      type="button"
      class="tile"
      role="option"
      :data-frame-id="f.id"
      :aria-selected="picked === k"
      :aria-label="words(k)"
      :data-tooltip="words(k)"
      :class="{ on: picked === k, dragging: drag.dragging.value.includes(f.id) }"
      @pointerdown="drag.start($event, f.id)"
      @pointermove="drag.move"
      @pointerup="drag.end"
      @pointercancel="drag.end"
      @keydown="drag.key($event, f.id)"
      @keydown.delete.stop.prevent="$emit('remove', f.id)"
      @click="!drag.swallowClick() && $emit('pick', k)"
    >
      <img v-if="thumbnails[f.path]" :src="thumbnails[f.path]" alt="" draggable="false" />
      <UiIcon v-else :path="mdiImageOutline" class="muted" />
    </button>
    <button type="button" class="tile more" :aria-label="t('holo.framesAdd')" :data-tooltip="t('holo.framesAdd')" :disabled="rows.length >= MAX_ANIMATION_FRAMES" @click="$emit('add')"><UiIcon :path="mdiPlus" /></button>
  </div>
  <div class="row said">
    <span class="grow">{{ picked === null ? t('inspect.framesAll', { n: rows.length }) : t('holo.frameN', { n: picked + 1 }) }}</span>
    <span v-if="picked !== null && !spin" class="small muted tabular">{{ angle(picked) }}</span>
    <UiButton v-if="picked !== null" icon-only variant="ghost" :icon="mdiTrashCanOutline" :aria-label="t('holo.frameRemove')" @click="$emit('remove', rows[picked].id)" />
  </div>
</template>

<script setup lang="ts">
// An animation's frames, in the order they show: pick one to set it alone, drag them about.
import { mdiImageOutline, mdiPlus, mdiTrashCanOutline } from '@mdi/js'
import { computed, ref } from 'vue'
import { frameRows, frameTilt, MAX_ANIMATION_FRAMES, setFrames } from '../holo/animation'
import { placedGroup, useListDrag } from '../holo/listDrag'
import type { HoloImage } from '../holo/scene'
import { t } from '../i18n'
import UiButton from './UiButton.vue'
import UiIcon from './UiIcon.vue'

const props = defineProps<{
  image: HoloImage
  /** The frame picked, by its place; null for all of them. */
  picked: number | null
  /** Every angle at once has no tilt to name. */
  spin: boolean
  thumbnails: Record<string, string>
  /** `useSceneHistory`'s: a drag is one step. */
  history: { begin: () => void; finish: (changed: boolean) => void }
}>()
defineEmits<{ pick: [k: number | null]; add: []; remove: [frameId: string] }>()

const rows = computed(() => frameRows(props.image))
const angle = (k: number) => {
  const d = frameTilt(props.image, k)
  return `${d > 0 ? '+' : ''}${d.toFixed(1)}°`
}
const words = (k: number) => `${t('holo.frameN', { n: k + 1 })}${props.spin ? '' : `  ${angle(k)}`}`

const list = ref<HTMLElement | null>(null)
const drag = useListDrag({
  list,
  attr: 'data-frame-id',
  wraps: true,
  ids: () => rows.value.map((f) => f.id),
  place: (group, id, to) => setFrames(props.image, placedGroup(rows.value, group, id, to)),
  begin: () => props.history.begin(),
  finish: (changed) => props.history.finish(changed),
})
</script>

<style scoped>
.frames { position: relative; display: grid; grid-template-columns: repeat(auto-fill, minmax(34px, 1fr)); gap: var(--oc-space-2xs); }
.tile { position: relative; aspect-ratio: 1; min-width: 0; display: grid; place-items: center; padding: 0; border: 0; border-radius: 4px; background: var(--oc-bg-input); color: var(--oc-fg-muted); font-size: var(--oc-text-xs); overflow: hidden; touch-action: none; }
.tile img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
.tile:hover:not(:disabled) { color: var(--oc-fg-default); }
.tile.on { box-shadow: 0 0 0 2px var(--oc-accent); color: var(--oc-fg-default); }
.tile:focus-visible { box-shadow: var(--oc-focus-ring); }
.tile.dragging { z-index: 1; cursor: grabbing; box-shadow: 0 0 0 2px var(--oc-accent), var(--oc-shadow-md); }
.tile.more { background: transparent; box-shadow: inset 0 0 0 1px var(--oc-border-default); }
.tile.more:disabled { opacity: var(--oc-opacity-disabled); }
.said { min-height: var(--oc-size-md); }
.tabular { font-variant-numeric: tabular-nums; }
</style>
