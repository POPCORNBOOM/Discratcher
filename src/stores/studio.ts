import { defineStore } from 'pinia'
import { computed, readonly, ref, shallowRef, watch } from 'vue'
import { call, CANCELLED, loadIndex, loadPreset } from '../api'
import { cachedIndex, calibrationsFor, certainOf, normalizeCode, type CatalogEntry } from '../catalog'
import { captureDrive, captureJob, recordDiag, recordFailure } from '../diag'
import { midMismatch } from '../disc'
import { isCd } from '../etaModel'
import { t } from '../i18n'
import { worded } from '../messages'
import { notifyError } from '../notices'
import { tutorialSession } from '../tutorial/tutorials'
import type { DiscSizeCm } from '../holo/constants'
import type { BurnRecord, DiscGeometryPreset, DiscKind, Drives, OpticalDriveInfo, PresetLook } from '../types'
import type { BurnPlan } from './process'

export type View = 'home' | 'models' | 'calibrate' | 'holo' | 'settings' | 'process'

const BURN_SAFETY_KEY = 'discratcher.burnSafety'
const DESIGN_LOCATION_KEY = 'discratcher.holo.designLocation'
const DRIVE_KEY = 'discratcher.drive'

function loadBurnSafety() {
  const defaults = { maxDarkDutyCycle: 0.65, maxLightDutyCycle: 1 }
  try {
    const raw = localStorage.getItem(BURN_SAFETY_KEY)
    if (!raw) return defaults
    const parsed = JSON.parse(raw)
    const limit = (value: unknown, fallback: number) =>
      typeof value === 'number' && Number.isFinite(value)
        ? Math.min(1, Math.max(0.5, Math.round(value * 100) / 100))
        : fallback
    return {
      maxDarkDutyCycle: limit(parsed.maxDarkDutyCycle, defaults.maxDarkDutyCycle),
      maxLightDutyCycle: parsed.lightProtection === false ? 1 : limit(parsed.maxLightDutyCycle, defaults.maxLightDutyCycle),
    }
  } catch {
    return defaults
  }
}

function loadDesignLocation(): string {
  try {
    return localStorage.getItem(DESIGN_LOCATION_KEY) ?? ''
  } catch {
    return ''
  }
}

function loadChosenDrive(): string {
  try {
    return localStorage.getItem(DRIVE_KEY) ?? ''
  } catch {
    return ''
  }
}

/** What the menu bar can ask of the designer. The flags are read when the menu is drawn. */
export interface HoloCommands {
  newDesign: () => void
  openDesign: () => void
  save: () => void
  saveAs: () => void
  /** Back to the designer's start page, asking first about unsaved changes. */
  close: () => void
  exportIso: () => void
  burn: () => void
  /** A design is open, not the designer's start page. */
  editing: () => boolean
  /** Unfolds what the guided tour points at. */
  showForTour: () => void
  /** Disc diameter (cm) the open design is made for. */
  discSize: () => DiscSizeCm
  /** It can be made into a disc: a calibration of its size, something visible. */
  canBurn: () => boolean
  undo: () => void
  redo: () => void
  canUndo: () => boolean
  canRedo: () => boolean
  duplicate: () => void
  remove: () => void
  /** Something is selected that duplicate and delete act on. */
  hasSelection: () => boolean
  /** How the burn page shows the open design: how to look at it, and its picture growing on the disc. */
  burnLook: () => Pick<BurnPlan, 'viewing' | 'picture'>
}

/** What the calibration page can be asked to do from elsewhere. */
export interface CalibrationCommands {
  /** What a written disc holds. */
  inspect: () => Promise<DiscKind>
  /** The burn page for a calibration disc, measured once burned. */
  burn: () => void
  /** Measures the calibration disc in the drive, at once. */
  measure: () => void
  setLevel: (level: 'fast' | 'standard' | 'fine') => void
  /** What the disc in the drive was read to hold; null while it has not been. */
  found: () => DiscKind | 'checking' | null
}

