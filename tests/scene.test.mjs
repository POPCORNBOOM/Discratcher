// A saved design read back: what files from before version 4 become. Run by `pnpm test`.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { serve } from './page.mjs'

let vite, scenes, tiltOf
before(async () => {
  vite = await serve()
  scenes = await vite.ssrLoadModule('/src/holo/scene.ts')
  ;({ tiltOf } = await vite.ssrLoadModule('/src/holo/animation.ts'))
})
after(() => vite.close())

const model = (id, more) => ({ kind: 'model', id, path: 'a.obj', name: id, visible: true, motion: { preset: 'spinY', vars: [{ name: 'angle', value: 30 }] }, ...more })
const picture = (id, more) => ({ kind: 'picture', id, name: id, path: 'a.png', width: 10, height: 10, ...more })
const v3 = (...items) => ({ version: 3, positions: [{ id: 'p', phiDeg: 0, items }] })
const angle = (m) => m.motion.preset === 'spinY' && Math.round(m.motion.vars[0].value * 10) / 10

test('real parallax becomes a turn, as deep and as white', () => {
  const [q] = scenes.validateScene(v3(model('a', { mode: 'real', parallax: 3.4, tiltDeg: 12, positionMm: [0, 40, -2] }), model('b', {}), model('c', { parallax: 40, scaleMm: 2 }))).positions
  assert.deepEqual(q.items.map(angle), [22.9, 13.5, 83.2])
  assert.equal(q.items[0].positionMm[2], -2)
  assert.equal(q.neutral, 1)
  assert.equal(tiltOf(q), 3.5, 'real parallax did not use its tilt')
})

test('the topmost moving thing gives the group its tilt, and keeps its own motion', () => {
  const [q] = scenes.validateScene(v3(
    model('real', { mode: 'real', tiltDeg: 9 }),
    model('hidden', { mode: 'transform', tiltDeg: 20, visible: false }),
    picture('film', { tiltDeg: 8, frames: [picture('f')] }),
    model('spun', { mode: 'transform', tiltDeg: 5 }),
  )).positions
  assert.equal(tiltOf(q), 8)
  assert.equal(q.items[3].motion.preset, 'spinY')
  assert.ok(!('tiltDeg' in q.items[2]) && !('mode' in q.items[3]))
})

test('designs with moved models and still pictures only are left as they were', () => {
  const [moved] = scenes.validateScene(v3(model('a', { mode: 'transform', tiltDeg: 0, positionMm: [0, 40, -14] }))).positions
  assert.equal(moved.neutral, undefined)
  assert.equal(angle(moved.items[0]), 30)
  assert.deepEqual(moved.items[0].positionMm, [0, 40, 0], 'its height did nothing')
  const [still] = scenes.validateScene(v3(picture('a'))).positions
  assert.equal(still.neutral, undefined)
  assert.equal(tiltOf(still), null)
})

test('a file with its models beside the positions comes along too', () => {
  const [q] = scenes.validateScene({ version: 2, positions: [{ id: 'p', phiDeg: 0 }], objects: [{ ...model('a', { mode: 'real', parallax: 5 }), positionId: 'p' }] }).positions
  assert.deepEqual(q.items.map(angle), [33.7])
})

test('this version reads back as it was', () => {
  const now = scenes.validateScene({ version: 4, positions: [{ id: 'p', phiDeg: 0, tiltDeg: 6, items: [model('a', {})] }] })
  assert.equal(now.positions[0].items[0].motion.preset, 'spinY')
  assert.equal(now.positions[0].neutral, undefined)
  assert.equal(tiltOf(now.positions[0]), 6)
  assert.deepEqual(scenes.validateScene(JSON.parse(JSON.stringify(now))), now)
})

test('DVD contrast survives a scene round trip on each picture', async () => {
  const { dvdTones } = await vite.ssrLoadModule('/src/types.ts')
  const items = dvdTones.map((dvdTone, i) => picture('pic' + i, { dvdTone }))
  const scene = { version: 4, positions: [{ id: 'p', phiDeg: 0, items }] }
  const [q] = scenes.validateScene(JSON.parse(JSON.stringify(scene))).positions
  assert.deepEqual(q.items.map(item => item.dvdTone ?? 'original'), dvdTones)
})
