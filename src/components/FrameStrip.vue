<template>
  <div ref="strip" class="strip" role="list" :aria-label="t('holo.frames')">
    <div v-for="(path, k) in frames" :key="`${k}:${path}`" class="cell" role="listitem">
      <div
        class="frame"
        :class="{ on: k === current, held: drag?.moved && drag.from === k, over: drag?.moved && drag.over === k && drag.from !== k }"
        :data-frame="k"
        role="button"
        tabindex="0"
        :aria-label="t('holo.frameN', { n: k + 1 })"
        :aria-current="k === current || undefined"
        @pointerdown="start($event, k)"
        @pointermove="move"
        @pointerup="end"
        @pointercancel="cancel"
        @keydown="key($event, k)"
      >
        <img v-if="thumbs[path]" :src="thumbs[path]" alt="" draggable="false" />
        <span class="num">{{ k + 1 }}</span>
        <button
          type="button"
          class="remove"
          :aria-label="t('holo.frameRemove')"
          :data-tooltip="t('holo.frameRemove')"
          @pointerdown.stop
          @click.stop="emit('remove', k)"
        >
          <UiIcon :path="mdiClose" :size="12" />
        </button>
      </div>
      <span class="angle">{{ labels[k] }}</span>
    </div>
    <div v-if="frames.length < max" class="cell">
      <button type="button" class="frame add" :aria-label="t('holo.framesAdd')" :data-tooltip="t('holo.framesAdd')" :disabled="disabled" @click="emit('add')">
        <UiIcon :path="mdiPlus" :size="18" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
// An animation's frames in order, each with the tilt it shows at: click one to see it, drag one
// to move it, × to drop it, + for more. Alt with Left or Right moves the focused one a place.
import { mdiClose, mdiPlus } from '@mdi/js'
import { ref } from 'vue'
import { t } from '../i18n'
import UiIcon from './UiIcon.vue'

defineProps<{
  frames: string[]
  /** Thumbnails by path. */
  thumbs: Record<string, string | undefined>
  /** What each frame's tilt reads. */
  labels: string[]
  /** The frame shown now, or -1. */
  current: number
  max: number
  disabled?: boolean
}>()
const emit = defineEmits<{ pick: [k: number]; remove: [k: number]; move: [from: number, to: number]; add: [] }>()

const strip = ref<HTMLElement | null>(null)
const drag = ref<{ from: number; over: number; x: number; y: number; moved: boolean } | null>(null)

function start(e: PointerEvent, k: number) {
  if (e.button !== 0) return
  drag.value = { from: k, over: k, x: e.clientX, y: e.clientY, moved: false }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}
function move(e: PointerEvent) {
  const d = drag.value
  if (!d) return
  if (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) return
  d.moved = true
  const under = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-frame]')
  if (under && strip.value?.contains(under)) d.over = Number(under.dataset.frame)
}
function end() {
  const d = drag.value
  drag.value = null
  if (!d) return
  if (!d.moved) emit('pick', d.from)
  else if (d.over !== d.from) emit('move', d.from, d.over)
}
const cancel = () => (drag.value = null)

function key(e: KeyboardEvent, k: number) {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault()
    emit('pick', k)
  } else if (e.key === 'Delete' || e.key === 'Backspace') {
    e.preventDefault()
    emit('remove', k)
  } else if (e.altKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    e.preventDefault()
    emit('move', k, k + (e.key === 'ArrowLeft' ? -1 : 1))
  }
}
</script>

<style scoped>
.strip { display: flex; flex-wrap: wrap; gap: var(--oc-space-xs); }
.cell { display: flex; flex-direction: column; align-items: center; gap: 2px; width: 48px; }
.frame { position: relative; width: 48px; height: 48px; border-radius: var(--oc-radius-control); border: 1px solid var(--oc-border-default); background: var(--oc-bg-base); overflow: visible; cursor: grab; user-select: none; touch-action: none; }
.frame img { width: 100%; height: 100%; object-fit: contain; border-radius: inherit; pointer-events: none; }
.frame.on { border-color: var(--oc-accent); box-shadow: 0 0 0 1px var(--oc-accent); }
.frame.held { opacity: var(--oc-opacity-disabled); cursor: grabbing; }
.frame.over { box-shadow: inset 3px 0 0 var(--oc-accent); }
.frame:focus-visible { outline: 2px solid var(--oc-accent); outline-offset: 1px; }
.num { position: absolute; left: 2px; bottom: 2px; padding: 0 3px; border-radius: 3px; font-size: 10px; line-height: 14px; background: var(--oc-bg-glass); color: var(--oc-fg-default); }
.remove { position: absolute; top: -6px; right: -6px; display: none; place-items: center; width: 16px; height: 16px; padding: 0; border: 0; border-radius: 50%; background: var(--oc-bg-raised); color: var(--oc-fg-default); box-shadow: 0 0 0 1px var(--oc-border-strong); cursor: pointer; }
.frame:hover .remove, .frame:focus-within .remove { display: grid; }
.remove:hover { color: var(--oc-fg-danger); }
.add { display: grid; place-items: center; border-style: dashed; color: var(--oc-fg-muted); cursor: pointer; }
.add:hover:not(:disabled) { background: var(--oc-bg-hover); color: var(--oc-fg-default); }
.add:disabled { opacity: var(--oc-opacity-disabled); cursor: default; }
.angle { font-size: 11px; color: var(--oc-fg-muted); font-variant-numeric: tabular-nums; }
</style>