export const useStudio = defineStore('studio', () => {
  const view = ref<View>('home')
  const drives = ref<OpticalDriveInfo[]>([])
  /** The system stopped answering about drives, so an empty list proves nothing. */
  const driveStuck = ref(false)
  /** The drive is busy with a disc it struggles to read and is being left alone a while. */
  const driveBusy = ref(false)
  const presets = ref<DiscGeometryPreset[]>([])
  /** The drive in use, by `keyOf`: the one the user chose while it is plugged in. */
  const driveKey = ref('')
  const chosenDrive = ref(loadChosenDrive())
  /** More than one drive has been plugged in since the app opened, so pages say which one is in use. */
  const severalDrives = ref(false)
  /** The calibration in use; empty while only the user can tell which is right. Set by `choosePreset`. */
  const presetId = ref('')
  const error = ref('')
  /** Name of the long job in flight; the machine has one drive and one output at a time. */
  const job = ref('')
  const holo = shallowRef<HoloCommands | null>(null)
  const calibration = shallowRef<CalibrationCommands | null>(null)
  /** The code the user searched for when calibration was entered from a failed search. */
  const pendingCode = ref('')
  /** A result being pointed at: the disc previews it before anything is chosen. */
  const discPreview = shallowRef<PresetLook | null>(null)
  /** Set to open the designer's new-design dialog on the contributor disc. */
  const thanksOpen = ref(false)
  /** The code field has focus: the disc comes forward and aims at its stamped code. */
  const codeFocus = ref(false)

  const drive = computed(() => drives.value.find((d) => keyOf(d) === driveKey.value) ?? null)
  const preset = computed(() => presets.value.find((p) => p.id === presetId.value) ?? null)

  /** The burn settings. */
  const config = ref(loadBurnSafety())
  watch(
    config,
    (v) => {
      try {
        localStorage.setItem(BURN_SAFETY_KEY, JSON.stringify(v))
      } catch {
        // Storage unavailable; changes still hold for this session.
      }
    },
    { deep: true },
  )

  /** Default parent folder for saving designs. */
  const designLocation = ref(loadDesignLocation())
  watch(designLocation, (v) => {
    try {
      if (v) localStorage.setItem(DESIGN_LOCATION_KEY, v)
      else localStorage.removeItem(DESIGN_LOCATION_KEY)
    } catch {
      // Storage unavailable; next save falls back to Documents.
    }
  })

  /** The library as last read, for the ratings of the calibrations here. */
  const library = shallowRef<CatalogEntry[]>(cachedIndex())
  /** The calibrations here for the disc in the drive, best first. */
  const fitting = computed(() => {
    const d = drive.value
    return d ? calibrationsFor(d.mediaId, presets.value, library.value).filter((c) => (c.preset.media === 'cd') === isCd(d)) : []
  })

  const midNow = () => normalizeCode(drive.value?.mediaId ?? '')
  /** The MID a calibration was last settled for. Kept while the drive reads or is empty, so the same kind of disc put back changes nothing. */
  let settledFor = ''
  /** The one in use was picked by the user, not filled in here. */
  let picked = false

  /** The user's own choice, which stays until a disc of another MID is put in; '' when the one in use is gone. */
  function choosePreset(id: string) {
    presetId.value = id
    picked = !!id
    settledFor = id ? midNow() || settledFor : ''
  }

  // A disc of another MID put in selects the calibration that is surely its own (`certainOf`), or
  // none, and then the user picks by the code on the disc.
  watch([midNow, fitting, job] as const, ([mid, fits]) => {
    if (!mid || job.value || !fits.length || (mid === settledFor && preset.value)) return
    const fresh = mid !== settledFor
    settledFor = mid
    if (picked && fits.some((c) => c.preset.id === presetId.value)) return
    const first = (presetId.value = certainOf(fits)?.id ?? '')
    picked = false
    if (!fresh || !first || fits.length < 2) return
    // The ratings may not have been read yet, or be old: look again once they are.
    loadIndex()
      .then((entries) => {
        library.value = entries
        if (!job.value && !picked && settledFor === mid && presetId.value === first) presetId.value = certainOf(fitting.value)?.id ?? first
      })
      .catch(() => {}) // Offline: chosen without them.
  })

  // Every route into a page is recorded, so one back button serves the whole app.
  const trail = ref<View[]>([])
  const canBack = computed(() => trail.value.length > 0)
  let returning = false
  watch(
    view,
    (_, previous) => {
      if (!returning) trail.value.push(previous)
      returning = false
      // A hovered row can vanish without ever reporting that the pointer left it.
      discPreview.value = null
      // Leaving the page drops the code field's focus without a blur event.
      codeFocus.value = false
    },
    { flush: 'sync' },
  )
  function back() {
    const to = trail.value.pop()
    if (!to) return
    returning = true
    view.value = to
  }

  // A disc read in the drive that the calibration in use was not made for: the library opens to
  // pick another. Once per disc, and after the watchers above had their chance to select one.
  watch(
    () => {
      const d = drive.value
      return d && !d.probing && d.disc !== 'none' && d.disc !== 'unsupported' ? `${isCd(d) ? 'cd' : 'dvd'}|${normalizeCode(d.mediaId)}` : ''
    },
    (disc) => {
      const d = drive.value
      const p = preset.value
      if (!disc || !d || !presets.value.length || job.value) return
      // Burning asks about a mismatch itself, a new disc is calibrated whatever is
      // selected, and a tour is not cut short.
      if (view.value === 'process' || view.value === 'calibrate' || tutorialSession.value) return
      // With none selected, either several here may be the one, or there is nothing here for it.
      if (p ? isCd(d) !== (p.media === 'cd') || midMismatch(p.mediaId, d.mediaId) : !fitting.value.length) view.value = 'models'
    },
    { flush: 'post' },
  )

  /** Names the drive itself, whatever disc is in it (`OpticalDriveInfo::key`). */
  function keyOf(d: OpticalDriveInfo) {
    return d.key
  }

  /** The user's own choice of drive, kept for next time. */
  function chooseDrive(key: string) {
    driveKey.value = chosenDrive.value = key
    try {
      localStorage.setItem(DRIVE_KEY, key)
    } catch {
      // Storage unavailable; the choice still holds for this session.
    }
  }

  /** Vendor and product of the drive last in use, to know it again should its key change. */
  let lastModel = ''
  const modelOf = (d: OpticalDriveInfo) => `${d.vendor} ${d.product}`
  /** Which drive to use of those found: the chosen one, else the one in use, else the first. */
  function settleDrive() {
    const all = drives.value
    if (all.length > 1) severalDrives.value = true
    if (job.value) {
      // A job stays with its drive: another one must never take over halfway. Some systems name
      // the only drive anew after a burn, and that is still the same drive.
      if (!drive.value && all.length === 1 && modelOf(all[0]) === lastModel) driveKey.value = keyOf(all[0])
    } else if (all.some((d) => keyOf(d) === chosenDrive.value)) {
      driveKey.value = chosenDrive.value
    } else if (!drive.value && all.length) {
      driveKey.value = keyOf(all[0])
    }
    if (drive.value) lastModel = modelOf(drive.value)
  }

  let trouble: Drives['trouble'] = null
  /** Takes up the drives as the app last saw them. */
  function take(found: Drives) {
    // Polled every few seconds: one entry per change, not a flood.
    if (found.trouble && found.trouble !== trouble) {
      recordDiag('drive', found.trouble, { drive: captureDrive(drive.value), view: view.value, ...(job.value ? { job: job.value } : {}) })
    }
    trouble = found.trouble
    driveBusy.value = trouble === 'busy'
    driveStuck.value = trouble === 'stuck'
    drives.value = found.drives
    settleDrive()
  }
  /** `fresh` asks the drive about the disc even when it is the one already known: worth it
   *  for a user's refresh or the end of a job, not for the poll, which a slow disc would cost. */
  async function refreshDrives(fresh = false) {
    take(await call<Drives>('list_optical_drives', { fresh }))
  }
  /** The drive in use once it knows its disc: the one wait there is before anything is done with it.
   *  A tray that stays empty for `emptySeconds` is taken for empty. */
  async function settle(emptySeconds = 0): Promise<OpticalDriveInfo | null> {
    if (!driveKey.value) await refreshDrives(true)
    if (driveKey.value) take(await call<Drives>('settle_drive', { driveKey: driveKey.value, emptySeconds }))
    return drive.value
  }

  async function refreshPresets() {
    presets.value = await call<DiscGeometryPreset[]>('get_presets')
    // Something to look at until a disc says more; with calibrations for the disc in the drive, the watcher above decides.
    if (!preset.value && !fitting.value.length) {
      presetId.value = presets.value[0]?.id ?? ''
      picked = false
    }
  }

  /** Keeps a calibration of the library on this machine, under the same id. */
  async function download(id: string) {
    const got = await loadPreset(id).catch((e) => {
      throw String(e).includes('404') ? t('models.gone') : t('models.offline')
    })
    await call('save_preset', { preset: got })
    await refreshPresets()
  }

  /** Opens the tray of the drive in use. */
  async function eject() {
    if (!drive.value) return
    await call('eject_disc', { driveKey: drive.value.key })
    await refreshDrives(true)
  }

  /** A real burn finished with these parameters, of a design: only now may they be shared. */
  async function markBurned(preset: DiscGeometryPreset, burnRecord?: BurnRecord) {
    try {
      await call('save_preset', { preset: { ...preset, burnedAt: new Date().toISOString(), burnRecord } })
      await refreshPresets()
    } catch (e) {
      // Only gates sharing later; the burn itself went fine.
      console.warn(e)
    }
  }

  /** Runs a job, surfacing failure in the title bar. A cancel is not a failure. */
  async function run<T>(name: string, f: () => Promise<T>): Promise<T | null> {
    if (job.value) return null
    job.value = name
    error.value = ''
    const began = Date.now()
    try {
      const result = await f()
      recordDiag('studio', 'job-done', {
        ...captureJob(name),
        view: view.value,
        seconds: Math.round((Date.now() - began) / 100) / 10,
      })
      return result
    } catch (e) {
      if (e !== CANCELLED) {
        const m = worded(e)
        error.value = m
        recordFailure('studio', e, { ...captureJob(name), view: view.value, drive: captureDrive(drive.value) })
        // The process page shows its own failure; the title bar only speaks when it is not in view.
        if (view.value !== 'process') notifyError(m)
      } else {
        recordDiag('studio', 'job-cancelled', { ...captureJob(name), view: view.value })
      }
      return null
    } finally {
      job.value = ''
    }
  }

  return { fitting, view, drives, driveStuck, driveBusy, presets, driveKey, presetId: readonly(presetId), choosePreset, drive, preset, config, designLocation, error, job, holo, calibration, canBack, back, pendingCode, discPreview, thanksOpen, codeFocus, severalDrives, chooseDrive, keyOf, take, refreshDrives, settle, refreshPresets, download, eject, markBurned, run }
})
