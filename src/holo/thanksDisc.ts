// The contributor disc: a present for whoever has shared a calibration. Their name and a line of
// thanks lie over a lotus pond at the top and the bottom, where a lamp from the right lets depth
// show; a wreath rings the hub, and others who have shared one, as many as can be read, run round
// the sides. All the words are texts like any other, to be changed in the designer.
// Everything left to chance is drawn from the contributor's name, so their disc is their own and
// comes out the same every time.
import { Euler, Quaternion, Vector3 } from 'three'
import { call } from '../api'
import { DEFAULT_DISTANCE_MM, LAMP_HELD_MM, type Vec3 } from './constants'
import { MAX_TEXT_LENGTH, newText, textWide, type DiscText, type TextPlace } from './discText'
import { defaultModelMotion } from './motion'
import { defaultInkStyle, emptyScene, makeObjectId, round1, type HoloImage, type HoloScene, type HoloSceneObject } from './scene'

export interface ThanksDiscInput {
  /** The contributor, as their GitHub account. */
  login: string
  /** Everyone else who has shared a calibration. */
  others: string[]
  /** The data band's outer edge, mm. */
  outerMm: number
  /** The line under the pond at the bottom, in the user's language. */
  thanks: string
  /** What the wreath and the models are called in the design. */
  wreathName: string
  lotusName: string
  leafName: string
}

/** The band at the top and the bottom where depth shows under a lamp to the right: from this far in, mm, out to the rim. */
const POND_DEPTH_MM = 19.4
/** Either side of 12 and 6 o'clock, degrees. */
const POND_HALF_DEG = 33
/** Where the wreath runs, mm. */
const WREATH_MM = 33
/** How many pixels the picture has across the data band. */
const PICTURE_PX = 2048
/**
 * Everything on the ponds rises half out of the water, leaning out towards the rim: how far, in
 * degrees, and how far its lean may stray from straight out. Every model's middle (its box's, as
 * the designer places it) lies on the disc. The great lotus at the heart of each pond also stands
 * out more.
 */
const GREAT_LEAN_DEG: [number, number] = [32, 42]
const FLOWER_LEAN_DEG: [number, number] = [25, 40]
const FLOWER_STRAY_DEG = 40
const LEAF_LEAN_DEG: [number, number] = [15, 35]
const LEAF_STRAY_DEG = 60
/** The mock-up's pixels per mm, in which the wreath's leaf shape was drawn. */
const LEAF_UNIT = 5.16

/** A stream of numbers in [0, 1) that is always the same for the same `seed`. */
function seeded(seed: string) {
  let h = 2166136261
  for (const c of seed) h = Math.imul(h ^ c.codePointAt(0)!, 16777619)
  let a = h >>> 0
  const next = () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  return {
    next,
    between: (lo: number, hi: number) => lo + next() * (hi - lo),
    pick: <T>(list: readonly T[]) => list[Math.floor(next() * list.length)],
    shuffle: <T>(list: T[]) => {
      for (let i = list.length - 1; i > 0; i--) {
        const j = Math.floor(next() * (i + 1))
        ;[list[i], list[j]] = [list[j], list[i]]
      }
      return list
    },
  }
}
type Rng = ReturnType<typeof seeded>

const rad = (deg: number) => (deg * Math.PI) / 180

/** A canvas over the data band, drawn on in mm from the disc's centre, angles clockwise from 12 o'clock. */
function sheet(outerMm: number) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = PICTURE_PX
  const g = canvas.getContext('2d')!
  const px = PICTURE_PX / (2 * outerMm)
  const at = (rMm: number, deg: number): [number, number] => [PICTURE_PX / 2 + rMm * Math.sin(rad(deg)) * px, PICTURE_PX / 2 - rMm * Math.cos(rad(deg)) * px]
  g.fillStyle = g.strokeStyle = '#ffffff'
  g.lineCap = g.lineJoin = 'round'
  return { canvas, g, px, at }
}
type Sheet = ReturnType<typeof sheet>

