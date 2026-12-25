<template>
  <div ref="root" class="tree" role="tree" aria-multiselectable="true" :aria-label="t('tree.label')" :class="{ refused: drag.mark.refused }" @keydown="onKey">
    <div class="row design" role="treeitem" aria-level="1" aria-expanded="true" v-bind="rowOf({ kind: 'design' })" :data-tooltip="folder ?? undefined" @click="pick({ kind: 'design' }, $event)" @dblclick="$emit('rename')">
      <UiIcon class="mark" :path="mdiDisc" />
      <span class="grow ellipsis">{{ name }}</span>
      <span v-if="dirty" class="small unsaved">{{ t('carve.unsaved') }}</span>
    </div>

    <div role="none" data-tutorial="holo.positions">
      <div v-for="(q, n) in scene.positions" :key="q.id" class="block" role="none" :data-block="q.id" :class="{ into: drag.mark.into === q.id, dragging: drag.dragging.value.includes(q.id) }">
        <div class="row group" role="treeitem" aria-level="2" :aria-expanded="!folded.has(q.id)" v-bind="rowOf({ kind: 'group', id: q.id }, q.id)" :class="{ shown: q.id === selected.groupId, within: q.id === selected.groupId && selected.kind === 'crop' }" @click="pick({ kind: 'group', id: q.id }, $event)">
          <button type="button" class="fold" tabindex="-1" :aria-label="t(folded.has(q.id) ? 'tree.unfold' : 'tree.fold')" @click.stop="fold(q.id)">
            <UiIcon :path="mdiChevronRight" :size="14" :class="{ on: !folded.has(q.id) }" />
          </button>
          <span class="grow ellipsis">{{ t('tree.group', { n: n + 1 }) }}</span>
          <span class="tools">
            <UiButton icon-only variant="ghost" tabindex="-1" :icon="mdiContentCopy" :disabled="scene.positions.length >= maxGroups" :aria-label="t('holo.duplicatePosition')" @click.stop="$emit('duplicate', 'group', [q.id])" />
            <UiButton icon-only variant="ghost" tabindex="-1" :icon="mdiTrashCanOutline" :disabled="scene.positions.length < 2" :aria-label="t('holo.removePosition')" @click.stop="$emit('delete', 'group', [q.id])" />
          </span>
          <!-- A sign that only part of the disc is its, not a button. -->
          <span v-if="croppedBy(q)" class="cropped" role="img" :aria-label="croppedBy(q)" :data-tooltip="croppedBy(q)"><UiIcon :path="mdiContentCut" :size="13" /></span>
          <span v-if="q.spin || scene.positions.length > 1" class="value">{{ q.spin ? t('holo.positionSpin') : `${Math.round(q.phiDeg)}°` }}</span>
          <span class="add" :data-tutorial="q.id === selected.groupId && q.items.length ? 'holo.add' : undefined"><UiMenuButton :icon="mdiPlus" :label="t('tree.add')" :actions="menuOf(q)" /></span>
        </div>

        <template v-if="!folded.has(q.id)">
          <div
            v-for="item in q.items"
            :key="item.id"
            class="row leaf"
            role="treeitem"
            aria-level="3"
            v-bind="rowOf({ kind: 'item', id: item.id }, q.id)"
            :class="{ hidden: isModel(item) && !item.visible }"
            @click="pick({ kind: 'item', id: item.id }, $event)"
          >
            <img v-if="isPicture(item) && !item.text && thumbnails[item.path]" class="mark thumb" :src="thumbnails[item.path]" alt="" />
            <UiIcon v-else class="mark" :path="isModel(item) ? mdiCubeOutline : item.text ? mdiFormatText : mdiImageOutline" />
            <span class="grow ellipsis" :data-tooltip="item.name" data-tooltip-overflow>{{ item.name }}</span>
            <span v-if="isPicture(item) && isAnimation(item)" class="value">{{ t('tree.frames', { n: framesOf(item).length }) }}</span>
            <span class="tools" :class="{ kept: isModel(item) && !item.visible }">
              <UiButton v-if="isModel(item)" icon-only variant="ghost" tabindex="-1" class="eye" :icon="item.visible ? mdiEyeOutline : mdiEyeOffOutline" :aria-label="t(item.visible ? 'holo.hide' : 'holo.show')" @click.stop="$emit('toggle', together('item', item.id), !item.visible)" />
              <UiButton icon-only variant="ghost" tabindex="-1" :icon="mdiContentCopy" :aria-label="t('carve.duplicate')" @click.stop="$emit('duplicate', 'item', together('item', item.id))" />
              <UiButton icon-only variant="ghost" tabindex="-1" :icon="mdiTrashCanOutline" :aria-label="t('holo.delete')" @click.stop="$emit('delete', 'item', together('item', item.id))" />
            </span>
          </div>

          <!-- Nothing to show yet: what can be added stands here in words, one click away. -->
          <div v-if="!q.items.length" class="empty" role="none" :data-tutorial="q.id === selected.groupId ? 'holo.add' : undefined">
            <UiButton v-for="a in contentOf(q)" :key="a.kind" :icon="a.icon" :disabled="a.disabled" @click="$emit('add', a.kind, q.id)">{{ t(a.title) }}</UiButton>
          </div>
        </template>
      </div>
    </div>

    <UiButton class="more" variant="ghost" :icon="mdiPlus" :disabled="scene.positions.length >= maxGroups" @click="$emit('addGroup')">{{ t('tree.addGroup') }}</UiButton>
    <div v-if="drag.mark.top !== null" class="line" :style="{ top: `${drag.mark.top}px` }" />
  </div>
