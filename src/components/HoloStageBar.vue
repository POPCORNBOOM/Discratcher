<template>
  <header class="stage-bar">
    <div class="line">
      <UiSegmented v-model="tab" class="mode-seg" data-tutorial="holo.tabs" :options="tabs" :data-tooltip="t('holo.toggleViewKey')" />
      <span class="grow" />
      <div class="toolbar" role="toolbar" :aria-label="t('stage.history')">
        <UiButton icon-only variant="ghost" :icon="mdiUndo" :disabled="!canUndo" :aria-label="t('holo.undo')" :data-tooltip="`${t('holo.undo')} (${MOD}Z)`" @click="$emit('do', 'undo')" />
        <UiButton icon-only variant="ghost" :icon="mdiRedo" :disabled="!canRedo" :aria-label="t('holo.redo')" :data-tooltip="`${t('holo.redo')} (⇧${MOD}Z)`" @click="$emit('do', 'redo')" />
      </div>
      <div class="toolbar" role="toolbar" :aria-label="t('stage.file')">
        <UiButton v-for="f in FILE" :key="f.does" icon-only variant="ghost" :icon="f.icon" :disabled="f.does === 'render' && !canRender" :aria-label="t(f.label)" :data-tooltip="f.key ? `${t(f.label)} (${MOD}${f.key})` : t(f.label)" @click="$emit('do', f.does)" />
      </div>
    </div>
    <Transition name="bar" mode="out-in">
      <div v-if="shown === 'edit'" class="line">
        <span class="grow" />
        <div class="toolbar" role="toolbar" :aria-label="t('stage.tools')">
          <UiButton v-for="g in GIZMOS" :key="g.mode" icon-only :variant="mode === g.mode ? 'soft' : 'ghost'" :icon="g.icon" :aria-label="t(g.label)" :aria-pressed="mode === g.mode" @click="mode = g.mode" />
          <span class="sep" aria-hidden="true" />
          <UiButton icon-only :variant="snap ? 'soft' : 'ghost'" :icon="mdiGrid" :aria-label="t('holo.snap')" :aria-pressed="snap" @click="snap = !snap" />
        </div>
        <!-- How the disc is looked at here: none of it is saved with the design. -->
        <div class="toolbar" role="toolbar" :aria-label="t('stage.view')">
          <UiButton icon-only :variant="isolate ? 'soft' : 'ghost'" :icon="mdiImageFilterCenterFocus" :aria-label="t('holo.isolate')" :aria-pressed="isolate" :data-tooltip="`${t('holo.isolate')} (H)`" @click="isolate = !isolate" />
          <UiButton icon-only :variant="eye ? 'soft' : 'ghost'" :icon="mdiWebcam" :aria-label="t('holo.showEye')" :aria-pressed="eye" @click="eye = !eye" />
          <UiButton icon-only variant="ghost" :icon="mdiCrosshairsGps" :disabled="!canFocus" :aria-label="t('holo.focus')" @click="$emit('do', 'focus')" />
          <UiButton icon-only variant="ghost" :icon="mdiRestore" :aria-label="t('holo.resetCamera')" @click="$emit('do', 'resetCamera')" />
          <slot name="view" />
        </div>
      </div>
      <div v-else class="line">
        <span class="grow" />
        <div class="toolbar"><span class="mono muted small said">{{ readout }}</span></div>
      </div>
    </Transition>
  </header>
</template>

<script lang="ts">
import { mdiAxisArrow, mdiCursorMove, mdiResize, mdiRotateOrbit } from '@mdi/js'
import type { GizmoMode } from './HoloViewport3D.vue'

/** The disc's tools, each with its key. */
export const GIZMOS: { mode: GizmoMode; icon: string; label: string; key: string }[] = [
  { mode: 'all', icon: mdiAxisArrow, label: 'holo.transformAll', key: 'q' },
  { mode: 'translate', icon: mdiCursorMove, label: 'holo.move', key: 'w' },
  { mode: 'rotate', icon: mdiRotateOrbit, label: 'holo.rotate', key: 'e' },
  { mode: 'scale', icon: mdiResize, label: 'holo.scaleTool', key: 'r' },
]
export type StageAction = 'undo' | 'redo' | 'close' | 'open' | 'save' | 'template' | 'render' | 'submit' | 'focus' | 'resetCamera'
</script>

<script setup lang="ts">
// Over the disc: edit or preview, what is done with the design as a file, and the tools and views
// of the edit side, each kind of thing in a bar of its own.
import { mdiCameraOutline, mdiCloseBoxOutline, mdiContentSaveOutline, mdiCrosshairsGps, mdiEarthArrowUp, mdiFolderOpenOutline, mdiGrid, mdiImageFilterCenterFocus, mdiRedo, mdiRestore, mdiShapePlusOutline, mdiUndo, mdiWebcam } from '@mdi/js'
import { computed } from 'vue'
import { t } from '../i18n'
import UiButton from './UiButton.vue'
import UiSegmented from './UiSegmented.vue'

type Tab = 'edit' | 'preview'
defineProps<{
  /** The view on screen, which may lag the tab. */
  shown: Tab
  canUndo: boolean
  canRedo: boolean
  canRender: boolean
  canFocus: boolean
  /** The turn and tilt the preview shows. */
  readout: string
}>()
defineEmits<{ do: [action: StageAction] }>()
const tab = defineModel<Tab>('tab', { required: true })
const mode = defineModel<GizmoMode>('mode', { required: true })
const snap = defineModel<boolean>('snap', { required: true })
const isolate = defineModel<boolean>('isolate', { required: true })
const eye = defineModel<boolean>('eye', { required: true })

const MOD = navigator.userAgent.includes('Mac') ? '⌘' : 'Ctrl+'
const FILE: { does: StageAction; icon: string; label: string; key?: string }[] = [
  { does: 'open', icon: mdiFolderOpenOutline, label: 'holo.openDesign', key: 'O' },
  { does: 'save', icon: mdiContentSaveOutline, label: 'holo.saveDesign', key: 'S' },
  { does: 'template', icon: mdiShapePlusOutline, label: 'holo.saveAsTemplate' },
  { does: 'render', icon: mdiCameraOutline, label: 'render.title' },
  { does: 'submit', icon: mdiEarthArrowUp, label: 'holo.submitTemplate' },
  { does: 'close', icon: mdiCloseBoxOutline, label: 'holo.closeDesign' },
]
const tabs = computed(() => [
  { value: 'edit', label: t('holo.modeEdit') },
  { value: 'preview', label: t('holo.modePreview') },
])
</script>

<style scoped>
.stage-bar { display: flex; flex-direction: column; gap: var(--oc-space-sm); pointer-events: none; }
.line { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: var(--oc-space-sm); }
.line > :not(.grow) { pointer-events: auto; }
.mode-seg { width: 148px; }
.toolbar { display: flex; align-items: center; gap: 2px; padding: 2px; border-radius: var(--oc-radius-control); background: var(--oc-bg-glass); box-shadow: var(--oc-glass-edge); backdrop-filter: blur(var(--oc-glass-blur)); }
.said { padding: 0 var(--oc-space-xs); line-height: var(--oc-size-md); }
.sep { width: 1px; height: 16px; margin: 0 var(--oc-space-2xs); background: var(--oc-border-muted); }
.bar-enter-active, .bar-leave-active { transition: opacity 120ms var(--oc-ease), transform 120ms var(--oc-ease); }
.bar-enter-from, .bar-leave-to { opacity: 0; transform: translateY(-2px); }
@media (prefers-reduced-motion: reduce) { .bar-enter-active, .bar-leave-active { transition: none; } }
</style>
