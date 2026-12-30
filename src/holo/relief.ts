// A still picture raised into a relief by its depth and turned as the disc tilts, as a model is
// (`disc_core::depth`). It keeps what it was made from, so all of it can be set again.
import { ref, shallowRef, watch } from 'vue'
import { call } from '../api'
import { t } from '../i18n'
import type { ArtworkAnalysis, Layer } from '../types'
import { frameRows, framesOf, isAnimation, MAX_ANIMATION_FRAMES, setFrames } from './animation'
import { wrapDeg, type HoloImage, type ReliefMade } from './scene'

export interface ReliefLook extends Pick<ReliefMade, 'thickness' | 'depthMm' | 'motion' | 'angleDeg'> {
  frames: number
}
/** What its frames are drawn by. How far off the disc it stands only places them, and is set apart: left out, it stays. */
type Drawn = Omit<ReliefLook, 'depthMm'> & { depthMm?: number }
/** As deep as a small stage, in the disc's own plane, with a view for every pose the solve tilts through, as a model has. */
export const DEFAULT_RELIEF: ReliefLook = { thickness: 0.3, depthMm: 0, motion: 'spinY', angleDeg: 15, frames: MAX_ANIMATION_FRAMES }
/** Its most is `depth::MAX_ANGLE_DEG`. */
export const RELIEF_ANGLE = { min: 1, max: 60 }
/** Its most is `depth::MAX_THICKNESS`. */
export const MAX_THICKNESS = 3

const half = (deg: number) => (deg * Math.PI) / 360
/** Near and far part so much that what comes into sight, and was never pictured, looks drawn out. */
export const isWide = (l: ReliefLook) => 2 * l.thickness * Math.sin(half(l.angleDeg)) > 0.16

/** The relief `img` is; null when it is anything else. */
export const reliefIn = (img: HoloImage): ReliefMade | null => (img.made?.kind === 'relief' ? img.made : null)

const lookOf = (img: HoloImage): ReliefLook | null => {
  const m = reliefIn(img)
  return m && { thickness: m.thickness, depthMm: m.depthMm, motion: m.motion, angleDeg: m.angleDeg, frames: framesOf(img).length }
}

/** Halfway between the first frame and the last, which is where the picture itself lies. */
function middleOf(img: HoloImage): { x: number; y: number } {
  const frames = framesOf(img)
  const last = frames[frames.length - 1]
  return { x: (img.x + last.x) / 2, y: (img.y + last.y) / 2 }
}

/** How near each part of a picture is, by rows from the top: 0 the farthest, 1 the nearest. */
export interface DepthMap {
  width: number
  height: number
  near: Float32Array
}
/** The depth of the picture at `path`, the one its frames are drawn by. */
export async function readDepth(path: string): Promise<DepthMap> {
  const bytes = await call<ArrayBuffer>('relief_depth', { imagePath: path })
  const [width, height] = new Uint32Array(bytes, 0, 2)
  return { width, height, near: new Float32Array(bytes, 8, width * height) }
}
/** The relief as one layer, for the editor to raise: the picture it was made from, where it lies. No frame has its id, so what is done to it is done to all of them (`wholeOf`). */
export function reliefLayer(img: HoloImage, { path, width, height }: ReliefMade): Layer {
  return { ...frameRows(img)[0], ...middleOf(img), id: 'relief', path, width, height }
}

/**
 * Put each frame where its turn takes a relief standing `depthMm` off the disc: the frames show
 * it turning about its own middle, so that one off the disc slides as a whole.
 */
export function placeRelief(img: HoloImage, acrossMm: number) {
  const made = reliefIn(img)
  if (!made) return
  const at = middleOf(img)
  const frames = framesOf(img)
  frames.forEach((f, k) => {
    const slide = (made.depthMm / acrossMm) * Math.sin(half(made.angleDeg) * (2 * (k / (frames.length - 1)) - 1))
    f.x = at.x + (made.motion === 'spinY' ? slide : 0)
    f.y = at.y + (made.motion === 'tiltX' ? slide : 0)
  })
}

/** Another look is asked for as fast as a slider moves; frames are drawn once it rests, ms. */
const REST_MS = 180

