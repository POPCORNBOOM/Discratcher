// The way to a burn, through the real stores and the mock drive: which calibration is chosen for
// a disc, and that no image is made for a disc whose size nobody knows. Run by `pnpm test`.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { createServer } from 'vite'

// What the stores touch of a page.
const kept = {}
globalThis.localStorage = { getItem: (k) => kept[k] ?? null, setItem: (k, v) => (kept[k] = v), removeItem: (k) => delete kept[k] }
globalThis.window = globalThis
globalThis.addEventListener ??= () => {}
globalThis.matchMedia = () => ({ matches: false, addEventListener() {} })
globalThis.document = {
  documentElement: { style: { setProperty() {} }, setAttribute() {}, dataset: {}, classList: { toggle() {} } },
  addEventListener() {}, querySelector: () => null, createElement: () => ({ style: {}, getContext: () => null }),
}

let vite, api, catalog, tools, words, useStudio, useProcess, pinia
before(async () => {
  vite = await createServer({ server: { middlewareMode: true, hmr: false, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } })
  const load = (path) => vite.ssrLoadModule(path)
  ;({ useStudio } = await load('/src/stores/studio.ts'))
  ;({ useProcess } = await load('/src/stores/process.ts'))
  api = await load('/src/api.ts')
  catalog = await load('/src/catalog.ts')
  tools = await load('/src/disc.ts')
  words = { ...(await load('/src/i18n/index.ts')), ...(await load('/src/messages.ts')), ...(await load('/src/reportable.ts')) }
  pinia = await import('pinia')
})
after(() => vite.close())

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const tick = () => new Promise((r) => setTimeout(r, 5))
const calibration = (id, stamperCode, mediaId = 'X', more = {}) => ({ id, stamperCode, mediaId, brand: '', outerRadiusMm: 58, basePitchUm: 1, createdAt: '2026-01-01T00:00:00Z', ...more })
async function studio(presets) {
  for (const p of await api.call('get_presets')) await api.call('delete_preset', { id: p.id })
  for (const preset of presets) await api.call('save_preset', { preset })
  globalThis.__mockDisc = 'none'
  pinia.setActivePinia(pinia.createPinia())
  const s = useStudio()
  s.driveKey = 'd'
  await s.refreshPresets()
  await tick()
  return s
}
/** The drive list a poll brings with this disc in it, several times over as polling does. */
async function put(s, mediaId, more = {}) {
  for (let i = 0; i < 3; i++) {
    s.drives = [{ key: 'd', id: 'd', vendor: 'v', product: 'p', mediaPresent: !!mediaId || !!more.mediaType, mediaType: 'DVD-R', mediaId, disc: 'blank', probing: false, writeSpeeds: [4], imageSectors: 1, ...more }]
    await tick()
  }
}
async function mockDisc(s, state) {
  globalThis.__mockDisc = state
  s.driveKey = 'mock-1'
  await s.refreshDrives(true)
  await tick()
}
/** Opens the burn page. `made` gets the size each image was asked for; making one ends the run. */
function burnPage(s, made, usesCalibration = true) {
  const p = useProcess()
  const plan = () => ({ title: 't', note: '', fileName: 'x', prepareLabel: '', prepare: async (_path, _ctx, sectors) => { made.push(sectors); throw 'made' }, mid: s.preset?.mediaId, ...(usesCalibration ? { remake: plan } : {}) })
  p.openBurn(plan())
  return p
}

test('several codes for the MID and none burned before: the user picks', async () => {
  const s = await studio([calibration('a', 'AAA'), calibration('b', 'BBB')])
  assert.equal(s.presetId, 'a')
  await put(s, 'X')
  assert.equal(s.presetId, '')
  assert.equal(s.view, 'home')
  await s.refreshPresets()
  await tick()
  assert.equal(s.presetId, '')
  s.choosePreset('b')
  await put(s, 'X')
  assert.equal(s.presetId, 'b')
})

test('one code for the MID is chosen, spelled any way', async () => {
  const s = await studio([calibration('a', 'AAA'), calibration('a2', 'a-a a'), calibration('z', 'ZZZ', 'Y')])
  s.choosePreset('z')
  await put(s, 'X')
  assert.ok(['a', 'a2'].includes(s.presetId))
})

test('several codes: the one burned last', async () => {
  const s = await studio([calibration('a', 'AAA', 'X', { burnedAt: '2026-01-02T00:00:00Z' }), calibration('b', 'BBB', 'X', { burnedAt: '2026-02-02T00:00:00Z' }), calibration('c', 'CCC')])
  await put(s, 'X')
  assert.equal(s.presetId, 'b')
})

test('calibrations without a code cannot be told apart', async () => {
  const s = await studio([calibration('a', ''), calibration('b', '')])
  await put(s, 'X')
  assert.equal(s.presetId, '')
})