</template>

<script setup lang="ts">
// The design as a tree: the design, its view groups, and what each shows. It says what was clicked,
// dragged and pressed; the page does it. Crops say where a group is seen, not what it shows, so they
// are the group's settings (`HoloCrops`) and only a sign here.
import { mdiChevronRight, mdiContentCopy, mdiContentCut, mdiCubeOutline, mdiDisc, mdiEyeOffOutline, mdiEyeOutline, mdiFormatText, mdiImageOutline, mdiPlus, mdiTrashCanOutline, mdiVideoOutline } from '@mdi/js'
import { nextTick, reactive, ref, watch } from 'vue'
import { framesOf, isAnimation } from '../holo/animation'
import { cropLabel } from '../holo/cropWords'
import { isModel, isPicture, type HoloPosition, type HoloScene } from '../holo/scene'
import type { Selected, Target } from '../holo/selection'
import { useTreeDrag } from '../holo/treeDrag'
import { canLand, stepFrom, type Landing, type Lane } from '../holo/treeMoves'
import { t } from '../i18n'
import UiButton from './UiButton.vue'
import UiIcon from './UiIcon.vue'
import UiMenuButton, { type MenuItem } from './UiMenuButton.vue'

export type AddKind = 'picture' | 'model' | 'video' | 'text'

const props = defineProps<{
  scene: HoloScene
  name: string
  /** The design's folder, once it has one. */
  folder: string | null
  dirty: boolean
  selected: Selected
  /** By path. */
  thumbnails: Record<string, string>
  /** A model is being read: another waits. */
  loading: boolean
  maxGroups: number
}>()
const emit = defineEmits<{
  pick: [to: Target, e?: MouseEvent | KeyboardEvent]
  add: [kind: AddKind, groupId: string]
  addGroup: []
  /** Models shown or hidden, all as the one clicked turns. */
  toggle: [ids: string[], visible: boolean]
  duplicate: [lane: Lane, ids: string[]]
  delete: [lane: Lane, ids: string[]]
  move: [ids: string[], to: Landing]
  /** The design's name is wanted for editing. */
  rename: []
}>()

const root = ref<HTMLElement | null>(null)

// ---- Rows ----
type Row = { kind: 'design' } | { kind: Lane; id: string }
const pickedOf = (lane: Lane): string[] => {
  const s = props.selected
  return lane === 'item' ? s.items : s.kind === 'group' ? s.groups : []
}
/** What a row's own buttons and a drag act on: every picked row when it is one of them, in tree order, else itself. */
function together(lane: Lane, id: string): string[] {
  const picked = pickedOf(lane)
  if (!picked.includes(id)) return [id]
  const order = props.scene.positions.flatMap((q) => [q.id, ...q.items.map((i) => i.id)])
  return [...picked].sort((a, b) => order.indexOf(a) - order.indexOf(b))
}

const drag = useTreeDrag({
  root,
  group: together,
  allowed: (ids, to) => canLand(props.scene, ids, to),
  drop: (ids, to) => emit('move', ids, to),
})

