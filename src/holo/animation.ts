// A tilt animation's frames: the picture's own layer first, then `frames`, each a picture placed
// and toned on its own (`model3d::Frame`).
import { copyLayer } from '../layers'
import type { Layer } from '../types'
import type { HoloImage } from './scene'

/** What says where a frame lies on the disc. */
const PLACE = ['x', 'y', 'size', 'rotationDeg', 'stretchX', 'stretchY'] as const
/** What belongs to the item rather than to one frame, or to the picture file itself. */
const NOT_LOOK = new Set<string>([...PLACE, 'id', 'name', 'path', 'width', 'height', 'kind', 'colour', 'exposure', 'frames', 'tiltDeg', 'frameId'])

/** Just the layer of a frame, without what belongs to the item. */
export function layerOf(l: Layer): Layer {
  const { kind: _k, colour: _c, exposure: _e, frames: _f, tiltDeg: _t, frameId: _i, ...rest } = l as HoloImage
  return { ...rest }
}

/** How a frame is toned and shaped: everything but where it lies and which file it is. */
export function lookOf(l: Layer): Record<string, unknown> {
  return Object.fromEntries(Object.entries(l).filter(([k]) => !NOT_LOOK.has(k)))
}

/** Where a frame lies on the disc. */
export function placeOf(l: Layer): Record<(typeof PLACE)[number], number> {
  return { x: l.x, y: l.y, size: l.size, rotationDeg: l.rotationDeg, stretchX: l.stretchX, stretchY: l.stretchY }
}

/**
 * The rows of an animation's frame list: its frames in order, each with an id of its own. The
 * first is the item's own layer, so it takes `frameId` (the item's id until frames are moved).
 */
export function frameRows(img: HoloImage): Layer[] {
  return [{ ...layerOf(img), id: img.frameId ?? img.id }, ...(img.frames ?? [])]
}

/**
 * Give `img` these frames in order, as `frameRows` lists them. The first becomes the item's own
 * layer, the item keeping its id and the row its own as `frameId`. With one left it is a still
 * picture again.
 */
export function setFrames(img: HoloImage, list: Layer[]) {
  if (!list.length) return
  const layers = list.map(layerOf)
  const first = layers[0]
  for (const k of Object.keys(lookOf(img))) if (!(k in first)) delete (img as unknown as Record<string, unknown>)[k]
  Object.assign(img, { ...first, id: img.id })
  if (first.id !== img.id) img.frameId = first.id
  else delete img.frameId
  const rest = layers.slice(1)
  if (rest.length) img.frames = rest
  else {
    delete img.frames
    delete img.tiltDeg
    delete img.frameId
  }
}

/**
 * Move every later frame as the first one moved from `before` to `after`: along by the same
 * amount, turned by the same angle, grown by the same share.
 */
export function followPlace(img: HoloImage, before: ReturnType<typeof placeOf>, after: ReturnType<typeof placeOf>) {
  const ratio = (a: number, b: number) => (a > 0 && b > 0 ? b / a : 1)
  for (const f of img.frames ?? []) {
    f.x += after.x - before.x
    f.y += after.y - before.y
    f.rotationDeg += after.rotationDeg - before.rotationDeg
    f.size *= ratio(before.size, after.size)
    f.stretchX *= ratio(before.stretchX, after.stretchX)
    f.stretchY *= ratio(before.stretchY, after.stretchY)
  }
}

/**
 * Make on every later frame the change to the first one's tone and shape from `before` to `after`:
 * only what changed, so what a frame has of its own otherwise stays.
 */
export function followLook(img: HoloImage, before: Record<string, unknown>, after: Record<string, unknown>) {
  const changed = [...new Set([...Object.keys(before), ...Object.keys(after)])].filter((k) => before[k] !== after[k])
  for (const f of img.frames ?? []) {
    const r = f as unknown as Record<string, unknown>
    for (const k of changed) {
      if (k in after) r[k] = after[k]
      else delete r[k]
    }
  }
}

/** A copy of an animation's frames for a copy of the animation, each nudged as the copy is. */
export const copyFrames = (frames: Layer[]) => frames.map((f) => copyLayer(f))
