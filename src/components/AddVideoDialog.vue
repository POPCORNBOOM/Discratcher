<template>
  <UiDialog :title="t(was ? 'video.repick' : 'video.title')" @close="$emit('close')">
    <div ref="screen" class="screen">
      <UiMessage v-if="error" class="small field-error" :text="error" />
      <span v-else-if="!video" class="small muted">{{ t('video.opening') }}</span>
    </div>
    <VideoTrim v-if="video && clip" :video="video" :clip="clip" />
    <p class="small muted">{{ t('video.hint') }}</p>
    <template v-if="video && clip">
      <UiAdvanced>
        <UiSlider :model-value="frames" :label="t('video.frames')" :min="2" :max="MAX_ANIMATION_FRAMES" :step="1" :format="(n) => String(n)" @update:model-value="picked = $event" />
      </UiAdvanced>
    </template>
    <template #actions>
      <UiButton v-if="was" variant="ghost" @click="$emit('other')">{{ t('video.other') }}</UiButton>
      <UiButton variant="ghost" @click="$emit('close')">{{ t('common.cancel') }}</UiButton>
      <UiButton variant="solid" :disabled="!video" @click="add">{{ t(was ? 'video.use' : 'video.add') }}</UiButton>
    </template>
  </UiDialog>
</template>

<script setup lang="ts">
// Which part of a video becomes a tilt animation. The whole of it to begin with: adding it as it
// is takes one click.
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { MAX_ANIMATION_FRAMES } from '../holo/animation'
import { framesIn, MIN_CLIP_S, openVideo, park, type OpenVideo, type VideoClip } from '../holo/video'
import { t } from '../i18n'
import { worded } from '../messages'
import UiAdvanced from './UiAdvanced.vue'
import UiMessage from './UiMessage.vue'
import UiButton from './UiButton.vue'
import UiDialog from './UiDialog.vue'
import UiSlider from './UiSlider.vue'
import VideoTrim from './VideoTrim.vue'

const props = defineProps<{ path: string; /** The part it shows now, when another is to be picked. */ was?: VideoClip }>()
const emit = defineEmits<{ close: []; /** The video goes with it, still open: whoever takes it closes it. */ add: [video: OpenVideo, clip: VideoClip]; /** Another file is wanted in its place. */ other: [] }>()

const screen = ref<HTMLElement | null>(null)
const video = shallowRef<OpenVideo | null>(null)
const clip = ref<Omit<VideoClip, 'frames'> | null>(null)
/** As many frames as the user asks for; until then, as suit the part's length. */
const picked = ref<number | null>(props.was?.frames ?? null)
const frames = computed(() => picked.value ?? (clip.value ? framesIn(clip.value.endS - clip.value.startS) : 0))
const error = ref('')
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

function add() {
  const v = video.value
  if (!v || !clip.value) return
  // No longer this dialog's to close.
  video.value = null
  v.el.pause()
  park(v.el)
  emit('add', v, { ...clip.value, frames: frames.value })
}
</script>

<style scoped>
.screen { height: 220px; display: grid; place-items: center; overflow: hidden; background: var(--oc-bg-stage); border: 1px solid var(--oc-border-muted); border-radius: var(--oc-radius-control); }
.screen :deep(video) { max-width: 100%; max-height: 218px; }
</style>
