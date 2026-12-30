// Pictures made from something, a depth or a video: what is kept of it, and where it goes. Run by `pnpm test`.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { serve } from './page.mjs'

let vite, scenes, anim, relief
before(async () => {
  vite = await serve()
  scenes = await vite.ssrLoadModule('/src/holo/scene.ts')
  anim = await vite.ssrLoadModule('/src/holo/animation.ts')
  relief = await vite.ssrLoadModule('/src/holo/relief.ts')
})
after(() => vite.close())

const layer = (id, more) => ({ id, name: 'n', path: `${id}.png`, width: 10, height: 10, x: 0.1, y: -0.3, size: 0.3, rotationDeg: 0, ...more })
const MADE = { kind: 'relief', path: 'src.png', width: 20, height: 10, colour: true, thickness: 0.4, depthMm: 6, motion: 'spinY', angleDeg: 20, rotationDeg: 0 }
const CLIP = { kind: 'video', path: '/v.mp4', startS: 1, endS: 3 }
const read = (...items) => scenes.validateScene({ version: scenes.SCENE_VERSION ?? 4, positions: [{ id: 'p', phiDeg: 0, items }] })
const film = (made, more) => ({ ...layer('a'), kind: 'picture', frameId: 'f0', frames: [layer('f1'), layer('f2')], made, ...more })

test('what a picture was made from, and whether it shows, is read back and copied', () => {
  const scene = read(film(MADE, { visible: false }), film(CLIP, { id: 'b' }))
  const [a, b] = scene.positions[0].items
  assert.deepEqual(a.made, MADE)
  assert.deepEqual(b.made, CLIP)
  assert.equal(a.visible, false)
  assert.equal(b.visible, true, 'one from an older file shows')
  const copy = scenes.cloneScene(scene)
  assert.deepEqual(copy, scene)
  copy.positions[0].items[0].made.depthMm = 1
  assert.equal(a.made.depthMm, 6, 'the copy shares it with the original')
})

test('only frames of nobody else are a sequence', () => {
  const [q] = read(film(undefined), film(CLIP, { id: 'b' }), film(MADE, { id: 'c' }), { ...layer('d'), kind: 'picture' }).positions
  assert.deepEqual(q.items.map((i) => anim.isSequence(i)), [true, false, false, false])
})

test('other frames keep the eye and forget what they were made from', () => {
  const [img] = read(film(CLIP, { visible: false })).positions[0].items
  const rows = anim.frameRows(img)
  assert.ok(rows.every((r) => !('made' in r) && !('visible' in r)))
  anim.setFrames(img, rows)
  assert.equal(img.visible, false)
  assert.equal(img.made, undefined)
})

test('what is hidden sets no tilt', () => {
  assert.equal(anim.tiltOf(read(film(CLIP, { visible: false })).positions[0]), null)
  assert.notEqual(anim.tiltOf(read(film(CLIP)).positions[0]), null)
})

test('a relief off the disc slides about its own place, however often it is placed', () => {
  const [img] = read(film(MADE)).positions[0].items
  const xs = () => anim.framesOf(img).map((f) => f.x)
  const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} is not ${b}`)
  relief.placeRelief(img, 120)
  const once = xs()
  near(once[1], 0.1)
  near(once[2] - once[0], (2 * 6 / 120) * Math.sin(Math.PI / 18))
  for (let i = 0; i < 20; i++) relief.placeRelief(img, 120)
  xs().forEach((x, i) => near(x, once[i]))
  img.made.depthMm = 0
  relief.placeRelief(img, 120)
  for (const x of xs()) near(x, 0.1)
})

test('raised in the editor a relief lies at its middle, and moving it there moves every frame alike', () => {
  const [img] = read(film(MADE)).positions[0].items
  relief.placeRelief(img, 120)
  const was = anim.framesOf(img).map((f) => f.x)
  const drawn = relief.reliefLayer(img, img.made)
  assert.ok(Math.abs(drawn.x - 0.1) < 1e-9)
  assert.equal(drawn.path, MADE.path)
  anim.wholeOf(img, drawn).x = drawn.x + 0.2
  anim.framesOf(img).forEach((f, i) => assert.ok(Math.abs(f.x - was[i] - 0.2) < 1e-9, `${f.x} was ${was[i]}`))
})

test('depth set while other frames are drawn is kept, and turning it still draws it again', async () => {
  const { reactive } = await import('vue')
  const [img] = reactive(read(film(MADE)).positions[0].items)
  const failed = []
  const r = relief.useRelief({ pictures: () => [img], read: async () => [], acrossMm: () => 120, step() {}, failed: (e) => failed.push(e) })
  const rest = (ms) => new Promise((done) => setTimeout(done, ms))
  r.changeRelief('a', { thickness: 0.7 })
  // The slider has rested and the frames are being drawn.
  await rest(230)
  assert.equal(r.reliefBusy.value, true)
  r.setDepth('a', 12)
  assert.equal(r.reliefOf(img).depthMm, 12)
  await rest(400)
  assert.deepEqual(failed, [])
  assert.equal(img.made.thickness, 0.7)
  assert.equal(img.made.depthMm, 12)
  assert.equal(r.reliefOf(img).depthMm, 12)
  const f = anim.framesOf(img)
  assert.ok(Math.abs(f[f.length - 1].x - f[0].x - 0.2 * Math.sin(Math.PI / 18)) < 1e-9)
  for (const x of f) x.rotationDeg = 30
  await rest(600)
  assert.equal(img.made.rotationDeg, 30)
  assert.equal(img.made.depthMm, 12)
})
