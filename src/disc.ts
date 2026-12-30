import { normalizeCode } from './catalog'
import { isCd } from './etaModel'
import type { OpticalDriveInfo } from './types'

/** A burn can go ahead: the disc is blank, or rewritable and erased by the burn itself. */
export const canBurn = (d: OpticalDriveInfo | null | undefined) => !d?.probing && (d?.disc === 'blank' || d?.disc === 'erasable')

/** The drive does not say how much this disc holds, so no image can be made for it. One that is erased first says so then. */
export const sizeUnknown = (d: OpticalDriveInfo | null | undefined) => canBurn(d) && !d?.imageSectors && !d?.eraseFirst

/** The speeds this disc can be burned at here, slowest first; empty while there is nothing to burn. */
export function burnSpeeds(d: OpticalDriveInfo | null | undefined): number[] {
  if (!d || !d.mediaPresent || d.probing) return []
  let speeds: number[] = []
  if (d.writeSpeeds?.length) speeds = d.writeSpeeds
  else if (d.maxWriteSpeed && d.maxWriteSpeed > 0) speeds = (isCd(d) ? [4, 8, 10, 16, 24, 32, 40, 48] : [2, 4, 6, 8, 12, 16]).filter((x) => x <= d.maxWriteSpeed!)
  // Erased discs are only offered the safe end, as the native side does.
  else if (d.disc === 'erasable') speeds = isCd(d) ? [4] : [2, 4]
  else if (d.disc === 'blank') speeds = [2, 4, 8, 16]
  return [...new Set(speeds)].sort((a, b) => a - b)
}

/** `speed` where the disc takes it, else the one offered nearest 4x, where burns were measured. */
export const settledSpeed = (speeds: readonly number[], speed: number) =>
  !speeds.length || speeds.includes(speed) ? speed : speeds.reduce((best, x) => (Math.abs(x - 4) < Math.abs(best - 4) ? x : best))

/** A calibration was measured on one disc model, named by its MID. Spacing and case are ignored,
 *  as when a calibration is chosen for a disc; an empty value on either side is not a mismatch. */
export function midMismatch(
  expected: string | null | undefined,
  actual: string | null | undefined,
): { expected: string; actual: string } | null {
  const want = normalizeCode(expected ?? '')
  const have = normalizeCode(actual ?? '')
  if (!want || !have || want === have) return null
  return { expected: (expected ?? '').trim(), actual: (actual ?? '').trim() }
}

/** The drive's model and firmware, as calibrations name it. */
export const driveModelOf = (d: OpticalDriveInfo) => `${d.vendor} ${d.product} ${d.revision}`.trim()
