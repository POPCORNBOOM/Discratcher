<template>
  <Teleport to="body">
    <div class="drive-debug mono" aria-hidden="true">
      <dl v-for="(rows, i) in columns" :key="i">
        <template v-for="[name, value] in rows" :key="name"><dt>{{ t(name) }}</dt><dd>{{ value }}</dd></template>
      </dl>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
// What the app knows of the drive and its disc, each on a line of its own since each can change
// without the others. It only shows what is known and never asks the drive. "-" is for what does
// not apply now, `debug.unknown` for what the drive would not say.
import { computed } from 'vue'
import { burnSpeeds, canBurn } from '../disc'
import { t } from '../i18n'
import { useStudio } from '../stores/studio'

const s = useStudio()
/** Read as soon as a written disc is in, except during a job: nothing known without one is a check that failed. */
const contents = () => {
  const held = s.calibration?.found() ?? (s.job ? 'unread' : 'failed')
  return held === 'none' || held === 'unsupported' ? '-' : t(`debug.contents.${held}`)
}
const columns = computed<[string, string][][]>(() => {
  const d = s.drive
  const disc = d?.mediaPresent && !d.probing ? d : null
  const sectors = (n?: number) => (n ? t('debug.sectors', { n }) : t('debug.unknown'))
  const state = s.driveStuck ? 'stuck' : s.driveBusy ? 'busy' : !d ? 'none' : d.probing ? 'probing' : 'ready'
  return [
    [
      ['debug.drive', d ? `${d.vendor} ${d.product} ${d.revision}` : '-'],
      ['debug.state', t(`debug.${state}`)],
      ['debug.job', s.job || t('debug.idle')],
      ['debug.disc', disc ? disc.mediaType : d && !d.probing ? t('debug.noDisc') : '-'],
    ],
    [
      ['debug.use', disc && disc.disc !== 'none' ? t(`debug.use.${disc.disc}`) : '-'],
      ['debug.contents', disc?.disc === 'written' || disc?.disc === 'erasable' ? contents() : '-'],
      ['debug.capacity', disc ? sectors(disc.totalSectors) : '-'],
      ['debug.image', canBurn(disc) ? sectors(disc?.imageSectors) : '-'],
    ],
    [
      ['debug.speeds', burnSpeeds(disc).map((x) => `${x}x`).join(' ') || (canBurn(disc) ? t('debug.unknown') : '-')],
      ['debug.mid', disc ? disc.mediaId || t('debug.unknown') : '-'],
      ['debug.discId', disc ? disc.discId || t('debug.unknown') : '-'],
    ],
  ]
})
</script>

<style scoped>
/* Over everything, dialogs too, in the reverse of whatever is behind it: white, taken as a difference. */
.drive-debug { position: fixed; z-index: 2147483647; left: calc(var(--oc-rail-width) + var(--oc-space-sm)); bottom: var(--oc-space-sm); display: flex; align-items: flex-start; gap: var(--oc-space-lg); color: #fff; mix-blend-mode: difference; font-size: 11px; line-height: 1.5; white-space: nowrap; pointer-events: none; }
dl { margin: 0; display: grid; grid-template-columns: auto auto; gap: 0 var(--oc-space-sm); }
dd { margin: 0; }
</style>
