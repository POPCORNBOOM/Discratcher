<template>
  <aside class="ui-dock" :class="[side, { dragging }]" :style="{ width: `${Math.max(extent, min)}px`, transform: `translateX(${slide}px)` }">
    <!-- Kept in place while folded so it can slide; inert keeps it out of reach. -->
    <div class="content" :inert="!extent"><slot /></div>
    <div
      class="grip"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      :aria-valuemin="0"
      :aria-valuemax="max"
      :aria-valuenow="extent"
      :aria-label="label"
      :data-tooltip="`${label}\n${t(extent ? 'dock.foldHint' : 'dock.openHint')}`"
      :data-tooltip-placement="side === 'left' ? 'right' : 'left'"
      @pointerdown="grab"
      @pointermove="move"
      @pointerup="release"
      @pointercancel="cancel"
      @keydown="key"
    />
  </aside>
</template>

<script setup lang="ts">
// A panel floating over one side of the stage: drag its grip to set its width, double-click to fold it away.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { t } from '../i18n'

const props = defineProps<{
  side: 'left' | 'right'
  /** Where its width is remembered. */
  name: string
  label: string
  initial: number
  min: number
  max: number
}>()
/** How far it reaches over the stage now, px, without the grip: 0 while folded. */
const extent = defineModel<number>('extent', { default: 0 })
const dragging = defineModel<boolean>('dragging', { default: false })

/** How far the grip is dragged before a folded panel opens, or past the least width before an open one folds, px. */
const OPEN_DRAG = 28
const FOLD_DRAG = 70
const KEY_STEP = 16

const storeKey = `discratcher.dock.${props.name}`
function load(): { width: number; folded: boolean } {
  try {
    const v = JSON.parse(localStorage.getItem(storeKey) ?? 'null') as { width?: unknown; folded?: unknown } | null
    return { width: Number.isFinite(v?.width) ? (v!.width as number) : props.initial, folded: v?.folded === true }
  } catch {
    return { width: props.initial, folded: false }
  }
}
/** What the user chose. The window may leave less room than `width`, which is kept for when there is more. */
const chosen = ref(load())
const fit = (w: number) => Math.max(props.min, Math.min(props.max, w))
/** Where the grip is while it is dragged. */
const held = ref(0)
const reach = computed(() => (dragging.value ? held.value : chosen.value.folded ? 0 : fit(chosen.value.width)))
watch(reach, (v) => (extent.value = v), { immediate: true, flush: 'sync' })

const slide = computed(() => (props.side === 'left' ? -1 : 1) * (Math.max(extent.value, props.min) - extent.value))

function choose(next: { width?: number; folded: boolean }) {
  chosen.value = { ...chosen.value, ...next }
  try {
    localStorage.setItem(storeKey, JSON.stringify(chosen.value))
  } catch {
    // Kept for this session only.
  }
}

let from: { pointer: number; x: number; extent: number; moved: boolean } | null = null
/** The click before opened it, so the second one of a double-click does not fold it again. */
let justOpened = false

function grab(e: PointerEvent) {
  if (e.button !== 0) return
  from = { pointer: e.pointerId, x: e.clientX, extent: extent.value, moved: false }
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
}
function move(e: PointerEvent) {
  if (!from || e.pointerId !== from.pointer) return
  const by = (e.clientX - from.x) * (props.side === 'left' ? 1 : -1)
  if (!from.moved && Math.abs(by) < 3) return
  from.moved = true
  held.value = Math.max(0, Math.min(props.max, from.extent + by))
  dragging.value = true
}
let lastClick = 0
function release(e: PointerEvent) {
  if (!from || e.pointerId !== from.pointer) return
  const { extent: start, moved } = from
  from = null
  if (moved) {
    const open = start ? held.value >= props.min - FOLD_DRAG : held.value > OPEN_DRAG
    choose(open ? { width: fit(held.value), folded: false } : { folded: true })
    dragging.value = false
    lastClick = 0
    return
  }
  const double = e.timeStamp - lastClick < 400
  lastClick = double ? 0 : e.timeStamp
  if (!start) {
    choose({ folded: false })
    justOpened = true
  } else if (double && !justOpened) choose({ folded: true })
  else justOpened = false
}
function cancel() {
  from = null
  dragging.value = false
}

function key(e: KeyboardEvent) {
  if (e.key === 'Escape' && from) cancel()
  else if (e.key === 'Enter' || e.key === ' ') choose({ folded: !!extent.value })
  else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    const wider = (e.key === 'ArrowRight') === (props.side === 'left')
    if (!extent.value) {
      if (wider) choose({ width: props.min, folded: false })
    } else if (!wider && extent.value <= props.min) choose({ folded: true })
    else choose({ width: fit(extent.value + (wider ? KEY_STEP : -KEY_STEP)), folded: false })
  } else return
  e.preventDefault()
  e.stopPropagation()
}

onBeforeUnmount(cancel)
defineExpose({ open: () => { if (chosen.value.folded) choose({ folded: false }) } })
</script>

<style scoped>
/* The stage stays in reach wherever the panel itself has nothing. */
.ui-dock { position: absolute; z-index: 2; top: 0; bottom: 0; pointer-events: none; transition: transform var(--oc-duration) var(--oc-ease); }
.ui-dock.dragging { transition: none; }
.ui-dock.left { left: 0; }
.ui-dock.right { right: 0; }
/* Out of sight once it has slid away, so nothing takes it for being on the page. */
.content { transition: visibility 0s; }
.content[inert] { visibility: hidden; transition-delay: var(--oc-duration); }
.content { height: 100%; min-height: 0; display: flex; flex-direction: column; gap: var(--oc-space-md); }
.content > :slotted(*) { pointer-events: auto; }
.grip { position: absolute; top: 0; bottom: 0; width: 12px; display: grid; place-items: center; cursor: col-resize; touch-action: none; user-select: none; pointer-events: auto; outline: none; }
.left > .grip { left: 100%; }
.right > .grip { right: 100%; }
.grip::after { content: ''; width: 4px; height: var(--oc-size-md); border-radius: var(--oc-radius-pill); background: var(--oc-border-strong); transition: background var(--oc-duration-quick) var(--oc-ease); }
.grip:hover::after, .grip:focus-visible::after, .dragging > .grip::after { background: var(--oc-accent); }
.grip:focus-visible { box-shadow: none; }
.grip:focus-visible::after { box-shadow: var(--oc-focus-ring); }
@media (prefers-reduced-motion: reduce) { .ui-dock, .grip::after { transition: none; } }
</style>