test('a pick by hand stays until a disc of another MID goes in', async () => {
  const s = await studio([calibration('a', 'AAA'), calibration('z', 'ZZZ', 'Y'), calibration('w', 'WWW', 'W')])
  await put(s, 'X')
  assert.equal(s.presetId, 'a')
  s.choosePreset('w')
  await put(s, 'X')
  await put(s, '', { probing: true, disc: 'none' })
  await put(s, 'X')
  await put(s, '', { mediaPresent: false, disc: 'none' })
  await put(s, 'X')
  assert.equal(s.presetId, 'w')
  await put(s, 'Y')
  assert.equal(s.presetId, 'z')
})

test('no calibration for the disc: the library opens', async () => {
  const s = await studio([calibration('z', 'ZZZ', 'Y')])
  await put(s, 'X')
  assert.equal(s.view, 'models')
})

test('a disc swapped just before Start is not burned with a calibration nobody checked', async () => {
  const s = await studio([calibration('a', 'AAA'), calibration('m', 'MMM', 'CMC MAG. AM3')])
  await put(s, 'X')
  const made = []
  const p = burnPage(s, made)
  globalThis.__mockDisc = 'blank'
  s.driveKey = 'mock-1'
  await p.start()
  assert.deepEqual([p.status, made.length, s.presetId], ['confirm', 0, 'm'])
  await p.start()
  assert.equal(made.length, 1)
})

test('the image is as long as the disc in the drive, whatever the calibration was made on', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3', { totalSectors: 2297888 })])
  await mockDisc(s, 'blank')
  const made = []
  const p = burnPage(s, made)
  globalThis.__mockDisc = 'none'
  await p.start()
  assert.deepEqual([p.status, made.length], ['confirm', 0])
  // Still being read: waited for, with nothing to press again.
  globalThis.__mockDisc = 'probing'
  const started = p.start()
  await sleep(250)
  assert.deepEqual([p.status, made.length], ['confirm', 0])
  globalThis.__mockDisc = 'blank'
  await started
  assert.deepEqual(made, [2295104])
})

/** A burn page whose image is made, with `during` run as it is; counts the images and the writes. */
function wholeBurn(s, during = async () => {}, more = {}) {
  const p = useProcess()
  p.listen()
  const done = { made: [], writes: 0 }
  api.mockDev.on('burn://progress', ({ percent }) => { if (percent === 0) done.writes++ })
  p.openBurn({
    title: 't', note: '', fileName: 'x', prepareLabel: '', mid: s.preset?.mediaId,
    prepare: async (_path, _ctx, sectors) => { done.made.push(sectors); await during(done.made.length) },
    ...more,
  })
  return [p, done]
}
async function until(what) {
  for (let i = 0; i < 400 && !what(); i++) await sleep(20)
  assert.ok(what())
}

test('a drive that drops out while the image is made is waited for, and the burn goes on', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'blank')
  const [p, done] = wholeBurn(s, async () => {
    globalThis.__mockDisc = 'nodrive'
    setTimeout(() => (globalThis.__mockDisc = 'busy'), 200)
    setTimeout(() => (globalThis.__mockDisc = 'blank'), 500)
  })
  await p.start()
  assert.deepEqual([p.status, p.failure, done], ['done', '', { made: [2295104], writes: 1 }])
})

test('another disc put in while the image is made is asked about, and gets an image of its own size', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'blank')
  const swap = async (n) => { if (n === 1) api.mockDev.setMockDisc('mini') }
  let [p, done] = wholeBurn(s, swap)
  let run = p.start()
  await until(() => p.pendingAsk)
  p.answerAsk(false)
  await run
  assert.deepEqual([p.status, done.writes], ['failed', 0])
  // The user said no, which is told but is no failure to report.
  assert.deepEqual([p.stopped, p.canReport, p.failure], [true, false, words.t('burn.midDeclined')])
  p.close()

  api.mockDev.setMockDisc('blank')
  await s.refreshDrives(true)
  ;[p, done] = wholeBurn(s, swap)
  run = p.start()
  await until(() => p.pendingAsk)
  p.answerAsk(true)
  await run
  assert.deepEqual([p.status, done], ['done', { made: [2295104, 713936], writes: 1 }])
})

test('a wait for the drive can be stopped, and nothing is written after', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'blank')
  const [p, done] = wholeBurn(s, async () => { globalThis.__mockDisc = 'nodrive' })
  const run = p.start()
  await until(() => done.made.length)
  await sleep(200)
  assert.deepEqual([p.stepIndex, p.dangerous], [1, false])
  p.stop()
  await run
  assert.equal(done.writes, 0)
  // Nothing was lost, so nothing is said to be.
  assert.equal(p.status, 'idle')
})