/** A run of names round a side: along the circle of radius `r`, mm, `spanDeg` of it about `deg`. */
interface Run { r: number; deg: number; spanDeg: number }
const NAME_MM = 3
const BETWEEN = '  ✦  '
const nameText = (names: string[]): DiscText => ({ text: names.join(BETWEEN), font: 'mono', outline: 0 })

/**
 * Of `names`, in their order, as many as the sides have room for, on rings left and right of the
 * ponds: each to the emptiest ring that still takes it.
 */
function nameRuns(names: string[], outerMm: number): (Run & { text: DiscText })[] {
  const spanDeg = 180 - 2 * (POND_HALF_DEG + 3)
  const runs = [2.4, 7.1, 11.8, 16.5].flatMap((in_) => [90, 270].map((deg) => ({ r: outerMm - in_, deg, spanDeg, names: [] as string[], full: 0 })))
  for (const name of names) {
    for (const run of [...runs].sort((a, b) => a.full - b.full)) {
      const text = nameText([...run.names, name])
      const full = (textWide(text) * NAME_MM) / (rad(run.spanDeg) * run.r)
      if (full > 1 || [...text.text].length > MAX_TEXT_LENGTH) continue
      run.names.push(name)
      run.full = full
      break
    }
  }
  return runs.filter((run) => run.names.length).map((run) => ({ ...run, text: nameText(run.names) }))
}

/** Discratcher's D (components/BrandMark.vue): a bar and half a disc, in a 466 by 600 box. */
const MARK_BAR = 'M56 0H126A14 14 0 0 1 140 14V586A14 14 0 0 1 126 600H56A56 56 0 0 1 0 544V56A56 56 0 0 1 56 0Z'
const MARK_DISC = 'M160 14A14 14 0 0 1 174 0.33A300 300 0 0 1 174 599.67A14 14 0 0 1 160 586V364A64 64 0 0 0 160 236Z'
/** Where the app signs the disc: inside the wreath at 6 o'clock, where the ponds leave room. */
const SIGN_MM = 27.3
const SIGN_DEG = 180

/** The D at the head of the app's name, small, along the circle inside the wreath, right side up at the bottom; and where the name goes. */
function signature(s: Sheet, name: DiscText): TextPlace {
  const { g, px, at } = s
  const sizeMm = 1.9
  const markMm = (sizeMm * 466) / 600
  const gapMm = sizeMm * 0.2
  const nameMm = textWide(name) * sizeMm
  const onDeg = (mm: number) => ((mm / SIGN_MM) * 180) / Math.PI
  // Anticlockwise from the start, the right way up at the bottom: the D first, on the left.
  const start = SIGN_DEG + onDeg((markMm + gapMm + nameMm) / 2)
  const markDeg = start - onDeg(markMm / 2)
  const [x, y] = at(SIGN_MM, markDeg)
  g.save()
  g.translate(x, y)
  g.rotate(rad(markDeg + 180))
  g.scale((sizeMm * px) / 600, (sizeMm * px) / 600)
  g.translate(-233, -300)
  g.fill(new Path2D(MARK_BAR))
  g.fill(new Path2D(MARK_DISC))
  g.restore()
  return { sizeMm, radiusMm: SIGN_MM, deg: start - onDeg(markMm + gapMm + nameMm / 2), inward: true }
}

