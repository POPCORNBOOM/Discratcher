// Development stand-in for the native commands. Never bundled into a released app.
import type { CatalogEntry } from './catalog'
import { DEFAULT_DISTANCE_MM, DEFAULT_HEAD_SPAN_MM, DEFAULT_TILT_DEG, LAMP_HELD_MM, REFERENCE_BYTES_PER_R2 } from './holo/constants'
import { buildMockGemBuffer, buildSampleStarBuffer } from './holo/sampleMesh'
import { sceneToDiscVec3, viewerEyeDiscMm } from './holo/scene'
import { t } from './i18n'
import type { DiscGeometryPreset } from './types'
const handlers = new Map<string, Set<(p: unknown) => void>>()
const emit = (e: string, p: unknown) => handlers.get(e)?.forEach((h) => h(p))
export function on(e: string, cb: (p: unknown) => void) {
  if (!handlers.has(e)) handlers.set(e, new Set())
  handlers.get(e)!.add(cb)
  return () => handlers.get(e)!.delete(cb)
}
/**
 * Every state of the drive and its disc that can be stood in for. `stuck` and `busy` are the drive
 * not answering, `unsized` a disc whose size it does not say, `overwrite` a DVD+RW written over in
 * place as on Linux, `swapped` a blank disc in another drive.
 */
export type MockDisc =
  | 'nodrive' | 'stuck' | 'busy' | 'none' | 'probing'
  | 'blank' | 'mini' | 'cd' | 'othermid' | 'nospeed' | 'unsized' | 'swapped'
  | 'blank-rw' | 'rw' | 'unsized-rw' | 'overwrite'
  | 'written' | 'other' | 'unreadable' | 'unsupported'