export function useRelief(ctx: {
  pictures: () => HoloImage[]
  read: (files: string[]) => Promise<ArtworkAnalysis[]>
  /** The disc's diameter, mm. */
  acrossMm: () => number
  /** Called just before the design changes. */
  step: () => void
  failed: (e: unknown) => void
}) {
  const find = (id: string) => ctx.pictures().find((i) => i.id === id)
  /** What the controls ask of the picture `id`, shown until its frames are drawn. */
  const asked = shallowRef<{ id: string; frameId: string; look: Drawn } | null>(null)
  const busy = ref(false)

  /** How the relief `img` is set; null when it is none. */
  const reliefOf = (img: HoloImage): ReliefLook | null => {
    const now = lookOf(img)
    return now && asked.value && asked.value.frameId === img.frameId ? { ...asked.value.look, depthMm: now.depthMm } : now
  }

  /** Give the picture `id` depth, or give it anew with `look`: a step of its own once the frames are there, unless it only follows another. */
  async function makeRelief(id: string, look: Drawn, step = true): Promise<void> {
    const img = find(id)
    const known = img && reliefIn(img)
    if (!img || img.text || (isAnimation(img) && !known)) throw t('depth.gone')
    const { path, frameId, rotationDeg } = img
    const from = known ?? { path, width: img.width, height: img.height, colour: img.colour }
    busy.value = true
    try {
      const { motion, angleDeg, thickness, frames } = look
      const drawn = await call<{ width: number; height: number; frames: string[] }>('relief_frames', { imagePath: from.path, relief: { motion, angleDeg, thickness, frames, rotationDeg } })
      await ctx.read(drawn.frames)
      // The design may have moved on while the frames were drawn.
      const now = find(id)
      // Saving meanwhile moves an animation's files, but it stays the one it was.
      if (!now || now.frameId !== frameId || (!frameId && now.path !== path)) throw t('depth.gone')
      if (step) ctx.step()
      const lead = { ...frameRows(now)[0], ...middleOf(now) }
      // Its files may have been taken into the design meanwhile, the picture it is made from too.
      const { path: file, width, height, colour } = reliefIn(now) ?? from
      const depthMm = look.depthMm ?? reliefIn(now)?.depthMm ?? 0
      setFrames(now, drawn.frames.map((path) => ({ ...lead, id: crypto.randomUUID(), path, width: drawn.width, height: drawn.height })))
      now.made = { kind: 'relief', path: file, width, height, colour, thickness, depthMm, motion, angleDeg, rotationDeg }
      placeRelief(now, ctx.acrossMm())
    } finally {
      busy.value = false
    }
  }

  let timer = 0
  /** Change how the picture `id` is made; the controls show it at once, the frames follow. */
  function changeRelief(id: string, change: Partial<ReliefLook>) {
    const img = find(id)
    const now = img && reliefOf(img)
    if (!now) return
    asked.value = { id, frameId: img.frameId!, look: { ...now, ...change, depthMm: undefined } }
    clearTimeout(timer)
    timer = window.setTimeout(draw, REST_MS)
  }
  async function draw() {
    const mine = asked.value
    if (!mine) return
    // One at a time: what is asked for meanwhile is drawn next.
    if (busy.value) {
      timer = window.setTimeout(draw, REST_MS)
      return
    }
    // Undone or replaced since it was asked: there is nothing left to draw it for.
    const gone = () => find(mine.id)?.frameId !== mine.frameId
    try {
      if (!gone()) await makeRelief(mine.id, mine.look)
      // A newer ask was about the animation just replaced: it is about this one now.
      const next = find(mine.id)?.frameId
      if (asked.value !== mine && asked.value?.frameId === mine.frameId && next) asked.value = { ...asked.value, frameId: next }
    } catch (e) {
      if (!gone()) ctx.failed(e)
    }
    if (asked.value === mine) asked.value = null
  }

  /** Stand it `mm` off the disc: only where its frames lie changes. */
  function setDepth(id: string, mm: number) {
    const img = find(id)
    const made = img && reliefIn(img)
    if (!img || !made) return
    made.depthMm = mm
    placeRelief(img, ctx.acrossMm())
  }

  /** The still picture it was made from, where the relief lies. */
  function flatten(id: string) {
    const img = find(id)
    const made = img && reliefIn(img)
    if (!img || !made) return
    ctx.step()
    const { path, width, height, colour } = made
    setFrames(img, [{ ...frameRows(img)[0], ...middleOf(img), path, width, height }])
    img.colour = colour
  }

  // Near parts slide level with the disc, whichever way up the picture is: turned, it is drawn again.
  let turnTimer = 0
  const turned = () => ctx.pictures().filter((i) => reliefIn(i) && Math.abs(wrapDeg(i.rotationDeg - reliefIn(i)!.rotationDeg)) > 0.01)
  watch(() => turned().map((i) => `${i.id} ${i.rotationDeg}`).join(), (any) => {
    clearTimeout(turnTimer)
    if (any) turnTimer = window.setTimeout(redrawTurned, REST_MS)
  })
  async function redrawTurned() {
    if (busy.value || asked.value) {
      turnTimer = window.setTimeout(redrawTurned, REST_MS)
      return
    }
    // One that cannot be drawn again, its picture or the depth model gone, stays as it is.
    for (const i of turned()) await makeRelief(i.id, { ...lookOf(i)!, depthMm: undefined }, false).catch(() => {})
  }

  return { reliefOf, makeRelief, changeRelief, setDepth, flatten, reliefBusy: busy }
}
