import { nameOf, sizeCm, type Rating } from './catalog'
import { t } from './i18n'
import type { useStudio } from './stores/studio'
import type { DiscGeometryPreset } from './types'

/** The calibrations here for the disc in the drive, of the size the open design is made for, best first. */
export function fitsHere(s: ReturnType<typeof useStudio>) {
  const size = s.holo?.discSize()
  return s.fitting.filter((c) => size == null || sizeCm(c.preset) === size)
}

/** One calibration to pick, with what tells it from others of the same code. */
export function optionOf(p: DiscGeometryPreset, rating: Rating | null) {
  const more = [p.brand, rating ? t('burn.midRated', { score: rating.average.toFixed(1), n: rating.count }) : '']
  return { value: p.id, label: [nameOf(p), ...more].filter(Boolean).join('\u2003'), keywords: `${p.stamperCode} ${p.mediaId} ${p.brand ?? ''}` }
}

/** Why there is no calibration to work with yet: the user picks it in the title bar. */
export function pickReason(s: ReturnType<typeof useStudio>) {
  const n = fitsHere(s).length
  if (n > 1) return t('burn.pickByCode', { n })
  return t(s.presets.length ? 'burn.pick' : 'holo.needPreset')
}
