<template>
  <p class="small muted cd-hint">
    {{ t('holo.cdHint') }}
    <a role="button" tabindex="0" @click="s.view = 'carve'" @keydown.enter.prevent="s.view = 'carve'" @keydown.space.prevent="s.view = 'carve'">{{ t('holo.cdLink') }}</a>
  </p>
</template>

<script setup lang="ts">
// The way from the designer to the carve page, for a CD.
import { t } from '../i18n'
import { useStudio } from '../stores/studio'

const s = useStudio()
</script>

<style scoped>
.cd-hint { flex: none; line-height: 1.5; }
a { color: var(--oc-fg-accent); cursor: pointer; text-decoration: none; }
a:hover { text-decoration: underline; }
</style>