test('a write that fails is not repeated by itself, and a retry erases and writes the same image', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'rw')
  const [p, done] = wholeBurn(s)
  const run = p.start()
  await until(() => p.written > 0.1)
  assert.ok(p.dangerous)
  p.stop()
  await run
  assert.deepEqual([p.status, done.writes], ['failed', 1])
  assert.deepEqual([p.stopped, p.canReport, p.failure], [true, false, words.t('process.terminatedRw')])
  assert.equal(s.drive.disc, 'erasable')
  p.redo.run()
  await until(() => p.status === 'done')
  assert.deepEqual(done, { made: [2295104], writes: 2 })
})

test('a failure is a sentence with its detail behind it, and says itself whether it is worth a report', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'blank')
  const failWith = async (message) => {
    const [p] = wholeBurn(s, async () => { throw message })
    await p.start()
    const seen = [p.stopped, p.canReport, words.sentenceOf(p.failure), words.detailOf(p.failure)]
    p.close()
    return seen
  }
  const detail = 'WRITE(10), status 0x02, sense 04/44/00'
  assert.deepEqual(await failWith(`${words.t('drive.hardware')}\n${detail}`), [false, true, words.t('drive.hardware'), detail])
  assert.deepEqual(await failWith(words.t('file.noRoom', { need: '4.7', free: '1.0' })), [false, false, words.t('file.noRoom', { need: '4.7', free: '1.0' }), ''])
  // Not the app's own words: a fault in it.
  assert.deepEqual(await failWith(new Error('x is undefined')), [false, true, words.t('app.internal'), 'Error: x is undefined'])
})

test('no image is made for a disc whose size the drive does not say', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3', { totalSectors: 2297888 })])
  await mockDisc(s, 'unsized')
  assert.ok(tools.canBurn(s.drive) && tools.sizeUnknown(s.drive))
  const made = []
  const p = burnPage(s, made)
  await p.start()
  assert.deepEqual([p.status, made.length], ['confirm', 0])
})

test('a written disc that does not name its whole size is erased first and then asked', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'unsized-rw')
  const made = []
  const p = burnPage(s, made)
  await p.start()
  assert.equal(globalThis.__mockDisc, 'blank-rw')
  assert.deepEqual(made, [2295104])
})

test('burning a rewritable disc again never writes an image of the wrong length', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'mini')
  const made = []
  const p = useProcess()
  p.openBurn({
    title: 't', note: '', fileName: 'x', prepareLabel: '', mid: s.preset?.mediaId,
    prepare: async (_path, _ctx, sectors) => { if (made.push(sectors) > 1) throw 'made' },
    after: [{ label: 'fails', estimate: () => 1, run: async () => { throw 'failed' } }],
  })
  await p.start()
  globalThis.__mockDisc = 'unsized-rw'
  await s.refreshDrives(true)
  assert.equal(p.status, 'failed')
  p.redo.run()
  await until(() => p.status === 'confirm' || made.length > 1 || p.pendingAsk)
  assert.deepEqual(made, [713936, 2295104])
})

test('a finished burn leaves its record on the calibration, and rating and sharing carry it', async () => {
  const s = await studio([calibration('m', 'MMM', 'CMC MAG. AM3')])
  await mockDisc(s, 'blank')
  const p = useProcess()
  p.openBurn({ title: 't', note: '', fileName: 'x', prepareLabel: '', prepare: async () => {}, mid: s.preset?.mediaId, onBurned: (r) => s.markBurned(s.preset, r) })
  await p.start()
  await new Promise((r) => setTimeout(r, 300))
  assert.deepEqual([p.status, p.failure], ['done', ''])
  const burned = s.presets.find((x) => x.id === 'm')
  assert.deepEqual(burned.burnRecord, { appVersion: '0.0.0-dev', system: 'macOS 27', driveModel: 'HL-DT-ST DVDRAM GUD1N 1.01', mediaId: 'CMC MAG. AM3' })
  const sent = (url) => JSON.parse(new URL(url).searchParams.get('data'))
  assert.equal(sent(catalog.ratingUrl('7', 4, p.burnRecord)).burn.system, 'macOS 27')
  const shared = sent(catalog.contributionUrl(burned))
  assert.ok(shared.burnRecord && !('burnedAt' in shared))
})

test('a design says how many bytes its files get; one that kept a radius is read as the bytes inside it', async () => {
  const { validateScene } = await vite.ssrLoadModule('/src/holo/scene.ts')
  const data = (d) => validateScene({ version: 3, positions: [{ id: 'p', phiDeg: 0, items: [] }], data: { sources: [], ...d } }).data
  assert.deepEqual(data({ roomBytes: 5e8 }), { sources: [], roomBytes: 5e8 })
  const { roomBytes, ...rest } = data({ outerMm: 30 })
  assert.deepEqual(rest, { sources: [] })
  // (30² - 24.17²) π mm², at a sector for 5.157 mm of a 0.734 µm track.
  assert.ok(Math.abs(roomBytes / 2 ** 20 - 511) < 10, String(roomBytes / 2 ** 20))
  assert.equal(data({}), undefined)
})
