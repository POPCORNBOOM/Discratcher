// A picture bent into a ring round its own centre, as `artwork::ring_uv` and `artwork::RingBand`
// do it. It is placed, sized and turned as any picture is. Positions are shares of the diameter,
// y down.
//
// A ring made before bands (`ringInner` 0): the picture's width runs clockwise round the circle
// whose length it is, from the bottom back to the bottom, and its height spans the band across
// that circle, top outwards. A band (`ringInner` above 0): its outer edge is half the picture's
// long side from the centre and its inner edge a share of that; copies of the picture run round
// it from the bottom, each keeping the picture's shape (see `RingBand` for the rest).
import type { Layer } from './types'

type RingFields = Pick<Layer, 'ring' | 'ringInner' | 'ringCopies' | 'ringSpanDeg' | 'ringFill' | 'ringMirror' | 'ringInward' | 'ringCcw'>
type Sized = Pick<Layer, 'width' | 'height' | 'stretchX' | 'stretchY'>

/** Copies a ring takes at most (`artwork::MAX_RING_COPIES`). */
export const MAX_RING_COPIES = 64
/** The inner edge a new band starts with, as a share of the outer. */
export const DEFAULT_RING_INNER = 0.4

/**
 * The band for the shaders: inner over outer radius (0 for a ring made before bands), copies round
 * it, the angle it spans in radians, and its switches as bits: 1 fill evenly, 2 mirror every other
 * copy, 4 top inwards, 8 anticlockwise. Copies are worked out for a picture `aspect` times as wide
 * as tall (`RingBand::copies_for`).
 */
export function ringBand(l: Partial<RingFields>, aspect: number): [number, number, number, number] {
  const inner = Number.isFinite(l.ringInner) ? Math.min(0.99, Math.max(0, l.ringInner ?? 0)) : 0
  if (!l.ring || inner <= 0) return [0, 0, 0, 0]
  const deg = l.ringSpanDeg && l.ringSpanDeg > 0 ? Math.min(360, Math.max(1, l.ringSpanDeg)) : 360
  const span = (deg * Math.PI) / 180
  const flags = (l.ringFill ? 1 : 0) + (l.ringMirror ? 2 : 0) + (l.ringInward ? 4 : 0) + (l.ringCcw ? 8 : 0)
  return [inner, ringCopies(l, aspect), span, flags]
}

/** Copies round a band for a picture `aspect` times as wide as tall (`RingBand::copies_for`). */
export function ringCopies(l: Partial<RingFields>, aspect: number): number {
  if (l.ringCopies && l.ringCopies > 0) return Math.min(MAX_RING_COPIES, Math.round(l.ringCopies))
  const inner = Math.min(0.99, Math.max(1e-3, l.ringInner ?? DEFAULT_RING_INNER))
  const deg = l.ringSpanDeg && l.ringSpanDeg > 0 ? Math.min(360, Math.max(1, l.ringSpanDeg)) : 360
  const span = (deg * Math.PI) / 180
  const each = Math.max(aspect, 1e-3) * (l.ringFill ? (2 * (1 - inner)) / (1 + inner) : Math.log(1 / inner))
  const n = l.ringMirror && deg >= 360 ? 2 * Math.max(1, Math.round(span / each / 2)) : Math.max(1, Math.round(span / each))
  return Math.min(MAX_RING_COPIES, n)
}

/**
 * `artwork::ring_uv` and `RingBand::uv` in GLSL: `ringUv(local, wh, band)` is where a point from
 * the centre, unturned, falls on a `wh` picture, `band` as `ringBand` gives it. `ringAcross` is
 * how far across the ring reaches.
 */
export const RING_GLSL = `
vec2 ringUv(vec2 local, vec2 wh, vec4 band) {
  if (band.x <= 0.0) {
    float middle = wh.x / 6.283185307;
    return vec2(atan(local.x, -local.y) / 6.283185307 + 0.5, (middle + 0.5 * wh.y - length(local)) / wh.y);
  }
  float outer = 0.5 * max(wh.x, wh.y);
  float a = atan(local.x, -local.y) + 3.141592654;
  if (mod(floor(band.w / 8.0), 2.0) > 0.5) a = 6.283185307 - a;
  float s = a / band.z * band.y;
  float k = floor(s);
  float u = s - k;
  if (mod(floor(band.w / 2.0), 2.0) > 0.5 && mod(k, 2.0) > 0.5) u = 1.0 - u;
  // Past an arc's nearer end, running on from it: a jump there would blur the edge.
  if (a > band.z) u = a - band.z < 6.283185307 - a ? 1.0 + s - band.y : (a - 6.283185307) / band.z * band.y;
  float rho = max(length(local), 1e-9);
  float v = mod(band.w, 2.0) > 0.5 ? (outer - rho) / (outer * (1.0 - band.x)) : log(outer / rho) / log(1.0 / band.x);
  if (mod(floor(band.w / 4.0), 2.0) > 0.5) v = 1.0 - v;
  return vec2(u, v);
}
float ringAcross(vec2 wh, vec4 band) {
  return band.x > 0.0 ? max(wh.x, wh.y) : 2.0 * (wh.x / 6.283185307 + 0.5 * wh.y);
}
`

/** Half of how far across a ring made before bands, of a `w` by `h` picture, reaches (`artwork::ring_reach`). */
export const ringReach = (w: number, h: number) => w / (2 * Math.PI) + h / 2

/** Half of how far across `l`'s ring reaches, `w` by `h` being its picture on the disc. */
export const ringHalf = (l: Partial<RingFields>, w: number, h: number) => ((l.ringInner ?? 0) > 0 ? 0.5 * Math.max(w, h) : ringReach(w, h))

/** The size at which `l`, bent into a ring, reaches the rim. */
export function ringCoverSize(l: Sized & Partial<RingFields>): number {
  const long = Math.max(l.width, l.height, 1)
  const s = (v: number) => (Number.isFinite(v) && v > 0 ? v : 1)
  return 0.5 / ringHalf(l, (s(l.stretchX) * l.width) / long, (s(l.stretchY) * l.height) / long)
}
