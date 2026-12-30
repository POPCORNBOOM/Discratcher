<template>
  <div class="trim">
    <div class="row">
      <UiButton icon-only variant="ghost" :icon="playing ? mdiPause : mdiPlay" :aria-label="t(playing ? 'video.pause' : 'video.play')" :data-tooltip="t(playing ? 'video.pause' : 'video.play')" @click="toggle" />
      <div ref="strip" class="strip" :class="{ held: !!held }" @pointerdown="grab" @pointermove="drag" @pointerup="drop" @pointercancel="drop">
        <canvas ref="film" class="film" />
        <div class="out" :style="{ left: 0, width: at(start) }" />
        <div class="out" :style="{ left: at(end), right: 0 }" />
        <div class="window" :style="{ left: at(start), right: `calc(100% - ${at(end)})` }" />
        <div class="now" :style="{ left: at(now) }" />
        <div
          v-for="edge in EDGES"
          :key="edge"
          class="edge"
          :class="edge"
          :data-edge="edge"
          :style="{ left: at(edge === 'start' ? start : end) }"
          role="slider"
          tabindex="0"
          :aria-label="t(edge === 'start' ? 'video.start' : 'video.end')"
          :aria-valuemin="0"
          :aria-valuemax="all"
          :aria-valuenow="edge === 'start' ? start : end"
          :aria-valuetext="seconds(edge === 'start' ? start : end)"
          @keydown="nudge($event, edge)"
          @keyup="settle"
        />
      </div>
    </div>
    <div class="times small muted">
      <span>{{ seconds(start) }}</span>
      <span class="picked">{{ t('video.picked', { n: (end - start).toFixed(2) }) }}</span>
      <span>{{ seconds(end) }}</span>
    </div>
  </div>
</template>

<script setup lang="ts">
// The part of a video to take, picked on a strip of its pictures: each end is dragged, or all of
// it at once. The video plays that part over and over, and shows the moment an end is dragged to.
import { mdiPause, mdiPlay } from '@mdi/js'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { MIN_CLIP_S, park, seek, type OpenVideo } from '../holo/video'
import { t } from '../i18n'
import UiButton from './UiButton.vue'

/** `clip` is changed itself. While `still`, the video is someone else's to move. */
const props = defineProps<{ video: OpenVideo; clip: { startS: number; endS: number }; still?: boolean }>()
const start = computed({ get: () => props.clip.startS, set: (s) => (props.clip.startS = s) })
const end = computed({ get: () => props.clip.endS, set: (s) => (props.clip.endS = s) })

const EDGES = ['start', 'end'] as const
type Edge = (typeof EDGES)[number]
/** An end's width, px: it lies outside the part, so the strip keeps this much free at each side. */
const EDGE_PX = 12
/** One press of an arrow key, s; with Shift, ten. */
const STEP_S = 0.05

const tidy = (s: number) => Math.round(s * 100) / 100
const seconds = (s: number) => t('video.seconds', { n: s.toFixed(2) })
/** The last moment that can be picked, s. */
const all = computed(() => Math.max(MIN_CLIP_S, Math.floor(props.video.durationS * 100) / 100))
const at = (s: number) => `calc(${EDGE_PX}px + ${s / all.value} * (100% - ${2 * EDGE_PX}px))`

function setStart(s: number) {
  start.value = tidy(Math.min(Math.max(0, s), end.value - MIN_CLIP_S))
}
function setEnd(s: number) {
  end.value = tidy(Math.max(Math.min(all.value, s), start.value + MIN_CLIP_S))
}
function moveTo(s: number) {
  const length = end.value - start.value
  start.value = tidy(Math.min(Math.max(0, s), all.value - length))
  end.value = tidy(start.value + length)
}

// ---- Dragging ----
const strip = ref<HTMLElement | null>(null)
/** What is dragged, and how far from it the pointer took hold, s. */
const held = ref<{ part: Edge | 'all'; off: number } | null>(null)
function under(e: PointerEvent) {
  const box = strip.value!.getBoundingClientRect()
  return ((e.clientX - box.left - EDGE_PX) / (box.width - 2 * EDGE_PX)) * all.value
}
function grab(e: PointerEvent) {
  if (e.button) return
  const s = under(e)
  const edge = (e.target as HTMLElement).dataset.edge as Edge | undefined
  // Outside the part, it comes to the pointer.
  if (!edge && (s < start.value || s > end.value)) moveTo(s - (end.value - start.value) / 2)
  held.value = { part: edge ?? 'all', off: s - (edge === 'end' ? end.value : start.value) }
  strip.value!.setPointerCapture(e.pointerId)
  look(edge === 'end' ? end.value : start.value)
}
function drag(e: PointerEvent) {
  if (!held.value) return
  const s = under(e) - held.value.off
  if (held.value.part === 'start') setStart(s)
  else if (held.value.part === 'end') setEnd(s)
  else moveTo(s)
  look(held.value.part === 'end' ? end.value : start.value)
}
function drop() {
  if (!held.value) return
  held.value = null
  settle()
}
function nudge(e: KeyboardEvent, edge: Edge) {
  const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key]
  if (!by) return
  e.preventDefault()
  const s = by * STEP_S * (e.shiftKey ? 10 : 1)
  if (edge === 'start') setStart(start.value + s)
  else setEnd(end.value + s)
  look(edge === 'start' ? start.value : end.value)
}

