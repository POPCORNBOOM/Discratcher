<template>
  <!-- One light: the lamp, and whose it is said before anything can be dragged; the eye is the viewer's, so it stands apart. -->
  <div class="light" @pointerenter="$emit('held', true)" @pointerleave="$emit('held', false)" @focusin="$emit('held', true)" @focusout="$emit('held', false)">
    <InspectorBlock :title="t(shared ? 'inspect.sharedLight' : 'holo.lighting')">
      <UiSegmented v-if="scoped" :model-value="light.own.value ? 'own' : 'design'" :options="scopes" :aria-label="t('inspect.lightScope')" @update:model-value="light.setOwn($event === 'own')" />
      <p v-if="note" class="small muted">{{ note }}</p>
      <div class="row">
        <UiSelect class="grow" :model-value="light.preset.value" :label="t('holo.lampPosition')" :options="presets" @update:model-value="light.setPreset" />
        <UiButton v-if="light.preset.value === 'custom'" icon-only variant="ghost" :icon="mdiContentSaveOutline" :aria-label="t('holo.saveLamp')" @click="startNaming" />
        <UiButton v-else-if="light.preset.value.startsWith('user:')" icon-only variant="ghost" :icon="mdiTrashCanOutline" :aria-label="t('holo.deleteLamp')" @click="light.forget" />
      </div>
      <UiSlider :model-value="light.lampAt.value.azimuthDeg" :label="t('holo.azimuth')" :min="0" :max="359" :step="1" :format="(v) => `${Math.round(v)}°`" @pointerdown="$emit('edit')" @update:model-value="light.setLamp({ azimuthDeg: $event })" />
      <UiSlider :model-value="light.lampAt.value.radiusMm" :label="t('holo.lampRadius')" :min="0" :max="LAMP_REACH_MM" :step="5" :format="cm" @pointerdown="$emit('edit')" @update:model-value="light.setLamp({ radiusMm: $event })" />
      <UiSlider :model-value="light.light.value.lampMm[2]" :label="t('holo.lampUp')" :min="LAMP_MIN_UP_MM" :max="LAMP_MAX_UP_MM" :step="5" :format="cm" @pointerdown="$emit('edit')" @update:model-value="light.setLamp({ upMm: $event })" />
    </InspectorBlock>
    <InspectorBlock :title="t('inspect.viewer')">
      <UiSlider :model-value="light.light.value.distanceMm" :label="t('holo.distance')" :min="150" :max="600" :step="10" :format="(v) => t('holo.distanceUnit', { n: Math.round(v) })" @pointerdown="$emit('edit')" @update:model-value="light.setDistance" />
    </InspectorBlock>
    <!-- On the page itself: a panel that slides would hold a dialog inside it. -->
    <Teleport to="body">
      <UiDialog v-if="naming" :title="t('holo.saveLamp')" @close="naming = false">
        <label class="field">
          <span class="small muted">{{ t('holo.lampName') }}</span>
          <input ref="nameField" v-model="name" class="text-input" maxlength="40" autocomplete="off" @keydown.enter.prevent="save" @keydown.escape="naming = false" />
        </label>
        <template #actions>
          <UiButton variant="ghost" @click="naming = false">{{ t('common.cancel') }}</UiButton>
          <UiButton variant="solid" :disabled="!name.trim()" @click="save">{{ t('common.save') }}</UiButton>
        </template>
      </UiDialog>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { mdiContentSaveOutline, mdiTrashCanOutline } from '@mdi/js'
import { computed, nextTick, ref } from 'vue'
import { LAMP_MAX_UP_MM, LAMP_MIN_UP_MM, LAMP_REACH_MM } from '../holo/constants'
import { namedLamps } from '../holo/lampMatch'
import type { SceneLight } from '../holo/sceneLight'
import { t } from '../i18n'
import InspectorBlock from './InspectorBlock.vue'
import UiButton from './UiButton.vue'
import UiDialog from './UiDialog.vue'
import UiSegmented from './UiSegmented.vue'
import UiSelect, { type UiSelectOption } from './UiSelect.vue'
import UiSlider from './UiSlider.vue'

const props = defineProps<{
  light: SceneLight
  /** The design's own light, set from the design. */
  shared: boolean
  /** How many groups the design has, and how many of them follow its light. */
  groups: number
  following: number
}>()
defineEmits<{
  edit: []
  /** The pointer or the keyboard is here: the lamp's cone shows on the disc. */
  held: [on: boolean]
}>()

/** With one group its light and the design's are the same thing, unless it was given its own. */
const scoped = computed(() => !props.shared && (props.groups > 1 || props.light.own.value))
const scopes = computed(() => [
  { value: 'design', label: t('inspect.lightDesign') },
  { value: 'own', label: t('inspect.lightOwn') },
])
/** Who else a change reaches, when that is not plain. */
const note = computed(() => {
  if (props.groups < 2) return ''
  if (props.shared) return props.following < props.groups ? t('inspect.lightFollowing', { n: props.following, of: props.groups }) : ''
  return props.light.own.value || props.following < 2 ? '' : t('inspect.lightReaches', { n: props.following })
})
const presets = computed<UiSelectOption[]>(() => [
  ...namedLamps().map((l) => ({ value: l.id, label: l.builtIn ? t(l.name) : l.name })),
  ...(props.light.preset.value === 'custom' ? [{ value: 'custom', label: t('holo.lampCustom') }] : []),
])
const cm = (x: number) => t('holo.cm', { n: Math.round(Math.abs(x) / 5) / 2 })

const naming = ref(false)
const name = ref('')
const nameField = ref<HTMLInputElement | null>(null)
function startNaming() {
  name.value = ''
  naming.value = true
  void nextTick(() => nameField.value?.focus())
}
function save() {
  const text = name.value.trim()
  if (!text) return
  props.light.save(text)
  naming.value = false
}
</script>

<style scoped>
/* The eye beside the lamp, nearer than other blocks are: the scope above is for both. */
.light { display: flex; flex-direction: column; gap: var(--oc-space-lg); }
.row > :not(.grow) { flex: none; }
</style>
