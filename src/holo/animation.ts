// A tilt animation: a picture item with `frames` after its own layer. Every frame is a picture
// placed and toned on its own (`model3d::Frame`), and shows in turn as the disc tilts.
//
// The first frame is the item's own layer, so the item's id cannot also name that frame's row:
// `frameId` does, and an animation always has one. It is the editor's own and is not saved.
import type { Layer } from '../types'
import { DEFAULT_SWEEP_DEG, MAX_SWEEP_DEG, tiltAt } from './constants'
import { isModel, type HoloImage, type HoloPosition } from './scene'

/** Frames an animation can hold: one for each pose the solve tilts through (`turntable::VIEWS`). */
export const MAX_ANIMATION_FRAMES = 40

export const isAnimation = (i: HoloImage) => !!i.frames?.length

/** Frames and nothing more: each can be placed, toned, moved and taken away on its own. */
export const isSequence = (i: HoloImage) => isAnimation(i) && !i.made

/** The picture's frames in order, its own layer first; a still picture is its own only frame. */
export const framesOf = (i: HoloImage): Layer[] => [i, ...(i.frames ?? [])]

/** Copies of the frames in order, each under its own id: the rows of the list, and what `setFrames` takes. */
export function frameRows(img: HoloImage): Layer[] {
  const { kind: _k, visible: _v, colour: _c, exposure: _e, made: _m, frames, frameId, ...own } = img
  return [{ ...own, id: frameId ?? crypto.randomUUID() }, ...(frames ?? []).map((f) => ({ ...f }))]
}

/** Give `img` these frames, in order: a plain sequence, whatever it was made from. With one left it is a still picture again. */
export function setFrames(img: HoloImage, [first, ...rest]: Layer[]) {
  // What a layer leaves out takes its default, so nothing of the old first frame may stay.
  const { id, kind, visible, colour, exposure } = img
  for (const k of Object.keys(img)) Reflect.deleteProperty(img, k)
  Object.assign(img, first, { id, kind, visible, colour: colour && !rest.length })
  if (exposure !== undefined) img.exposure = exposure
  if (!rest.length) return
  img.frames = rest
  img.frameId = first.id
}

/**
 * The whole animation as one layer: it reads as `lead`, one of its frames, and a change to it
 * changes every frame alike. They move and turn by as much as `lead` does and grow by the same
 * share, keeping their places among themselves; anything else they take as it is set.
 */
export function wholeOf(img: HoloImage, lead: Layer = img): Layer {
  return new Proxy(lead, {
    set(_, key, value) {
      const was = Reflect.get(lead, key)
      for (const f of framesOf(img)) {
        const own = Reflect.get(f, key)
        let next = value
        if (f.id !== lead.id) {
          if (key === 'x' || key === 'y' || key === 'rotationDeg') next = own + value - was
          else if ((key === 'size' || key === 'stretchX' || key === 'stretchY') && was > 0) next = (own * value) / was
        }
        Reflect.set(f, key, next)
      }
      return true
    },
  })
}

// ---- Frames across the tilt. `t` runs 0 to 1 over the sweep, as the preview's does. ----
const LAST_POSE = MAX_ANIMATION_FRAMES - 1

/** Which of `n` frames shows at `t`: each pose shows frame `pose * n / poses` (`turntable::Moving`). */
export const frameAt = (t: number, n: number) => Math.min(n - 1, Math.floor((Math.round(t * LAST_POSE) * n) / MAX_ANIMATION_FRAMES))

/** Where in the sweep frame `k` of `n` shows: the middle of its poses. */
export function frameTime(k: number, n: number): number {
  const first = Math.ceil((k * MAX_ANIMATION_FRAMES) / n)
  const last = Math.ceil(((k + 1) * MAX_ANIMATION_FRAMES) / n) - 1
  return Math.round((first + last) / 2) / LAST_POSE
}

/** How far the disc tilts either way for what moves in the view group `q` (`turntable::tilt_of`); null when nothing there does (`turntable::moves`). */
export function tiltOf(q: HoloPosition): number | null {
  if (q.spin || !q.items.some((i) => i.visible && (isModel(i) || isAnimation(i)))) return null
  return q.tiltDeg ? Math.min(MAX_SWEEP_DEG, q.tiltDeg) : DEFAULT_SWEEP_DEG
}

/** The tilt frame `k` of an animation in the view group `q` shows at, in degrees. */
export const frameTilt = (q: HoloPosition, i: HoloImage, k: number) => tiltAt(tiltOf(q) ?? 0, frameTime(k, framesOf(i).length))
