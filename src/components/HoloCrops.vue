<template>
  <InspectorBlock :title="t('holo.crops')">
    <template #actions>
      <span class="adds">
        <UiButton v-for="kind in KINDS" :key="kind" icon-only variant="ghost" :icon="CROP_ICONS[kind]" :aria-label="t(`inspect.addCrop.${kind}`)" @click="$emit('add', kind)" />
      </span>
    </template>
    <p v-if="!crops.length" class="small muted">{{ t('holo.cropNone') }}</p>
    <div v-else ref="list" class="list" role="listbox" :aria-label="t('holo.crops')">
      <div
        v-for="crop in crops"
        :key="crop.id"
        class="row"
        role="option"
        tabindex="0"
        :data-drag-id="crop.id"
        :aria-selected="picked === crop.id"
        :class="{ on: picked === crop.id, hidden: !crop.visible, dragging: drag.dragging.value.includes(crop.id) }"
        @pointerdown="drag.start($event, crop.id)"
        @pointermove="drag.move"
        @pointerup="drag.end"
        @pointercancel="drag.end"
        @click="!drag.swallowClick() && pick(crop.id)"
        @keydown="drag.key($event, crop.id)"
        @keydown.enter.self.prevent="pick(crop.id)"
        @keydown.space.self.prevent="pick(crop.id)"
        @keydown.delete.self.stop.prevent="$emit('delete', crop.id)"
      >
        <img v-if="crop.kind === 'mask' && thumbnails[crop.path]" class="mark thumb" :src="thumbnails[crop.path]" alt="" draggable="false" />
        <UiIcon v-else class="mark" :path="CROP_ICONS[crop.kind]" />
        <span class="grow ellipsis" :data-tooltip="cropLabel(crop)" data-tooltip-overflow>{{ cropLabel(crop) }}</span>
        <span v-if="crops.length > 1 || crop.mode === 'subtract'" class="value">{{ t(`holo.cropMode.${crop.mode}`) }}</span>
        <span class="tools" :class="{ kept: !crop.visible }">
          <UiButton icon-only variant="ghost" class="eye" :icon="crop.visible ? mdiEyeOutline : mdiEyeOffOutline" :aria-label="t(crop.visible ? 'holo.hide' : 'holo.show')" @click.stop="$emit('toggle', crop.id)" />
          <UiButton icon-only variant="ghost" :icon="mdiContentCopy" :aria-label="t('carve.duplicate')" @click.stop="$emit('duplicate', crop.id)" />
          <UiButton icon-only variant="ghost" :icon="mdiTrashCanOutline" :aria-label="t('holo.delete')" @click.stop="$emit('delete', crop.id)" />
        </span>
      </div>
    </div>
    <p v-if="crops.length > 1" class="small muted">{{ t('holo.cropOrderHint') }}</p>
    <!-- The picked crop's settings, here among the others: what it does depends on those before it. -->
    <div v-if="picked" ref="settings" class="settings"><slot /></div>
  </InspectorBlock>
</template>

<script setup lang="ts">
// Where on the disc a view group is seen: its crops, worked from the top down. The one picked is set
// in place, through the slot; picked again, it is let go.
import { mdiContentCopy, mdiEyeOffOutline, mdiEyeOutline, mdiTrashCanOutline } from '@mdi/js'
import { nextTick, onMounted, ref, watch } from 'vue'
import { CROP_ICONS, cropLabel } from '../holo/cropWords'
import { useListDrag } from '../holo/listDrag'
import type { CropKind, HoloCrop } from '../holo/scene'
import { t } from '../i18n'
import InspectorBlock from './InspectorBlock.vue'
import UiButton from './UiButton.vue'
import UiIcon from './UiIcon.vue'

const props = defineProps<{
  crops: HoloCrop[]
  picked: string | null
  /** By path. */
  thumbnails: Record<string, string>
  /** `useSceneHistory`'s: a drag is one step. */
  history: { begin: () => void; finish: (changed: boolean) => void }
}>()
const emit = defineEmits<{
  pick: [id: string | null]
  add: [kind: CropKind]
  toggle: [id: string]
  duplicate: [id: string]
  delete: [id: string]
  /** The held crops go to the place `to`, `id` among them (`placedGroup`). */
  place: [ids: string[], id: string, to: number]
}>()

const KINDS: CropKind[] = ['sector', 'polygon', 'circle', 'mask']
const pick = (id: string) => emit('pick', id === props.picked ? null : id)

const list = ref<HTMLElement | null>(null)
const drag = useListDrag({
  list,
  ids: () => props.crops.map((c) => c.id),
  place: (ids, id, to) => emit('place', ids, id, to),
  begin: () => props.history.begin(),
  finish: (changed) => props.history.finish(changed),
})
// Picked by its outline on the disc, it may be scrolled off here: its settings are brought up, and its row if both fit.
const settings = ref<HTMLElement | null>(null)
async function reveal() {
  // The inspector first goes to its top for another group.
  await nextTick()
  settings.value?.scrollIntoView({ block: 'nearest' })
  list.value?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
}
onMounted(reveal)
watch(() => props.picked, reveal, { flush: 'post' })
</script>

<style scoped src="./listRow.css"></style>
<style scoped>
.adds { display: flex; }
.list { position: relative; display: flex; flex-direction: column; gap: 1px; margin: 0 calc(-1 * var(--oc-space-xs)); }
.row { padding-right: 0; }
.row.dragging { z-index: 1; cursor: grabbing; background: var(--oc-bg-raised); box-shadow: inset 0 0 0 1px var(--oc-accent), var(--oc-shadow-md); }
.settings { margin-top: var(--oc-space-2xs); }
</style>