const isLead = (to: Row) => {
  const s = props.selected
  // A crop has no row: its group's stands for it.
  if (to.kind !== (s.kind === 'crop' ? 'group' : s.kind)) return false
  return to.kind === 'design' || to.id === (to.kind === 'group' ? s.groupId : s.items[0])
}
/** What every row carries: its place, whether it is picked, and being dragged. The lead alone is in the tab order. */
function rowOf(to: Row, group?: string) {
  const lead = isLead(to)
  if (to.kind === 'design') return { 'aria-selected': lead, tabindex: lead ? 0 : -1, 'data-row': 'design', class: { on: lead } }
  const { kind, id } = to
  const on = pickedOf(kind).includes(id)
  return {
    'data-row': id, 'data-kind': kind, 'data-id': id, 'data-group': group, tabindex: lead ? 0 : -1,
    'aria-selected': on,
    class: { on, lead: lead && pickedOf(kind).length > 1, dragging: drag.dragging.value.includes(id) },
    onPointerdown: (e: PointerEvent) => drag.start(e, kind, id),
    onPointermove: drag.move,
    onPointerup: drag.end,
    onPointercancel: drag.end,
  }
}
const pick = (to: Row, e: MouseEvent) => {
  if (!drag.swallowClick()) emit('pick', to, e)
}

// ---- Adding ----
const CONTENT = [
  { kind: 'picture', icon: mdiImageOutline, title: 'tree.picture', still: true },
  { kind: 'model', icon: mdiCubeOutline, title: 'tree.model', still: false },
  { kind: 'video', icon: mdiVideoOutline, title: 'tree.video', still: false },
  { kind: 'text', icon: mdiFormatText, title: 'tree.text', still: true },
] as const
/** A group at every angle holds still pictures only. */
const contentOf = (q: HoloPosition) => CONTENT.filter((c) => c.still || !q.spin).map((c) => ({ ...c, disabled: c.kind === 'model' && props.loading }))
const menuOf = (q: HoloPosition): MenuItem[] => contentOf(q).map((c) => ({ key: c.kind, title: t(c.title), icon: c.icon, disabled: c.disabled, run: () => emit('add', c.kind, q.id) }))
/** The crops in force, in words; empty when the group has the whole disc. */
function croppedBy(q: HoloPosition): string {
  const on = q.crops.filter((c) => c.visible)
  return on.length ? t('tree.cropped', { crops: on.map((c) => (c.mode === 'subtract' ? `${t('holo.cropMode.subtract')} ${cropLabel(c)}` : cropLabel(c))).join('\n') }) : ''
}

// ---- Folding ----
const folded = reactive(new Set<string>())
/** A group folded over what is selected in it is selected itself, so the selection is never out of sight. */
function fold(id: string) {
  if (folded.delete(id)) return
  folded.add(id)
  if (props.selected.groupId === id && props.selected.kind !== 'design') emit('pick', { kind: 'group', id })
}
const leadRow = () => root.value?.querySelector<HTMLElement>('[role="treeitem"][tabindex="0"]') ?? null
// Picked on the disc or by an assistant, it may be folded away or scrolled off.
watch(
  () => [props.selected.kind, props.selected.groupId, props.selected.items[0]],
  async ([kind, group]) => {
    if (kind === 'item') folded.delete(group!)
    await nextTick()
    leadRow()?.scrollIntoView({ block: 'nearest' })
  },
)