/** The wreath round the hub: two branches meeting at top and bottom, every node with both its leaves, side shoots, tendrils and berries. */
function wreath(s: Sheet, rnd: Rng) {
  const { g, px, at } = s
  const leaf = (x: number, y: number, deg: number, scale: number, w: number) => {
    g.save()
    g.translate(x, y)
    g.rotate(rad(deg))
    g.scale((scale * px) / LEAF_UNIT, (scale * px) / LEAF_UNIT)
    g.beginPath()
    g.moveTo(0, 0)
    g.bezierCurveTo(w, -4, w, -10, 0, -14)
    g.bezierCurveTo(-w, -10, -w, -4, 0, 0)
    g.fill()
    g.restore()
  }
  const pair = (x: number, y: number, travel: number, scale: number) => {
    for (const sgn of [1, -1]) leaf(x, y, travel + sgn * rnd.between(32, 48), scale * rnd.between(0.92, 1.08), rnd.between(3, 3.8))
  }
  const line = (pts: [number, number][], widthMm: number) => {
    g.lineWidth = widthMm * px
    g.beginPath()
    pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)))
    g.stroke()
  }
  const phase = rnd.between(0, Math.PI * 2)
  const swell = rnd.between(0.4, 0.8)
  for (const side of [1, -1]) {
    const pts: [number, number][] = []
    for (let tr = rnd.between(6, 9); tr <= 172; tr += rnd.between(1.8, 2.2)) {
      const deg = 180 - side * tr
      pts.push(at(WREATH_MM + swell * Math.sin(rad(deg) * 5 + phase), deg))
    }
    line(pts, 0.21)
    for (let i = 1; i < pts.length - 2; i += rnd.pick([3, 3, 4])) {
      const [x, y] = pts[i]
      const [x2, y2] = pts[i + 1]
      const travel = (Math.atan2(x2 - x, -(y2 - y)) * 180) / Math.PI
      pair(x, y, travel, rnd.between(0.95, 1.15))
      // Beside the signature the branch stays bare of shoots, so nothing grows into it.
      const here = (Math.atan2(x - PICTURE_PX / 2, -(y - PICTURE_PX / 2)) * 180) / Math.PI
      const bySign = Math.abs(((here - SIGN_DEG + 540) % 360) - 180) < 30
      if (rnd.next() < 0.32 && !bySign) {
        // A side shoot, out or in, with small leaves of its own and one at its tip.
        const out = rnd.pick([1, -1])
        const steps = rnd.pick([2, 3])
        const lengthMm = rnd.between(4.5, 6.5)
        const dir = travel - side * out * rnd.between(35, 55)
        const shoot: [number, number][] = [[x, y]]
        for (let q = 1; q <= steps; q++) {
          const bend = rad(dir + rnd.between(-8, 8))
          const [bx, by] = shoot[q - 1]
          shoot.push([bx + Math.sin(bend) * (lengthMm / steps) * px, by - Math.cos(bend) * (lengthMm / steps) * px])
        }
        line(shoot, 0.155)
        for (let q = 1; q < steps; q++) pair(shoot[q][0], shoot[q][1], dir, 0.7)
        leaf(shoot[steps][0], shoot[steps][1], dir, 0.75, 3.2)
      }
      if (rnd.next() < 0.14 && !bySign) {
        // A tendril, curling tighter as it goes.
        const out = rnd.pick([1, -1])
        let dir = travel + out * rnd.between(50, 80)
        const curl = out * rnd.between(18, 26)
        const curlPts: [number, number][] = [[x, y]]
        for (let q = 0; q < 14; q++) {
          dir += curl * (0.4 + q / 10)
          const step = (1.2 - q * 0.06) * 0.55 * px
          const [cx, cy] = curlPts[curlPts.length - 1]
          curlPts.push([cx + Math.sin(rad(dir)) * step, cy - Math.cos(rad(dir)) * step])
        }
        line(curlPts, 0.155)
      }
      if (rnd.next() < 0.1) {
        // A berry beside the branch, inside or out.
        const deg = (Math.atan2(x - PICTURE_PX / 2, -(y - PICTURE_PX / 2)) * 180) / Math.PI + rnd.between(-1.5, 1.5)
        const [cx, cy] = at(WREATH_MM + rnd.pick([-2.6, 2.6]), deg)
        g.beginPath()
        g.arc(cx, cy, 0.29 * px, 0, Math.PI * 2)
        g.fill()
      }
    }
  }
}

/** A lotus or a leaf, lying on the disc: `size` across, mm, its centre at `rMm` and `deg`, `zMm` up. */
function lying(path: string, name: string, rMm: number, deg: number, size: number, zMm: number, rotationDeg: Vec3 = [0, 0, 0]): HoloSceneObject {
  return {
    kind: 'model',
    id: makeObjectId(),
    path,
    name,
    visible: true,
    positionMm: [round1(rMm * Math.sin(rad(deg))), round1(rMm * Math.cos(rad(deg))), round1(zMm)],
    rotationDeg: rotationDeg.map(round1) as Vec3,
    scaleMm: [round1(size), round1(size), round1(size)],
    style: defaultInkStyle(),
    motion: defaultModelMotion(),
  }
}

