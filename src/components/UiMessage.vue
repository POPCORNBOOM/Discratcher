<template>
  <div class="message">
    <div>{{ sentenceOf(text) }}</div>
    <div v-if="detailOf(text)" class="small muted">{{ detailOf(text) }}</div>
  </div>
</template>

<script setup lang="ts">
import { detailOf, sentenceOf } from '../messages'

/** A message as `messages.ts` has it: the sentence, and the detail under it for a report. */
defineProps<{ text: string }>()
</script>

<style scoped>
.message { min-width: 0; overflow-wrap: anywhere; }
</style>
