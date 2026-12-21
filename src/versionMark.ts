// A faint QR code beside the title in Dev builds carries the running version. Any QR reader
// decodes it back to the exact version string, and the finder patterns make its orientation
// obvious in a screenshot.
import qrcode from 'qrcode-generator'

export interface VersionMark {
  /** Modules per side, excluding the quiet zone. */
  size: number
  /** SVG path for the dark modules in a `size × size` viewBox. */
  path: string
}

export function encodeVersion(version: string): VersionMark | null {
  const value = version.trim()
  if (!/^v?\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(value)) return null
  const qr = qrcode(0, 'M')
  qr.addData(value.replace(/^v/, ''))
  qr.make()
  const size = qr.getModuleCount()
  let path = ''
  for (let row = 0; row < size; row++) {
    for (let col = 0; col < size; col++) {
      if (qr.isDark(row, col)) path += `M${col} ${row}h1v1h-1z`
    }
  }
  return { size, path }
}