/**
 * A turn first about the model's own stem by `spinDeg`, then its face leaning `leanDeg` towards
 * `towardDeg` (clockwise from 12 o'clock), as the designer turns models (X, then Y, then Z: three's 'ZYX').
 */
function leaning(leanDeg: number, spinDeg: number, towardDeg: number): Vec3 {
  // About the line square to where it leans, so its face tips that way.
  const axis = new Vector3(-Math.cos(rad(towardDeg)), Math.sin(rad(towardDeg)), 0)
  const q = new Quaternion().setFromAxisAngle(axis, rad(leanDeg)).multiply(new Quaternion().setFromAxisAngle(new Vector3(0, 0, 1), rad(spinDeg)))
  const e = new Euler().setFromQuaternion(q, 'ZYX')
  return [(e.x * 180) / Math.PI, (e.y * 180) / Math.PI, (e.z * 180) / Math.PI]
}

/**
 * The pond at the top and at the bottom, as the contributor's own disc showed it best: a great
 * lotus just outside the pond's inner edge, leaning out, with leaves bedded down beneath it towards
 * the hub and to its sides, the biggest under it, and small flowers at its petals. Flowers
 * first, so they lie over the leaves.
 */
function ponds(rnd: Rng, input: ThanksDiscInput, lotus: string, leaf: string): HoloSceneObject[] {
  const inner = input.outerMm - POND_DEPTH_MM
  const flowers: HoloSceneObject[] = []
  const leaves: HoloSceneObject[] = []
  const spin = () => rnd.between(0, 360)
  /** Polar from disc mm, angles clockwise from 12 o'clock, as `lying` takes them. */
  const polar = (x: number, y: number): [number, number] => [Math.hypot(x, y), (Math.atan2(x, y) * 180) / Math.PI]
  for (const base of [0, 180]) {
    // "Out" is towards the rim; "across" runs along it.
    const out: [number, number] = [Math.sin(rad(base)), Math.cos(rad(base))]
    const across: [number, number] = [Math.cos(rad(base)), -Math.sin(rad(base))]
    const leafLean = () => leaning(rnd.between(...LEAF_LEAN_DEG), spin(), base + rnd.between(-LEAF_STRAY_DEG, LEAF_STRAY_DEG))
    const flowerLean = () => leaning(rnd.between(...FLOWER_LEAN_DEG), spin(), base + rnd.between(-FLOWER_STRAY_DEG, FLOWER_STRAY_DEG))

    // The great lotus, just outside the pond's inner edge, leaning out.
    const great = rnd.between(23, 26)
    const rf = inner + rnd.between(0.5, 1.5)
    const af = base + rnd.between(-6, 6)
    const [fx, fy] = [rf * Math.sin(rad(af)), rf * Math.cos(rad(af))]
    flowers.push(lying(lotus, input.lotusName, rf, af, great, 0, leaning(rnd.between(...GREAT_LEAN_DEG), spin(), base)))

    // Leaves bed down beneath it, towards the hub and to its sides: the big one under it.
    const taken: [number, number, number][] = []
    const bigLeaf = POND_DEPTH_MM - 0.5
    const bigAt = polar(...([0, 1].map((i) => [fx, fy][i] - out[i] * rnd.between(9, 11.5)) as [number, number]))
    leaves.push(lying(leaf, input.leafName, bigAt[0], bigAt[1] + rnd.between(-18, 18), bigLeaf, 0, leafLean()))
    taken.push([bigAt[0] * Math.sin(rad(bigAt[1])), bigAt[0] * Math.cos(rad(bigAt[1])), bigLeaf / 2])
    const sizes = Array.from({ length: 6 }, () => rnd.between(6.5, 11.5)).sort((a, b) => b - a)
    for (const size of sizes) {
      let spot: [number, number] | null = null
      for (let t = 0; t < 80 && !spot; t++) {
        const r = rnd.between(rf - 13, rf + 4)
        const deg = base + rnd.between(-32, 32)
        const [x, y] = [r * Math.sin(rad(deg)), r * Math.cos(rad(deg))]
        if (taken.every(([tx, ty, tr]) => Math.hypot(x - tx, y - ty) > (size / 2 + tr) * 0.6)) spot = [r, deg]
      }
      if (!spot) continue
      taken.push([spot[0] * Math.sin(rad(spot[1])), spot[0] * Math.cos(rad(spot[1])), size / 2])
      leaves.push(lying(leaf, input.leafName, spot[0], spot[1], size, 0, leafLean()))
    }

    // Small flowers at the great one's petals, to its sides and a little below.
    for (let k = 0; k < 3; k++) {
      const size = rnd.between(4.5, 6)
      const away = great * rnd.between(0.42, 0.72)
      const turn = rad(rnd.between(70, 125)) * (k % 2 ? 1 : -1)
      const x = fx + away * (out[0] * Math.cos(turn) + across[0] * Math.sin(turn))
      const y = fy + away * (out[1] * Math.cos(turn) + across[1] * Math.sin(turn))
      flowers.push(lying(lotus, input.lotusName, ...polar(x, y), size, 0, flowerLean()))
    }
  }
  return [...flowers, ...leaves]
}

