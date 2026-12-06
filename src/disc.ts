import { isCd } from './etaModel'
import type { DiscGeometryPreset, OpticalDriveInfo } from './types'

/** A burn can go ahead: the disc is blank, or rewritable and erased by the burn itself. */
export const canBurn = (d: OpticalDriveInfo | null | undefined) => !d?.probing && (d?.disc === 'blank' || d?.disc === 'erasable')

/** Image size disc-core set for the usable disc matching `preset`, or undefined when none is loaded. */
export const discImageFor = (
  d: OpticalDriveInfo | null | undefined,
  preset: DiscGeometryPreset | null | undefined,
): number | undefined => {
  if (!d || !preset || !canBurn(d) || !d.imageSectors) return undefined
  if (isCd(d) !== (preset.media === 'cd')) return undefined
  return d.imageSectors
}