// ---- Keyboard ----
const targetOf = (el: HTMLElement): Row => (el.dataset.kind ? { kind: el.dataset.kind as Lane, id: el.dataset.id! } : { kind: 'design' })
async function onKey(e: KeyboardEvent) {
  const el = e.target as HTMLElement
  if (el.getAttribute('role') !== 'treeitem') return
  const at = targetOf(el)
  const rows = [...root.value!.querySelectorAll<HTMLElement>('[role="treeitem"]')]
  const i = rows.indexOf(el)
  const go = (row: HTMLElement | undefined) => {
    if (!row) return
    row.focus()
    emit('pick', targetOf(row), e.shiftKey ? e : undefined)
  }
  if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
    const by = e.key === 'ArrowUp' ? -1 : 1
    if (!e.altKey) go(rows[i + by])
    else if (at.kind !== 'design') {
      const ids = together(at.kind, at.id)
      const to = stepFrom(props.scene, at.kind, ids, by)
      if (to) emit('move', ids, to)
      await nextTick()
      leadRow()?.focus()
    }
  } else if (e.key === 'Home') go(rows[0])
  else if (e.key === 'End') go(rows[rows.length - 1])
  else if (e.key === 'ArrowLeft') {
    if (at.kind === 'group' && !folded.has(at.id)) fold(at.id)
    else if (at.kind !== 'design') go(rows.find((r) => (at.kind === 'group' ? r.dataset.row === 'design' : r.dataset.id === el.dataset.group)))
  } else if (e.key === 'ArrowRight') {
    if (at.kind === 'group' && folded.has(at.id)) fold(at.id)
    else if (at.kind === 'group' ? rows[i + 1]?.dataset.group === at.id && rows[i + 1].dataset.kind !== 'group' : at.kind === 'design') go(rows[i + 1])
  } else if (e.key === 'F2' || e.key === 'Enter') {
    if (at.kind !== 'design') return
    emit('rename')
  } else if ((e.key === 'Delete' || e.key === 'Backspace') && at.kind !== 'design' && pickedOf(at.kind).includes(at.id)) {
    // Here a whole group can go too: elsewhere a key only deletes what is in one.
    emit('delete', at.kind, together(at.kind, at.id))
    await nextTick()
    leadRow()?.focus()
  } else return
  e.preventDefault()
  e.stopPropagation()
}

defineExpose({
  /** For the guided tour: the shown group open, its add buttons in sight. */
  reveal: async () => {
    folded.delete(props.selected.groupId)
    await nextTick()
    root.value?.querySelector('[data-tutorial="holo.add"]')?.scrollIntoView({ block: 'nearest' })
  },
})
</script>

<style scoped src="./listRow.css"></style>
<style scoped>
.tree { position: relative; min-height: 0; overflow-y: auto; overscroll-behavior: contain; display: flex; flex-direction: column; gap: 2px; padding: var(--oc-space-xs); }
.tree.refused { cursor: no-drop; }
.row.lead { box-shadow: inset 0 0 0 1px var(--oc-accent); }
.refused .row { cursor: no-drop; }
.design { flex: none; font-weight: 600; }
.unsaved { flex: none; font-weight: 400; color: var(--oc-fg-warning); }
/* A group and what it holds are one block, further from the next than its own rows are from each other. */
.block { display: flex; flex-direction: column; gap: 1px; margin-top: var(--oc-space-sm); border-radius: var(--oc-radius-control); }
.block.into { box-shadow: inset 0 0 0 1px var(--oc-accent); }
.block.dragging, .row.dragging { opacity: 0.45; }
.group { font-weight: 500; padding-right: 0; }
/* The group the disc shows, when something else is selected. */
.group.shown:not(.on) { color: var(--oc-fg-accent); }
/* One of its crops is being set: ringed, not filled as when it is selected itself. */
.group.within { box-shadow: inset 0 0 0 1px var(--oc-accent); }
.group.within:focus-visible { box-shadow: var(--oc-focus-ring); }
.cropped { flex: none; display: grid; color: var(--oc-fg-muted); }
.within > .cropped { color: var(--oc-fg-accent); }
.fold { flex: none; width: 20px; height: 20px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 4px; background: transparent; color: var(--oc-fg-muted); }
.fold:hover { color: var(--oc-fg-default); background: var(--oc-bg-hover); }
.fold svg { transition: transform var(--oc-duration) var(--oc-ease); }
.fold svg.on { transform: rotate(90deg); }
.leaf { padding-left: 32px; padding-right: 0; }
.add { flex: none; display: flex; }
.empty { display: grid; grid-template-columns: 1fr 1fr; gap: var(--oc-space-xs); padding: var(--oc-space-2xs) var(--oc-space-xs) var(--oc-space-2xs) 32px; }
.empty > * { justify-content: flex-start; padding: 0 var(--oc-space-sm); }
.more { align-self: stretch; flex: none; justify-content: flex-start; margin-top: var(--oc-space-sm); padding: 0 var(--oc-space-sm); color: var(--oc-fg-muted); font-weight: 500; }
.line { position: absolute; z-index: 1; left: 32px; right: var(--oc-space-xs); height: 2px; margin-top: -1px; border-radius: 1px; background: var(--oc-accent); pointer-events: none; }
@media (prefers-reduced-motion: reduce) { .fold svg { transition: none; } }
</style>
