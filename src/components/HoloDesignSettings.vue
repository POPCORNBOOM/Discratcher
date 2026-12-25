<template>
  <InspectorBlock>
    <label class="field">
      <span>{{ t('holo.designName') }}</span>
      <input ref="nameField" class="text-input" :value="name" autocomplete="off" spellcheck="false" :aria-invalid="!!nameError || undefined" @input="nameError = ''" @change="takeName" @keydown.enter.prevent="blur" @keydown.escape.prevent="putBack($event, name)" />
      <span v-if="nameError" class="small field-error">{{ nameError }}</span>
    </label>
    <label class="field">
      <span>{{ t('inspect.description') }}</span>
      <input class="text-input" :value="scene.description ?? ''" maxlength="200" :placeholder="t('holo.addDescription')" autocomplete="off" @change="$emit('describe', ($event.target as HTMLInputElement).value.trim())" @keydown.enter.prevent="blur" @keydown.escape.prevent="putBack($event, scene.description ?? '')" />
    </label>
    <div class="row">
      <span class="grow">{{ t('holo.discSize') }}</span>
      <UiSegmented :model-value="String(sceneDiscSize(scene))" :options="SIZES" :aria-label="t('holo.discSize')" @update:model-value="$emit('size', $event === '8' ? 8 : 12)" />
    </div>
  </InspectorBlock>
</template>

<script setup lang="ts">
// The design itself: its name, a line about it and the disc it is for.
import { ref } from 'vue'
import type { DiscSizeCm } from '../holo/constants'
import { designNameError } from '../holo/designFolder'
import { sceneDiscSize, type HoloScene } from '../holo/scene'
import { t } from '../i18n'
import InspectorBlock from './InspectorBlock.vue'
import UiSegmented from './UiSegmented.vue'

const props = defineProps<{ name: string; scene: HoloScene }>()
const emit = defineEmits<{ name: [name: string]; describe: [text: string]; size: [cm: DiscSizeCm] }>()

const SIZES = [
  { value: '12', label: '12 cm' },
  { value: '8', label: '8 cm' },
]
const nameField = ref<HTMLInputElement | null>(null)
const nameError = ref('')
const blur = (e: Event) => (e.target as HTMLInputElement).blur()
function putBack(e: Event, was: string) {
  nameError.value = ''
  const field = e.target as HTMLInputElement
  field.value = was
  field.blur()
}
/** A name that cannot be used stays, with the reason under it; the design keeps the one it has. */
function takeName(e: Event) {
  const name = (e.target as HTMLInputElement).value.trim()
  nameError.value = designNameError(name)
  if (!nameError.value && name !== props.name) emit('name', name)
}
defineExpose({
  editName: () => {
    nameField.value?.focus()
    nameField.value?.select()
  },
})
</script>

<style scoped>
.field-error { color: var(--oc-fg-danger); }
</style>
