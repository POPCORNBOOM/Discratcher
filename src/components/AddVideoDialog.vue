<template>
  <UiDialog :title="t(was ? 'video.repick' : 'video.title')" @close="$emit('close')">
    <div ref="screen" class="screen">
      <UiMessage v-if="error && !video" class="small field-error" :text="error" />
      <span v-else-if="!video" class="small muted">{{ t('video.opening') }}</span>
    </div>
    <VideoTrim v-if="video && clip" :inert="taking" :video="video" :clip="clip" :still="taking" />
    <UiMessage v-if="error && video" class="small field-error" :text="error" />
    <p class="small muted">{{ t('video.hint') }}</p>
    <template v-if="video && clip">
      <UiAdvanced :inert="taking">
        <UiSlider :model-value="frames" :label="t('video.frames')" :min="2" :max="MAX_ANIMATION_FRAMES" :step="1" :format="(n) => String(n)" @update:model-value="picked = $event" />
      </UiAdvanced>
    </template>
    <template #actions>
      <UiButton v-if="was" variant="ghost" :disabled="taking" @click="$emit('other')">{{ t('video.other') }}</UiButton>
      <UiButton variant="ghost" @click="$emit('close')">{{ t('common.cancel') }}</UiButton>
      <UiButton v-if="taking" class="count" variant="solid" busy :aria-label="t('video.taking')">{{ taken }} / {{ frames }}</UiButton>
      <UiButton v-else variant="solid" :disabled="!video" @click="add">{{ t(was ? 'video.use' : 'video.add') }}</UiButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
// Which part of a video becomes a tilt animation. The whole of it to begin with: adding it as it
// is takes one click. The frames are taken here and not on the process page: it is a matter of seconds.
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { CANCELLED } from '../api'
import { MAX_ANIMATION_FRAMES } from '../holo/animation'
import { framesIn, MIN_CLIP_S, openVideo, type OpenVideo, type VideoClip } from '../holo/video'
import { t } from '../i18n'
import { worded } from '../messages'
import UiAdvanced from './UiAdvanced.vue'
import UiMessage from './UiMessage.vue'
import UiButton from './UiButton.vue'
import UiDialog from './UiDialog.vue'
import UiSlider from './UiSlider.vue'
import VideoTrim from './VideoTrim.vue'

const props = defineProps<{
  path: string
  /** The part it shows now, when another is to be picked. */
  was?: VideoClip
  /** Puts the part in the design, then takes this dialog away. `going` is told of each frame, and throws once the dialog is gone. */
  take: (video: OpenVideo, clip: VideoClip, going: (done: number) => void) => Promise<void>
}>()
defineEmits<{ close: []; /** Another file is wanted in its place. */ other: [] }>()

const screen = ref<HTMLElement | null>(null)
const video = shallowRef<OpenVideo | null>(null)
const clip = ref<Omit<VideoClip, 'frames'> | null>(null)
/** As many frames as the user asks for; until then, as suit the part's length. */
const picked = ref<number | null>(props.was?.frames ?? null)
const frames = computed(() => picked.value ?? (clip.value ? framesIn(clip.value.endS - clip.value.startS) : 0))
const error = ref('')
const taking = ref(false)
/** Frames taken so far. */
const taken = ref(0)
let gone = false

onMounted(async () => {
  try {
    const v = await openVideo(props.path)
    if (gone) return v.close()
    video.value = v
    const all = Math.max(MIN_CLIP_S, Math.floor(v.durationS * 100) / 100)
    // Another file may be shorter.
    clip.value = props.was && props.was.endS <= all ? { startS: props.was.startS, endS: props.was.endS } : { startS: 0, endS: all }
    v.el.style.cssText = ''
    screen.value?.append(v.el)
  } catch (e) {
    error.value = worded(e)
  }
})
onBeforeUnmount(() => {
  gone = true
  video.value?.close()
})

async function add() {
  if (!video.value || !clip.value || taking.value) return
  error.value = ''
  taken.value = 0
  taking.value = true
  try {
    await props.take(video.value, { ...clip.value, frames: frames.value }, (done) => {
      if (gone) throw CANCELLED
      taken.value = done
    })
  } catch (e) {
    if (!gone) error.value = worded(e)
  } finally {
    taking.value = false
  }
}
</script>

<style scoped>
.screen { height: 220px; display: grid; place-items: center; overflow: hidden; background: var(--oc-bg-stage); border: 1px solid var(--oc-border-muted); border-radius: var(--oc-radius-control); }
.screen :deep(video) { max-width: 100%; max-height: 218px; }
.field-error { color: var(--oc-fg-error); }
.count { font-variant-numeric: tabular-nums; }
</style>