// ---- Playing ----
const el = props.video.el
/** Whether the part plays while nothing is dragged. */
const playing = ref(!matchMedia('(prefers-reduced-motion: reduce)').matches)
const now = ref(start.value)
/** The moment to show, until it is; null once the part may play. */
let wanted: number | null = null
let seeking = false
let gone = false
/** Shows one moment; a drag asks for more than can be sought, so the last is. */
async function look(s: number) {
  wanted = now.value = s
  if (seeking) return
  seeking = true
  el.pause()
  try {
    for (let shown = -1; !gone && !props.still && wanted !== null && shown !== wanted; ) {
      shown = wanted
      // At the very end some files have nothing.
      await seek(el, Math.max(0, Math.min(shown, props.video.durationS - 0.01)))
    }
  } catch {
    // Only the picture above the strip; taking the frames says what is wrong.
  } finally {
    seeking = false
  }
  if (wanted === null) run()
}
/** Nothing is dragged any more: play the part from its start, or rest where it is. */
function settle() {
  if (held.value || !playing.value || wanted === null) return
  wanted = null
  if (!seeking) run()
}
function run() {
  if (gone || props.still || !playing.value) return
  el.currentTime = now.value = start.value
  // Taken hold of again before it began is no refusal.
  el.play().catch((e) => {
    if (e.name !== 'AbortError') playing.value = false
  })
}
function toggle() {
  playing.value = !playing.value
  if (playing.value) {
    wanted = null
    if (!seeking) run()
  } else {
    wanted = now.value
    el.pause()
  }
}
watch(() => props.still, (still) => {
  if (still) return el.pause()
  if (playing.value) wanted = null
  if (!seeking) run()
}, { flush: 'sync' })
let frame = 0
function tick() {
  frame = requestAnimationFrame(tick)
  if (props.still) {
    now.value = Math.min(end.value, Math.max(start.value, el.currentTime))
    return
  }
  if (wanted !== null || seeking || !playing.value || el.seeking) return
  if (el.ended || el.currentTime >= end.value || el.currentTime < start.value - 0.1) run()
  else now.value = Math.max(start.value, el.currentTime)
}

// ---- The strip's pictures ----
const film = ref<HTMLCanvasElement | null>(null)
/** Fills the strip from a second player on the same file, so the one above it is left alone. */
async function draw() {
  const canvas = film.value!
  const g = canvas.getContext('2d')!
  canvas.width = Math.round(canvas.clientWidth * devicePixelRatio)
  canvas.height = Math.round(canvas.clientHeight * devicePixelRatio)
  const { videoWidth: w, videoHeight: h } = el
  const count = Math.min(16, Math.max(4, Math.round((canvas.width * h) / (canvas.height * w))))
  const [cw, ch] = [canvas.width / count, canvas.height]
  const k = Math.max(cw / w, ch / h)
  const [sw, sh] = [cw / k, ch / k]
  const own = document.createElement('video')
  own.muted = own.playsInline = true
  own.preload = 'auto'
  park(own)
  try {
    own.src = el.src
    await new Promise((ok, bad) => {
      own.onloadeddata = ok
      own.onerror = bad
    })
    for (let i = 0; i < count && !gone; i++) {
      await seek(own, (props.video.durationS * (i + 0.5)) / count)
      // On whole pixels, so that no gap shows between two.
      const x = Math.round(i * cw)
      g.drawImage(own, (w - sw) / 2, (h - sh) / 2, sw, sh, x, 0, Math.round((i + 1) * cw) - x, ch)
    }
  } catch {
    // The strip works without them.
  } finally {
    own.remove()
    own.removeAttribute('src')
    own.load()
  }
}

onMounted(() => {
  void draw()
  if (playing.value) run()
  else void look(start.value)
  tick()
})
onBeforeUnmount(() => {
  gone = true
  cancelAnimationFrame(frame)
  el.pause()
})
</script>

<style scoped>
.trim { display: flex; flex-direction: column; gap: var(--oc-space-2xs); }
.row { display: flex; align-items: center; gap: var(--oc-space-xs); }
.strip { position: relative; flex: 1; min-width: 0; height: 48px; border-radius: var(--oc-radius-control); background: var(--oc-bg-input); cursor: grab; touch-action: none; user-select: none; }
.strip.held { cursor: grabbing; }
.film { position: absolute; left: 12px; width: calc(100% - 24px); height: 100%; }
.out { position: absolute; top: 0; bottom: 0; background: color-mix(in srgb, var(--oc-bg-surface) 70%, transparent); pointer-events: none; }
.window { position: absolute; top: 0; bottom: 0; border: solid var(--oc-primary); border-width: 2px 0; pointer-events: none; }
.now { position: absolute; top: 2px; bottom: 2px; width: 2px; margin-left: -1px; background: var(--oc-knob-on); box-shadow: 0 0 2px rgb(0 0 0 / 0.6); pointer-events: none; }
.edge { position: absolute; top: 0; bottom: 0; width: 12px; background: var(--oc-primary); cursor: ew-resize; }
.edge.start { transform: translateX(-100%); border-radius: var(--oc-radius-control) 0 0 var(--oc-radius-control); }
.edge.end { border-radius: 0 var(--oc-radius-control) var(--oc-radius-control) 0; }
/* The grip. */
.edge::after { content: ''; position: absolute; inset: 0; width: 2px; height: 16px; margin: auto; border-radius: 1px; background: var(--oc-primary-fg); }
.times { display: flex; justify-content: space-between; padding-left: calc(28px + var(--oc-space-xs)); font-variant-numeric: tabular-nums; }
.picked { color: var(--oc-fg-default); }
</style>
