/** Rasterization shared by the editor, optical preview and ISO export. Projects retain the text. */
export const ENGRAVING_FONTS = ['Consolas', 'Arial', 'Georgia'] as const
export interface Engraving {
  text: string
  font: (typeof ENGRAVING_FONTS)[number]
  sizeMm: number
  outlineMm: number
  /** 0 for straight text, otherwise the baseline radius measured from the disc centre. */
  radiusMm: number
  /** Midpoint clockwise from the top of the observation group. */
  angleDeg: number
  inward: boolean
}

export function readEngraving(raw: unknown): Engraving | undefined {
  if (!raw || typeof raw !== 'object') return undefined
  const r = raw as Partial<Engraving>
  if (typeof r.text !== 'string') return undefined
  const num = (x: unknown, fallback: number, min: number, max: number) =>
    typeof x === 'number' && Number.isFinite(x) ? Math.min(max, Math.max(min, x)) : fallback
  return {
    text: Array.from(r.text.replace(/[\r\n\t]/g, ' ')).slice(0, 96).join(''),
    font: r.font && ENGRAVING_FONTS.includes(r.font) ? r.font : 'Consolas',
    sizeMm: num(r.sizeMm, 3.6, 1, 12),
    outlineMm: num(r.outlineMm, 0.38, 0, 1.2),
    radiusMm: num(r.radiusMm, 0, 0, 60),
    angleDeg: num(r.angleDeg, 0, -180, 360),
    inward: r.inward === true,
  }
}

export const engravingPath = (id: string) => 'engraving:' + id

interface Bitmap {
  url: string
  width: number
  height: number
  xMm: number
  yMm: number
  longMm: number
}
const cache = new Map<string, Bitmap>()
const PIXELS_PER_MM = 25

/** Draw on a bounded canvas, trimming it to the actual glyph bounds for layer placement. */
export function engravingBitmap(e: Engraving): Bitmap {
  const key = JSON.stringify(e)
  const saved = cache.get(key)
  if (saved) return saved
  const canvas = document.createElement('canvas')
  const ctx = canvas.getContext('2d')!
  const pp = PIXELS_PER_MM
  const fallback = e.font === 'Consolas' ? 'monospace' : e.font === 'Georgia' ? 'serif' : 'sans-serif'
  const font = 'bold ' + (e.sizeMm * pp) + 'px "' + e.font + '", ' + fallback
  ctx.font = font
  const text = e.text.trim()
  const round = e.radiusMm > 0
  const glyphs = round ? Array.from(text) : [text]
  const advance = glyphs.map((g) => ctx.measureText(g).width / pp)
  const radius = Math.max(1, e.radiusMm)
  const direction = e.inward ? -1 : 1
  // Squeeze spacing and glyph width proportionally if the run would overlap around a full turn.
  const run = advance.reduce((a, w) => a + w, 0)
  const fit = round ? Math.min(1, (2 * Math.PI * radius * 0.98) / Math.max(run, 1e-6)) : Math.min(1, 116 / Math.max(run, 1e-6))
  const cap = ctx.measureText('I0')
  const baselineShift = (cap.actualBoundingBoxAscent - cap.actualBoundingBoxDescent) / 2
  let offset = -run * fit / 2
  const stamps = glyphs.map((glyph, i) => {
    const step = advance[i] * fit
    const a = (e.angleDeg * Math.PI) / 180 + direction * (offset + step / 2) / radius
    offset += step
    return {
      glyph, angle: round ? a + (e.inward ? Math.PI : 0) : 0,
      x: round ? radius * Math.sin(a) * pp : 0,
      y: round ? -radius * Math.cos(a) * pp : 0,
      halfWidth: (Math.max(step, 0.35 * e.sizeMm) * 0.5 + e.outlineMm + 0.18 * e.sizeMm) * pp,
      halfHeight: (0.65 * e.sizeMm + e.outlineMm) * pp,
    }
  })
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity
  for (const s of stamps) {
    const c = Math.abs(Math.cos(s.angle)), t = Math.abs(Math.sin(s.angle))
    const rx = s.halfWidth * c + s.halfHeight * t, ry = s.halfWidth * t + s.halfHeight * c
    x0 = Math.min(x0, s.x - rx); x1 = Math.max(x1, s.x + rx)
    y0 = Math.min(y0, s.y - ry); y1 = Math.max(y1, s.y + ry)
  }
  x0 = Number.isFinite(x0) ? Math.floor(x0) : 0
  y0 = Number.isFinite(y0) ? Math.floor(y0) : 0
  canvas.width = Number.isFinite(x1) ? Math.max(1, Math.ceil(x1) - x0) : 1
  canvas.height = Number.isFinite(y1) ? Math.max(1, Math.ceil(y1) - y0) : 1
  ctx.font = font
  ctx.textAlign = 'center'
  ctx.textBaseline = 'alphabetic'
  ctx.fillStyle = '#ffffff'
  ctx.strokeStyle = '#0b0b0b'
  ctx.lineJoin = 'round'
  ctx.lineWidth = 2 * e.outlineMm * pp
  for (const s of stamps) {
    ctx.save()
    ctx.translate(s.x - x0, s.y - y0)
    ctx.rotate(s.angle)
    ctx.scale(fit, 1)
    if (e.outlineMm > 0) ctx.strokeText(s.glyph, 0, baselineShift)
    ctx.fillText(s.glyph, 0, baselineShift)
    ctx.restore()
  }
  const { width, height } = canvas
  const bitmap = {
    url: canvas.toDataURL('image/png'), width, height,
    xMm: (x0 + width / 2) / pp, yMm: (y0 + height / 2) / pp, longMm: Math.max(width, height) / pp,
  }
  if (cache.size >= 48) cache.delete(cache.keys().next().value!)
  cache.set(key, bitmap)
  return bitmap
}