// Set from the console to try each state.
declare global { var __mockDisc: MockDisc | undefined; var __mockMid: string | undefined }
const media = () => globalThis.__mockDisc ?? 'none'
/** Names the disc in the drive, as the system does each one put in. */
let discsPut = 0
/** A rewritable disc burned here holds what was burned, not something else. */
let burnedRw = false
/** Browser-only: put a disc in the mock drive so the whole flow can run. */
export function setMockDisc(state: MockDisc) {
  globalThis.__mockDisc = state
  discsPut++
  burnedRw = false
}
/** The drive list for the state it is in, sized as disc-core does on macOS. */
function mockDrives() {
  const m = media()
  if (m === 'stuck' || m === 'busy' || m === 'nodrive') return []
  const written = m === 'written' || m === 'other' || m === 'unreadable'
  const erasable = m === 'rw' || m === 'unsized-rw' || m === 'overwrite'
  const rewritable = erasable || m === 'blank-rw'
  const out = m === 'none' || m === 'probing'
  const unsized = m === 'unsized' || m === 'unsized-rw'
  const totalSectors = out || unsized ? 0 : m === 'cd' ? 359843 : m === 'mini' ? 713936 : 2295104
  const disc = out ? 'none' : m === 'unsupported' ? 'unsupported' : written ? 'written' : erasable ? 'erasable' : 'blank'
  const burnable = disc === 'blank' || disc === 'erasable'
  const drive = {
    key: 'mock-1', id: 'mock-1', vendor: 'HL-DT-ST', product: 'DVDRAM GUD1N', revision: '1.01',
    mediaPresent: m !== 'none',
    mediaType: m === 'none' ? 'None' : m === 'cd' ? 'CD-R' : m === 'unsupported' ? 'BD-R' : rewritable || m === 'probing' ? 'DVD+RW' : 'DVD-R',
    mediaId: out || m === 'cd' || m === 'unsupported' ? '' : m === 'othermid' ? 'MOCK-OTHER-MID' : globalThis.__mockMid || 'CMC MAG. AM3',
    totalSectors, isBlank: disc === 'blank',
    writeSpeeds: m === 'cd' ? [10, 16, 24] : rewritable ? [2, 4] : m === 'probing' || !burnable ? [] : undefined,
    // Below the slowest there is, which leaves nothing to offer.
    maxWriteSpeed: m === 'nospeed' ? 1 : undefined,
    supported: !out && m !== 'unsupported', disc, rewritable, probing: m === 'probing',
    discId: m === 'none' ? undefined : `mock:${discsPut}`,
    eraseFirst: erasable && m !== 'overwrite',
    // A CD leaves 64 sectors at the outer edge.
    imageSectors: !burnable ? 0 : m === 'cd' ? totalSectors - 64 : totalSectors,
  }
  if (m === 'swapped') return [{ ...drive, key: 'mock-9', id: 'mock-9', product: 'BU40N' }]
  if (!globalThis.__mockSecondDrive) return [drive]
  return [drive, { ...drive, key: 'mock-2', id: 'mock-2', vendor: 'PIONEER', product: 'BD-RW BDR-XD07', revision: '1.00', mediaPresent: false, mediaType: 'None', mediaId: '', totalSectors: 0, isBlank: false, supported: false, disc: 'none', rewritable: false, probing: false, imageSectors: 0, discId: undefined, eraseFirst: false }]
}
/** Nothing but the disc the page showed is written or erased. */
function agreedDisc(id: string | undefined) {
  if (mockDrives()[0]?.discId !== id) throw t('disc.replaced')
}
const mockLook = () => ({ drives: mockDrives(), trouble: media() === 'stuck' || media() === 'busy' ? media() : null })
/** As disc-core does it: on once the drive knows its disc, an empty tray an answer after `emptySeconds`. */
async function mockSettle(emptySeconds = 0) {
  stop = false
  for (let waited = 0; ; waited += 0.1) {
    if (stop) throw 'cancelled'
    const m = media()
    const seen = m === 'nodrive' ? 'gone' : m === 'probing' ? 'settling' : m === 'none' ? 'empty' : m === 'stuck' || m === 'busy' ? m : 'ready'
    if (seen === 'ready' || (seen === 'empty' && waited >= emptySeconds)) {
      if (waited) emit('drive://waiting', ['ready', 0])
      return mockLook()
    }
    emit('drive://waiting', [seen, waited])
    await wait(100)
  }
}
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms))
const demo = {
  id: 'mock-reference',
  driveModel: 'HL-DT-ST DVDRAM GUD1N 1.01', mediaId: 'CMC MAG. AM3', stamperCode: 'CMDR47G-CFMWMO3-0237 L110',
  totalSectors: 2295104, channelBitLengthNm: 133.3, innerRadiusMm: 24.173325346, outerRadiusMm: 57.878686008,
  pitchLinear: -1.85716e-5, pitchQuadratic: 1.191945e-4, pitchCubic: -1.373621e-4, basePitchUm: 0.7340606,
  rmsResidualDeg: 0.402, measuredSpanMm: [25.292, 56.914], createdAt: '2026-11-06T21:53:00+08:00',
}
/** Two sequences: one bright at the top of the disc, one dark for the rest. */
function mockWeights(grid: number): ArrayBuffer {
  // One option layer, then the flat layer, left empty (`turntable::weight_layers`).
  const out = new Uint8Array(8 + 2 * grid * grid * 4)
  new Uint32Array(out.buffer, 0, 2).set([grid, 2])
  for (let i = 0; i < grid * grid; i++) {
    const top = Math.floor(i / grid) < grid / 4 && Math.abs((i % grid) / grid - 0.5) < 0.1
    out.set(top ? [255, 0] : [0, 255], 8 + i * 4)
  }
  return out.buffer
}
function mockTables(): ArrayBuffer {
  const [options, gt, gr, groove] = [2, 400, 64, 64]
  // No carve levels in the mock (`turntable::response_tables`).
  const out = new ArrayBuffer(32 + (options * gt * gr + groove) * 12)
  new Uint32Array(out, 0, 5).set([options, gt, gr, groove, 0])
  new Float32Array(out, 20, 3).set([2, 0.01, 0.153])
  const rgb = new Float32Array(out, 32)
  for (let i = 0; i < gt * gr; i++) {
    const g = (Math.floor(i / gr) / (gt - 1)) * 2
    const v = Math.exp(-(((g - 0.35) / 0.12) ** 2))
    rgb.set([v, v * 0.8, v * 0.6], i * 3)
  }
  return out
}
let saved: { id: string }[] = []
const log: { id: string }[] = []
let stop = false
let mockTemp = ''
const holoScenes = new Map<string, string>()
/** The user's saved templates, by name: each a design's scene as JSON. */
const templates = new Map<string, string>()
/** A template downloaded from the library keeps the entry it came from. */
const templateSources = new Map<string, unknown>()
let lastSavedDesignDir = '/Users/demo/Documents/My design'
// One that was moved away, to try relocating.
let recentDesigns: { dir: string; openedMs: number }[] = [{ dir: '/Users/demo/Old/Moved design', openedMs: Date.now() - 86400000 }]
function rememberRecent(dir: string) {
  recentDesigns = [{ dir, openedMs: Date.now() }, ...recentDesigns.filter((r) => r.dir !== dir)].slice(0, 12)
}
const listRecents = () => recentDesigns.map((r) => ({ ...r, found: holoScenes.has(r.dir) }))
export function lastDesignDir(): string {
  return lastSavedDesignDir
}
const normalizeDir = (p: string) => p.replace(/[\\/]+$/, '')
const disc = (size: number, dark: number) => {
  const c = document.createElement('canvas')
  c.width = c.height = size
  const g = c.getContext('2d')!
  const s = size / 2
  g.translate(s, s)
  g.fillStyle = '#e8e8e8'
  g.beginPath(); g.arc(0, 0, s * 0.98, 0, 7); g.fill()
  for (let i = 0; i < 12; i++) {
    g.rotate(Math.PI / 6)
    g.fillStyle = `rgb(${dark},${dark},${dark})`
    g.beginPath(); g.ellipse(s * 0.62, 0, s * 0.22, s * 0.06, 0, 0, 7); g.fill()
  }
  g.globalCompositeOperation = 'destination-out'
  g.beginPath(); g.arc(0, 0, s * 0.25, 0, 7); g.fill()
  return c.toDataURL()
}
// Set from the console to plug in a second, empty drive.
declare global { var __mockSecondDrive: boolean | undefined }
// Set from the console to try a failed connection.
declare global { var __mockOffline: boolean | undefined; var __mockCalibrationFails: boolean | undefined }
/** Contributions "opened on GitHub" while in the browser, so the library can return them. */
const contributed: DiscGeometryPreset[] = []
const library = () => [{ ...demo, id: 'issue-1', mediaId: 'DEMO', brand: 'Verbatim', basePitchUm: 0.7401, stamperCode: 'TEST-0001 A', measuredSpanMm: [25.3, 56.9] as [number, number] } as DiscGeometryPreset, ...contributed]
/** The published index: search fields only, the way the workflow splits it. */
export async function index(): Promise<CatalogEntry[]> {
  await wait(300)
  if (globalThis.__mockOffline) throw new Error('offline')
  const [demo, ...mine] = library()
  const entry = (p: DiscGeometryPreset, contributor: string, rating: CatalogEntry['rating']): CatalogEntry => ({
    id: p.id, stamperCode: p.stamperCode, mediaId: p.mediaId, brand: p.brand ?? '', basePitchUm: p.basePitchUm,
    size: p.outerRadiusMm > 45 ? 12 : 8, createdAt: p.createdAt, contributor, verified: true, rating,
  })
  return [entry(demo, 'demo-user', { average: 4.5, count: 6 }), ...mine.map((p) => entry(p, 'you', null))]
}
/** The published folder for one calibration: everything the app needs to burn it. */
export async function preset(id: string): Promise<DiscGeometryPreset> {
  await wait(200)
  if (globalThis.__mockOffline) throw new Error('offline')
  const hit = library().find((p) => p.id === id)
  if (!hit) throw new Error('HTTP 404')
  return hit
}
declare global { var __mockOpened: string | undefined; var __mockExported: string | undefined }
declare global { var __mockLocales: { name: string; content: string }[] | undefined }
export const openUrl = (url: string) => {
  globalThis.__mockOpened = url
  // A contribution is a pre-filled issue form. Keep what it carries so a later search
  // finds it: the point of the browser flow is to walk calibration → contribution.
  try {
    const raw = new URL(url).searchParams.get('data')
    if (!raw) return
    const data = JSON.parse(raw)
    if ('score' in data) return
    if (contributed.some((p) => p.stamperCode === data.stamperCode)) return
    contributed.push({ ...data, id: `issue-mock-${contributed.length + 1}` } as DiscGeometryPreset)
  } catch {
    // A malformed form is the caller's bug; the flow itself still succeeded.
  }
}
/** What the page has kept or been given to draw, by path: thumbnails for `analyze_artwork`. */
const keptPictures: Record<string, string> = {}
let mockDepth = false
let mockMcp = false
let mockPort = 41837
let mockAllow = { view: true, edit: true, render: true, files: true, prepare: true, disc: false }
const mcpStateNow = () => ({ enabled: mockMcp, running: mockMcp, port: mockPort, defaultPort: 41837, url: `http://127.0.0.1:${mockPort}/mcp`, allow: mockAllow, trouble: null })
declare global { var __mockVideo: ArrayBuffer | undefined; var __mockDepth: ArrayBuffer | undefined; var __mockRenders: Record<string, string> | undefined; var __mockReplies: unknown[] | undefined; var __mockAsk: ((name: string, args?: unknown) => void) | undefined }
// From the console: call a tool as an assistant would, and read `__mockReplies`.
globalThis.__mockAsk = (name, args = {}) => emit('mcp://call', { id: Date.now(), name, args })
/** Pictures drawn from texts, by the path they were given. */
const drawnTexts: Record<string, string> = {}
export async function call(cmd: string, a: Record<string, any>): Promise<unknown> {
  switch (cmd) {
    case 'list_optical_drives': return mockLook()
    case 'settle_drive': return mockSettle(a.emptySeconds)
    case 'system_info': return { os: 'macos', arch: 'aarch64', system: 'macOS 27', appVersion: '0.0.0-dev' }
    case 'eject_disc': setMockDisc('none'); return null
    case 'erase_disc': {
      agreedDisc(a.discId)
      await wait(300)
      setMockDisc('blank-rw')
      return mockLook()
    }
    case 'user_locales': return { dir: '/Users/demo/Library/Application Support/discratcher/locales', files: globalThis.__mockLocales ?? [], problems: [] }
    case 'inspect_burned_disc': await mockSettle(Infinity) // falls through
    case 'inspect_disc':
      return ({ written: 'calibration', other: 'other', unreadable: 'unreadable', unsupported: 'unsupported' } as Record<string, string>)[media()] ?? { none: 'none', blank: 'blank', erasable: burnedRw ? 'calibration' : 'other' }[mockDrives()[0]?.disc ?? 'none'] ?? 'none'
    case 'check_calibration_disc':
      return { sectors: media() === 'mini' ? 713936 : 2295104, foreign: false, unreadable: 0 }
    case 'get_presets': return saved
    case 'save_preset': saved = [...saved.filter((p) => p.id !== a.preset.id), a.preset]; return null
    case 'delete_preset': saved = saved.filter((p) => p.id !== a.id); return null
    case 'export_preset': globalThis.__mockExported = a.path; return null
    case 'export_dis_preset': globalThis.__mockExported = a.path; return 0.42
    case 'holo_data_area': {
      // About 60 MB a file, laid out from 24.17 mm on the reference disc.
      const files = a.data.sources.length, bytes = files * 60 * 2 ** 20
      const maxBytes = Math.round((55.88 ** 2 - 24.17 ** 2) * REFERENCE_BYTES_PER_R2)
      const room = Math.max(bytes, Math.min(a.data.roomBytes ?? 0, maxBytes))
      return { files, bytes, maxBytes, outerMm: Math.sqrt(24.17 ** 2 + room / REFERENCE_BYTES_PER_R2) }
    }
    case 'read_preset_file': return [
      { name: 'CMC MAG. AM3 (56-rung Full-Span Cubic)', preset: { ...demo, id: '', stamperCode: '', mediaId: '', driveModel: '', createdAt: '' } },
      { name: 'Ritek F1', preset: { ...demo, id: '', stamperCode: '', mediaId: '', driveModel: '', createdAt: '', innerRadiusMm: 24.0631, outerRadiusMm: 58.1981, pitchLinear: 0, pitchQuadratic: 0, pitchCubic: 0, basePitchUm: 0.7453 } },
    ]
    case 'complete_preset': {
      const p = a.preset
      if (![p.innerRadiusMm, p.outerRadiusMm, p.channelBitLengthNm, p.pitchLinear, p.pitchQuadratic, p.pitchCubic].every(Number.isFinite) || !(p.totalSectors > 0)) throw t('import.incomplete')
      if (!(p.outerRadiusMm > p.innerRadiusMm)) throw t('import.impossible')
      return { ...p, basePitchUm: p.basePitchUm || 0.74 }
    }
    case 'text_picture_save': {
      const path = `/cache/text/text-${Object.keys(drawnTexts).length + 1}.png`
      drawnTexts[path] = a.png
      return path
    }
    case 'frame_save': {
      const path = `/cache/frames/video-${Object.keys(keptPictures).length + 1}.jpg`
      keptPictures[path] = a.picture
      return path
    }
    case 'read_video':
      if (!globalThis.__mockVideo) throw t('file.missing', { name: 'video.mp4' })
      return globalThis.__mockVideo
    case 'picture_url': return keptPictures[a.imagePath] ?? disc(1024, 30)
    case 'render_folder': return `${a.parent ?? '/cache/renders'}/${a.name}`
    case 'render_save': (globalThis.__mockRenders ??= {})[a.path] = a.png; return null
    case 'depth_model': return mockDepth ? 99060839 : null
    case 'depth_model_install':
      stop = false
      for (let p = 0; p <= 100; p += 10) {
        if (stop) { stop = false; throw 'cancelled' }
        emit('job://progress', p)
        await wait(80)
      }
      mockDepth = true
      return null
    case 'depth_model_remove': mockDepth = false; return null
    case 'relief_depth': {
      await wait(150)
      if (globalThis.__mockDepth) return globalThis.__mockDepth
      // A hill in the middle.
      const n = 128, bytes = new ArrayBuffer(8 + n * n * 4)
      new Uint32Array(bytes, 0, 2).fill(n)
      new Float32Array(bytes, 8).forEach((_, i, near) => (near[i] = Math.max(0, 1 - Math.hypot((i % n) / n - 0.5, Math.floor(i / n) / n - 0.5) * 2.2)))
      return bytes
    }
    case 'relief_frames': {
      await wait(150)
      const frames = Array.from({ length: a.relief.frames }, (_, k) => `/cache/frames/relief-${a.relief.motion}-${a.relief.angleDeg}-${a.relief.thickness}-${k + 1}.jpg`)
      return { width: 1024, height: 1024, frames }
    }
    case 'model_frames': {
      await wait(150)
      return { x: 0, y: -0.35, size: 0.2, width: 100, height: 100, frames: Array.from({ length: 40 }, (_, k) => `/cache/frames/model-${k + 1}.png`) }
    }
    case 'scene_check': return null
    case 'mcp_state': return mcpStateNow()
    case 'mcp_enable': mockMcp = !!a.on; return mcpStateNow()
    case 'mcp_port': mockPort = a.port; return mcpStateNow()
    case 'mcp_allow': mockAllow = a.allow; return mcpStateNow()
    case 'mcp_reply': (globalThis.__mockReplies ??= []).push(a); return null
    case 'analyze_artwork':
      if (keptPictures[a.imagePath]) return { width: 640, height: 360, darkRatio: 0.3, suggestInvert: false, maxBlackRunPx: 10, thumbnail: keptPictures[a.imagePath] }
      if (drawnTexts[a.imagePath]) return { width: 1200, height: 288, darkRatio: 0.1, suggestInvert: false, maxBlackRunPx: 10, thumbnail: drawnTexts[a.imagePath] }
      if (String(a.imagePath).startsWith('data:')) return { width: 2048, height: 2048, darkRatio: 0.1, suggestInvert: false, maxBlackRunPx: 10, thumbnail: a.imagePath }
      return { width: 2048, height: String(a.imagePath).includes('wide') ? 1024 : 2048, darkRatio: 0.41, suggestInvert: true, maxBlackRunPx: 86, thumbnail: disc(256, 30) }
    case 'start_calibration': {
      const rungs = []
      stop = false
      for (let i = 0; i < a.maxTargets; i++) {
        if (stop) { stop = false; throw 'cancelled' }
        if (globalThis.__mockCalibrationFails && i === 3) throw `${t('cal.noTiming')}\n16 rounds, coherence 0.213, period 21.40 ms`
        const x = i / (a.maxTargets - 1)
        const e = { rungIndex: i, totalRungs: a.maxTargets, lba: 45888 + x * 2157000 | 0, radiusMm: 25.3 + 31.6 * x, phaseDeg: i * 37 % 360, sigmaDeg: 0.2, unwrappedTurns: i * 300, constPitchResidualDeg: Math.sin(x * 6) * 1.1, cubicPitchResidualDeg: null as number | null, spindlePeriodMs: 25.474 + Math.sin(i) * 0.004, chi2PerDof: 1 }
        rungs.push(e); emit('calib://rung-progress', e); emit('calib://status', t('cal.rung', { n: i + 1, of: a.maxTargets })); await wait(40)
      }
      rungs.forEach((r, i) => (r.cubicPitchResidualDeg = Math.sin(i * 2.1) * 0.35))
      return { preset: { ...demo, id: '' }, rungs, constantRmsDeg: 0.715, cubicRmsDeg: 0.402, spindlePeriodMs: 25.474, suspect: false }
    }
    case 'add_calibration_record': log.push(a.record); return null
    case 'cancel_job': stop = true; return null
    case 'holo_load_mesh': {
      const p = String(a.path ?? '')
      if (p.includes('missing') || p.includes('nonexistent')) {
        throw t('file.missing', { name: p })
      }
      await wait(25)
      return p.toLowerCase().includes('gem') ? buildMockGemBuffer() : buildSampleStarBuffer()
    }
    case 'holo_scene_weights':
      return (globalThis as { __weights?: ArrayBuffer }).__weights ?? mockWeights(Number((a.options as { grid: number; stride?: number }).grid) / ((a.options as { stride?: number }).stride ?? 1))
    case 'thanks_kit':
      return { picture: a.png, lotus: '/Users/demo/Library/Caches/thanks/lotus.obj', leaf: '/Users/demo/Library/Caches/thanks/lotus-leaf.obj' }
    case 'design_thumb_save':
      return null
    case 'dev_image_save':
      return '/Users/demo/Library/Caches/dev/design.png'
    case 'holo_prepare':
      return null
    case 'holo_response_tables':
      return (globalThis as { __tables?: ArrayBuffer }).__tables ?? mockTables()
    case 'holo_build_scene_iso': {
      await wait(300)
      const sectors = a.image === 'file' ? 2295104 : a.image?.disc
      if (!sectors) throw t('drive.noDisc')
      return { outputIsoPath: a.outputIsoPath, totalSectors: sectors, usage: [] }
    }
    case 'design_recents':
      return listRecents()
    case 'design_forget_recent':
      recentDesigns = recentDesigns.filter((r) => r.dir !== a.dir)
      return listRecents()
    case 'design_relocate_recent': {
      const dir = normalizeDir(String(a.dir ?? ''))
      if (!holoScenes.has(dir)) throw t('design.none')
      const at = recentDesigns.find((r) => r.dir === a.old)
      recentDesigns = recentDesigns.filter((r) => r.dir !== dir || r === at)
      if (at) at.dir = dir
      else rememberRecent(dir)
      return listRecents()
    }
    case 'design_folder_state': {
      const dir = normalizeDir(String(a.dir ?? ''))
      return holoScenes.has(dir) ? 'design' : 'missing'
    }
    case 'design_save': {
      const dir = normalizeDir(String(a.dir ?? ''))
      holoScenes.set(dir, JSON.stringify(a.scene))
      lastSavedDesignDir = dir
      rememberRecent(dir)
      return a.scene
    }
    case 'design_rename': {
      const dir = normalizeDir(String(a.dir ?? ''))
      const name = String(a.name ?? '').trim()
      if (!name) throw t('holo.nameEmpty')
      if (!holoScenes.has(dir)) throw t('design.none')
      const next = `${dir.slice(0, dir.lastIndexOf('/'))}/${name}`
      if (next === dir) return dir
      if (holoScenes.has(next)) throw t('holo.folderOccupied')
      holoScenes.set(next, holoScenes.get(dir)!)
      holoScenes.delete(dir)
      for (const r of recentDesigns) if (r.dir === dir) r.dir = next
      if (lastSavedDesignDir === dir) lastSavedDesignDir = next
      return next
    }
    case 'design_templates':
      return [...templates].map(([name, json]) => ({ name, description: JSON.parse(json).description ?? null, source: templateSources.get(name) ?? null })).sort((x, y) => x.name.toLowerCase().localeCompare(y.name.toLowerCase()))
    case 'design_template_save':
      if (templateSources.has(String(a.name))) throw t('holo.templateNameTaken')
      templates.set(String(a.name), JSON.stringify(a.scene))
      return null
    case 'design_template_delete':
      if (!templates.delete(String(a.name))) throw t('holo.templateGone')
      templateSources.delete(String(a.name))
      return null
    case 'design_template_open': {
      const raw = templates.get(String(a.name))
      if (!raw) throw t('holo.templateGone')
      return { scene: JSON.parse(raw), dir: null }
    }
    case 'community_index':
      return { offline: false, templates: [
        { id: '3', version: 1, rev: 'mock', name: '星空', description: '顶光下的整盘星空', author: { login: 'demo', id: 1, name: '演示' }, lampMm: [0, 150, 400], distanceMm: 350, thumb: 'thumbs/3-1.png', size: 120000, files: [], license: 'CC-BY-4.0', issue: 3 },
        { id: '5', version: 2, rev: 'mock', name: '旋转立方', description: '', author: { login: 'cube', id: 2, name: null }, lampMm: [150, 0, 400], distanceMm: 350, thumb: 'thumbs/5-2.png', size: 80000, files: [], license: 'CC-BY-4.0', issue: 5 },
      ] }
    case 'community_thumb': {
      const hue = String(a.path).includes('3-') ? 260 : 30
      return `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="hsl(${hue} 60% 40%)"/><circle cx="5" cy="5" r="3" fill="none" stroke="white" stroke-width="0.4"/></svg>`)}`
    }
    case 'community_template_download': {
      const scene = { version: 4, positions: [{ id: 'p1', name: '', phiDeg: 0, crops: [], items: [] }], lampMm: a.template.lampMm, distanceMm: a.template.distanceMm }
      // Kept beside the user's own, an older version giving way.
      for (const [k, v] of templateSources) if ((v as { id: string }).id === a.template.id) (templateSources.delete(k), templates.delete(k))
      const folder = `${a.template.id}-${a.template.version}`
      templates.set(folder, JSON.stringify(scene))
      templateSources.set(folder, a.template)
      return folder
    }
    case 'community_export':
      return `/Users/demo/Library/Caches/submissions/${a.name}.zip`
    case 'design_open': {
      const rawPath = String(a.path ?? '')
      const isDesignJson = /[\\/]design\.json$/i.test(rawPath)
      const isJsonFile = rawPath.toLowerCase().endsWith('.json')
      const dir = normalizeDir(isDesignJson ? rawPath.replace(/[\\/]design\.json$/i, '') : rawPath)
      const raw = holoScenes.get(dir) ?? holoScenes.get(rawPath)
      if (raw) {
        if (!isJsonFile || isDesignJson) rememberRecent(dir)
        return { scene: JSON.parse(raw), dir: isJsonFile && !isDesignJson ? null : dir }
      }
      if (isJsonFile && !isDesignJson) {
        return {
          scene: {
            version: 1,
            positions: [{ id: 'p1', name: '', phiDeg: 0, order: ['o1'] }],
            objects: [{
              id: 'o1',
              path: 'builtin:star',
              name: 'Legacy star',
              visible: true,
              positionMm: [0, 40, 0],
              rotationDeg: [0, 0, 0],
              scaleMm: [20, 20, 20],
              positionId: 'p1',
            }],
            images: [],
          },
          dir: null,
        }
      }
      throw t('design.none')
    }
    case 'cache_iso_path': return `/cache/${a.name}`
    case 'temp_dir_info':
    case 'set_temp_dir':
      if (cmd === 'set_temp_dir') mockTemp = typeof a.path === 'string' && a.path ? `${a.path}/Discratcher` : ''
      return { path: mockTemp || '/Users/demo/Library/Caches/discratcher', custom: !!mockTemp, missing: false }
    case 'burn_iso_to_drive': {
      await mockSettle()
      agreedDisc(a.discId)
      const { rewritable } = mockDrives()[0]
      stop = false
      for (let p = 0; p <= 100; p += 4) {
        if (stop) {
          stop = false
          // A disc written in part takes no other burn, unless it can be erased.
          if (p) setMockDisc(rewritable ? 'rw' : 'other')
          throw 'cancelled'
        }
        emit('burn://progress', { percent: p, message: '正在写入' })
        await wait(250)
      }
      setMockDisc(rewritable ? 'rw' : 'written')
      burnedRw = rewritable
      return null
    }
    default: return null
  }
}
