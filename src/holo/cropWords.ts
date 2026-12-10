// How a crop shape is named and pictured in the list and its settings.
import { mdiCircleOutline, mdiCircleSlice2, mdiImageFilterBlackWhite, mdiPentagonOutline } from '@mdi/js'
import { t } from '../i18n'
import type { CropKind, CropSide, HoloCrop } from './scene'

export const CROP_ICONS: Record<CropKind, string> = {
  sector: mdiCircleSlice2,
  polygon: mdiPentagonOutline,
  circle: mdiCircleOutline,
  mask: mdiImageFilterBlackWhite,
}

/** How much of the disc a sector keeps: 90 degrees either side at both ends is all of it. */
export const sectorWords = (deg: number, side: CropSide) => (side === 'both' && deg >= 90 ? t('holo.cropNone') : t('holo.cropRange', { n: Math.round(deg) }))

export function cropLabel(crop: HoloCrop): string {
  if (crop.kind === 'sector') return `${t('holo.cropKind.sector')} ${t(`holo.cropSide.${crop.side}`)} ${sectorWords(crop.deg, crop.side)}`
  if (crop.kind === 'polygon') return `${t('holo.cropKind.polygon')} (${crop.sides})`
  if (crop.kind === 'circle') return t('holo.cropKind.circle')
  return crop.name || t('holo.cropKind.mask')
}
