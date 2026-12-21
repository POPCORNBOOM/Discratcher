<template>
  <svg
    v-if="mark"
    class="version-mark"
    :viewBox="`0 0 ${mark.size} ${mark.size}`"
    :width="mark.size"
    :height="mark.size"
    shape-rendering="crispEdges"
    aria-hidden="true"
  >
    <path :d="mark.path" />
  </svg>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { encodeVersion } from '../versionMark'

const props = defineProps<{ version: string }>()
const mark = computed(() => encodeVersion(props.version))
</script>

<style scoped>
.version-mark {
  flex: none;
  padding: 3px;
  box-sizing: content-box;
  color: currentColor;
  opacity: 0.2;
}
.version-mark path {
  fill: currentColor;
}
</style>