/** The contributor disc as a new design: under a lamp to the right, one view group holding the words and the wreath over the ponds. */
export async function thanksScene(input: ThanksDiscInput): Promise<HoloScene> {
  const stream = (part: string) => seeded(`${input.login}/${part}`)
  const s = sheet(input.outerMm)
  const pondMid = input.outerMm - POND_DEPTH_MM / 2
  wreath(s, stream('wreath'))
  const across = 2 * input.outerMm
  const sign: DiscText = { text: 'Discratcher', font: 'sans', outline: 0 }
  const signed = signature(s, sign)
  /** Over a pond, centred across the band, and no wider than the pond. */
  const overPond = (text: string, sizeMm: number, deg: number) => {
    const t: DiscText = { text, font: 'sans', outline: 0.1 }
    return newText(t, { sizeMm: Math.min(sizeMm, (rad(2 * POND_HALF_DEG) * pondMid) / textWide(t)), radiusMm: pondMid, deg, inward: deg === 180 }, across)
  }
  const words = await Promise.all([
    overPond(input.login, 5.6, 0),
    overPond(input.thanks, 4.8, 180),
    ...nameRuns(stream('names').shuffle([...input.others]), input.outerMm).map((run) => newText(run.text, { sizeMm: NAME_MM, radiusMm: run.r, deg: run.deg, inward: false }, across)),
    newText(sign, signed, across),
  ])
  const kit = await call<{ picture: string; lotus: string; leaf: string }>('thanks_kit', { png: s.canvas.toDataURL('image/png') })
  const picture: HoloImage = {
    kind: 'picture',
    visible: true,
    colour: false,
    id: crypto.randomUUID(),
    path: kit.picture,
    name: input.wreathName,
    width: PICTURE_PX,
    height: PICTURE_PX,
    x: 0,
    y: 0,
    size: 1,
    rotationDeg: 0,
    invert: false,
    contrast: 0,
    brightness: 0,
    pixelated: false,
    repeat: false,
    repeatDensity: 100,
    repeatAngle: 0,
    repeatStagger: 0,
    stretchX: 1,
    stretchY: 1,
    ring: false,
  }
  const scene = emptyScene()
  scene.lampMm = [...LAMP_HELD_MM] as Vec3
  scene.distanceMm = DEFAULT_DISTANCE_MM
  // The least neutral colour: the models keep all the colour they can.
  scene.positions[0].neutral = 0
  // The words on top, so they lie over the ponds.
  scene.positions[0].items = [...words, picture, ...ponds(stream('pond'), input, kit.lotus, kit.leaf)]
  return scene
}
