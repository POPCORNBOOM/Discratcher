import { defineStore } from 'pinia'
import { computed, nextTick, reactive, ref, shallowRef } from 'vue'
import { call, CANCELLED, on } from '../api'
import { normalizeCode } from '../catalog'
import { captureDrive, captureJob, recordDiag, recordFailure } from '../diag'
import { reportable } from '../reportable'
import { say, t, type Text } from '../i18n'
import { useEta } from '../eta'
import { burnSeconds, COMPOSE_SECONDS, isCd } from '../etaModel'
import { driveScope, learnedSeconds, recordRun } from '../timings'
import { notifyError, notifySuccess, notifyWarning } from '../notices'
import { countForStar } from '../starPrompt'
import { removeTask, setTask } from '../tasks'
import type { BurnProgress, BurnRecord, DiscGeometryPreset, Drives, OpticalDriveInfo, Seen } from '../types'
import type { HoloMode } from '../holo/scene'
import type { Vec3 } from '../holo/constants'
import { burnSpeeds, burnTrouble, canBurn, driveModelOf, midMismatch, settledSpeed, sizeUnknown } from '../disc'
import { useStudio } from './studio'

const TASK_KEY = 'process'
/** How long a drive in the middle of a job may show no disc before there is none, seconds. */
const REREAD_SECONDS = 30
/** And before it is taken to have let the disc out. */
const EJECTED_SECONDS = 20
/** A quick erase of a written DVD+RW, start to finish; diskutil reports no percentage. */
const ERASE_SECONDS = 60

export interface StepContext {
  report: (percent: number | null, message?: Text) => void
  /** Stops the job until the user answers; the answer decides whether the step goes on. */
  ask: (question: string, accept: string) => Promise<boolean>
}

export interface ProcessStep {
  label: Text
  /** Expected seconds, used until the step has shown its real speed. */
  estimate: () => number
  /**
   * What kind of step this is and where it runs, such as a burn on one drive at one speed.
   * A step that names it is timed, and its estimate learns from earlier steps of the same
   * kind (`timings.ts`).
   */
  timing?: () => { key: string; scope: string } | undefined
  /** Stopping here costs the user a disc, so stopping has to be confirmed. */
  dangerous?: () => boolean
  run: (ctx: StepContext) => Promise<unknown>
}

export interface ProcessRedo {
  label: Text
  /** Why this one click is enough, said right where the failure is. */
  note: Text
  /** Burns the disc: offered only while the one in the drive still can be. */
  writes?: boolean
  run: () => void
}

/** How a burned hologram, or one view group of it, is looked at: the lighting and eye it was solved for, and how the disc moves. */
export interface ViewingSetup {
  mode: HoloMode
  /** How far to tilt the disc either way in transform mode, degrees. */
  tiltDeg: number
  lampMm: Vec3
  distanceMm: number
  /** Physical disc outer radius in mm (40 for 8 cm, 60 for 12 cm); defaults to 60. */
  discOuterMm?: number
  /** The view group's number, where groups are lit differently and each has a guide. */
  group?: number
}

/** A design's picture of its disc face on, shown on the stage's disc as it is written. */
export interface DiscPicture {
  image: HTMLCanvasElement
  /** The radius the picture's edges are at, mm: the disc is centred in it. */
  halfMm: number
}

export interface ProcessRequest {
  title: Text
  note: Text
  /** Touches the disc: waits on the page until the user presses 开始刻录. */
  writes: boolean
  /** Counts towards the star prompt without writing a disc: measuring a calibration disc. */
  counts?: boolean
  /** What to do instead of walking away when this fails, by the step that failed, when that can still help. */
  redo?: (failedStep: number) => ProcessRedo
  /** Asked when 开始刻录 is pressed: the steps for the disc as it is then, not when the page opened. */
  restep?: () => Promise<Pick<ProcessRequest, 'steps' | 'writeStep'>>
  /** Takes up the calibration selected now; false when it cannot be burned with. */
  recalibrate?: () => boolean
  /** Burns with the calibration selected, which the page then shows and lets the user change. */
  usesCalibration?: boolean
  /** Why the disc in the drive cannot take this job's image at all; empty when it can. */
  wrongDisc?: () => string
  steps: ProcessStep[]
  doneMessage?: Text
  /** The downloaded calibration this job used; once done, the user is asked how accurate it was. */
  rateIssue?: string
  /** A calibration of the user's own that this job used; offered for sharing after a real burn. */
  shareable?: DiscGeometryPreset
  /** Called once a real burn (not a test burn, not the virtual drive) has finished. */
  onBurned?: (record?: BurnRecord) => void
  cleanup?: () => Promise<unknown>
  onDone?: () => void
  /** What the calibration was measured on, named by its MID; a mismatch asks before burning. */
  mid?: string
  /** The version this job is about, shown beside its title with the matching mark. */
  version?: string
  /** The step that writes the disc: its progress is the share written. */
  writeStep?: number
  /** Show how to look at the burned hologram on the burn screen. */
  viewing?: ViewingSetup[]
  /** Grows on the disc as it is written. */
  picture?: DiscPicture
}

export type DiscFamily = 'CD' | 'DVD'

export interface BurnPlan {
  title: Text
  note: Text
  fileName: string
  prepareLabel: Text
  /** Makes the image at `path`, `sectors` long: what the disc in the drive takes. */
  prepare: (path: string, ctx: StepContext, sectors: number) => Promise<unknown>
  rateIssue?: string
  shareable?: DiscGeometryPreset
  onBurned?: (record?: BurnRecord) => void
  onDone?: () => void
  /** Show how to look at the burned hologram on the burn screen. */
  viewing?: ViewingSetup[]
  picture?: DiscPicture
  /** The MID the calibration was measured on; burning on another disc asks for confirmation. */
  mid?: string
  /** The same plan for the calibration selected now, asked as the burn starts; null, having said why, when it cannot be made with that one. */
  remake?: () => BurnPlan | null
  /** Work on the burned disc that belongs to the same job, such as measuring it. */
  after?: ProcessStep[]
  doneMessage?: Text
}

/** The one screen every long job runs on, so it looks and stops the same everywhere. */
export const useProcess = defineStore('process', () => {
  const s = useStudio()
  const request = shallowRef<ProcessRequest | null>(null)
  const status = ref<'idle' | 'confirm' | 'running' | 'done' | 'failed'>('idle')
  const stepIndex = ref(0)
  const percent = ref<number | null>(null)
  // Kept as Text, and shown through say(), so a change of language reaches them.
  const messageText = shallowRef<Text>('')
  const failureText = shallowRef<Text>('')
  const message = computed(() => say(messageText.value))
  const failure = computed(() => say(failureText.value))
  /** The failure is worth an issue: not a stop the user asked for, nor theirs to put right. */
  const canReport = ref(false)
  /** The job ended because the user said so, which is no failure. */
  const stopped = ref(false)
  const stopping = ref(false)
  /** The finished job really wrote a disc: a test burn or the virtual drive does not count. */
  const burned = ref(false)
  /** Share of the disc written so far, 0 to 1; never goes back, like the dye. */
  const written = ref(0)
  /** What the last write was done with, taken as it began: the disc may be out by the time it is asked for. */
  const burnRecord = shallowRef<BurnRecord>()
  const burnSettings = reactive({ speed: 4, verify: false })
  /** A question a running step cannot answer itself; the page renders it as a dialog. */
  const pendingAsk = ref<{ question: string; /** Left out when going on as it is would only fail. */ accept?: string; /** Another calibration can be picked instead. */ switches?: boolean } | null>(null)
  let askResolve: ((yes: boolean) => void) | null = null
  /** The mismatch the user already accepted for this job, so a disc swap asks again. */
  let midAccepted = ''
  // For the MID question asked before the job starts: a double click must not open it twice.
  let starting = false

  function ask(question: string, accept?: string, switches = false): Promise<boolean> {
    return new Promise((resolve) => {
      askResolve = resolve
      pendingAsk.value = { question, accept, switches }
    })
  }

  function answerAsk(yes: boolean) {
    const resolve = askResolve
    askResolve = null
    pendingAsk.value = null
    resolve?.(yes)
  }

  /** True when the disc matches the calibration, or the user agreed to burn on a different one. `switches` offers the calibrations here that do match. */
  async function confirmMid(expected: string | undefined, actual: string | undefined, switches = false): Promise<boolean> {
    const mismatch = midMismatch(expected, actual)
    if (!mismatch) return true
    const key = `${normalizeCode(mismatch.expected)}|${normalizeCode(mismatch.actual)}`
    if (key === midAccepted) return true
    const ok = await ask(t('burn.midAsk', { have: mismatch.actual, want: mismatch.expected }), t('burn.midContinue'), switches)
    if (ok) midAccepted = key
    return ok
  }
  const step = computed(() => request.value?.steps[stepIndex.value] ?? null)
  const dangerous = computed(() => status.value === 'running' && !!step.value?.dangerous?.())
  /** A burn's length depends on the drive, the disc and the speed asked for, and verifying doubles it. */
  const burnScope = () => `${driveScope(s.drive)}|${s.drive?.mediaType ?? ''}|${burnSettings.speed}x${burnSettings.verify ? '|verify' : ''}`
  /** What making and burning an image takes here before any work on the burned disc, for a page to quote ahead of the job. */
  function burnAheadSeconds(fileName: string, erase: boolean) {
    const media = isCd(s.drive) ? 'cd' : 'dvd'
    return (
      learnedSeconds('prepare', fileName, COMPOSE_SECONDS) +
      (erase ? learnedSeconds('erase', driveScope(s.drive), ERASE_SECONDS) : 0) +
      learnedSeconds('burn', burnScope(), burnSeconds(burnSettings.speed, burnSettings.verify, media))
    )
  }
  /** A step's own figure, corrected by how long its kind has really taken here. */
  function expected(x: ProcessStep) {
    const kind = x.timing?.()
    return kind ? learnedSeconds(kind.key, kind.scope, x.estimate()) : x.estimate()
  }
  const totalSeconds = computed(() => (request.value?.steps ?? []).reduce((sum, x) => sum + expected(x), 0))
  const stepSeconds = () => (step.value ? expected(step.value) : 0)
  const laterSeconds = () => (request.value?.steps ?? []).slice(stepIndex.value + 1).reduce((sum, x) => sum + expected(x), 0)
  // Keep the step's start time when the user leaves the process page.
  const eta = useEta({ running: () => status.value === 'running', step: () => stepIndex.value, percent: () => percent.value, stepSeconds, laterSeconds })
  let stepBegan = 0
  let lastMilestone = 0

  function publish() {
    const req = request.value
    if (!req) return
    const done = stepIndex.value + (percent.value ?? 0) / 100
    setTask({ key: TASK_KEY, title: say(req.title), detail: message.value, progress: done / req.steps.length })
  }

  function report(p: number | null, m?: Text) {
    if (status.value !== 'running') return
    if (p != null) percent.value = p
    if (p != null) {
      // A few quarter marks per step are enough to see how far a failed job got.
      const milestone = Math.floor(Math.max(0, Math.min(100, p)) / 25)
      if (milestone > lastMilestone && milestone > 0 && milestone < 4) {
        lastMilestone = milestone
        const step = request.value?.steps[stepIndex.value]
        recordDiag('process', 'progress', {
          stepIndex: stepIndex.value,
          step: step ? say(step.label) : '',
          percent: milestone * 25,
          speed: burnSettings.speed,
          verify: burnSettings.verify,
        })
      }
    }
    if (m) messageText.value = m
    publish()
  }

  /** The same from the step itself or the burner: in the step that writes, the share of the disc written. */
  function reportStep(p: number | null, m?: Text) {
    report(p, m)
    if (p != null && status.value === 'running' && stepIndex.value === request.value?.writeStep) written.value = Math.max(written.value, Math.min(1, p / 100))
  }

  /** The failed job's image is kept, because redo writes it again; leaving the page drops it. */
  const keepImage = ref(false)

  function open(req: ProcessRequest) {
    if (status.value === 'running') {
      s.view = 'process'
      return
    }
    request.value = req
    status.value = 'confirm'
    stepIndex.value = 0
    keepImage.value = !!req.writes && !!req.redo
    percent.value = null
    failureText.value = ''
    pendingAsk.value = null
    midAccepted = ''
    burned.value = false
    written.value = 0
    burnRecord.value = undefined
    s.view = 'process'
    if (!req.writes) void start()
  }

  const selectedFamily = (): DiscFamily => (s.preset?.media === 'cd' ? 'CD' : 'DVD')

  /**
   * A burn is these conditions met one after another: the drive has settled with the disc the user
   * agreed to, nothing is left on it, the image is as long as it holds, and it is written. Each
   * step sees to all of those before its own, so whatever changed meanwhile is put right where it
   * is found, and starting again after a failure does only what is missing.
   */
  function openBurn(plan: BurnPlan) {
    const image = { path: '', sectors: 0 }
    /** The disc the user agreed to, and whether this job has erased it. */
    const agreed = { disc: undefined as string | undefined, erased: false }
    /** The burner has the disc: from here on stopping costs something. */
    const writing = ref(false)
    // Each command clears the stop meant for the one before, so a stop is looked for between them.
    const goOn = () => {
      if (stopping.value) throw CANCELLED
    }
    /** The user would not burn on this disc. */
    const decline = () => {
      stopped.value = true
      return CANCELLED
    }
    /** The family of the calibration the image is made with, whatever is selected later. */
    let presetFamily = selectedFamily()
    /** A disc of the other family than its calibration is refused; a calibration image is made for any. */
    const wrongDisc = () => {
      const d = s.drive
      if (!plan.remake || !d || d.disc === 'none' || d.disc === 'unsupported') return ''
      const disc: DiscFamily = isCd(d) ? 'CD' : 'DVD'
      return disc !== presetFamily ? t('process.familyMismatch', { disc, preset: presetFamily }) : ''
    }
    /** The drive in use, settled with a disc that this job may write to. */
    const rightDisc = async (): Promise<OpticalDriveInfo> => {
      const d = await s.settle(REREAD_SECONDS)
      if (!d || !canBurn(d)) throw burnTrouble(s)
      const wrong = wrongDisc()
      if (wrong) throw wrong
      if (d.discId !== agreed.disc) {
        // A blank one the drive only now named was not swapped for anything the user saw.
        if ((agreed.disc || d.disc === 'erasable') && !(await ask(t(d.disc === 'erasable' ? 'process.discReplacedErase' : 'process.discReplaced'), t('burn.continue')))) throw decline()
        Object.assign(agreed, { disc: d.discId, erased: false })
      }
      if (!(await confirmMid(plan.mid, d.mediaId))) throw decline()
      goOn()
      return d
    }
    const clearDisc = async () => {
      const d = await rightDisc()
      if (!d.eraseFirst || agreed.erased) return d
      s.take(await call<Drives>('erase_disc', { driveKey: d.key, discId: d.discId }))
      // It may still count as written, where the burn itself writes over it.
      Object.assign(agreed, { disc: s.drive?.discId, erased: true })
      return s.drive!
    }
    const imageReady = () => image.sectors > 0 && image.sectors === s.drive?.imageSectors
    const makeImage = async (ctx: StepContext) => {
      const d = await clearDisc()
      if (!d.imageSectors) throw t('drive.noSize')
      if (imageReady()) return d
      image.path ||= await call<string>('cache_iso_path', { name: plan.fileName })
      image.sectors = 0
      goOn()
      report(null, plan.prepareLabel)
      await plan.prepare(image.path, ctx, d.imageSectors)
      image.sectors = d.imageSectors
      return d
    }
    const eraseStep: ProcessStep = {
      label: () => t('process.eraseDisc'),
      estimate: () => ERASE_SECONDS,
      timing: () => ({ key: 'erase', scope: driveScope(s.drive) }),
      run: clearDisc,
    }
    const prepareStep: ProcessStep = {
      label: plan.prepareLabel,
      estimate: () => (imageReady() ? 0 : COMPOSE_SECONDS),
      timing: () => (imageReady() ? undefined : { key: 'prepare', scope: plan.fileName }),
      run: makeImage,
    }
    const writeStep: ProcessStep = {
      label: () => t('process.writeDisc'),
      estimate: () => burnSeconds(burnSettings.speed, burnSettings.verify, isCd(s.drive) ? 'cd' : 'dvd'),
      // A burn's length depends on the drive, the disc and the speed asked for, and verifying doubles it.
      timing: () => ({ key: 'burn', scope: burnScope() }),
      dangerous: () => writing.value,
      run: async (ctx) => {
        writing.value = false
        // Nothing of an image made again here shows as written.
        const d = await makeImage({ ...ctx, report })
        report(0, writeStep.label)
        burnRecord.value = await call<{ system: string; appVersion: string }>('system_info')
          .then(({ system, appVersion }) => ({ appVersion, system, driveModel: driveModelOf(d), mediaId: d.mediaId }))
          .catch(() => undefined) // Only a note for sharing later.
        // The speed is a wish: a disc put in since may not take it.
        burnSettings.speed = settledSpeed(burnSpeeds(d), burnSettings.speed)
        goOn()
        // From here on it holds something, however the write ends.
        writing.value = true
        agreed.erased = false
        await call('burn_iso_to_drive', { driveKey: d.key, discId: d.discId, isoPath: image.path, speed: burnSettings.speed, verify: burnSettings.verify })
      },
    }
    const stepsFor = () => [...(s.drive?.eraseFirst ? [eraseStep] : []), prepareStep, writeStep, ...(plan.after ?? [])]
    const steps = stepsFor()
    // The steps for the disc as it is now, once the drive has settled with it. The disc agreed to is
    // the one the page showed as Start was pressed, not one put in since.
    const restep = async () => {
      Object.assign(agreed, { disc: s.drive?.discId, erased: false })
      await s.settle()
      const now = stepsFor()
      return { steps: now, writeStep: now.indexOf(writeStep) }
    }
    /** What the page and the end of the job take from the plan's calibration. */
    const fromPlan = () => ({ mid: plan.mid, rateIssue: plan.rateIssue, shareable: plan.shareable, onBurned: plan.onBurned })
    const recalibrate = () => {
      if (!plan.remake) return true
      const next = plan.remake()
      if (!next) return false
      plan = next
      image.sectors = 0
      presetFamily = selectedFamily()
      request.value = { ...request.value!, ...fromPlan() }
      return true
    }
    // Starts again with the image kept: it is made anew only if it does not fit the disc now in.
    const redo: ProcessRedo = {
      label: () => t(s.drive?.eraseFirst ? 'burn.retry' : 'burn.retryPlain'),
      // What a stopped burn says of the disc covers it.
      note: () => (s.drive?.rewritable && !stopped.value ? t('burn.retryNote') : ''),
      writes: true,
      run: () => {
        burned.value = false
        written.value = 0
        void start(true)
      },
    }
    open({
      redo: () => redo,
      title: plan.title,
      note: plan.note,
      writes: true,
      doneMessage: plan.doneMessage ?? (() => t('process.burnDone')),
      onDone: plan.onDone,
      ...fromPlan(),
      writeStep: steps.indexOf(writeStep),
      viewing: plan.viewing,
      picture: plan.picture,
      restep,
      recalibrate,
      usesCalibration: !!plan.remake,
      wrongDisc,
      cleanup: () => (image.path ? call('remove_cached_iso', { path: image.path }) : Promise.resolve()),
      steps,
    })
  }

  /** Erases a written rewritable disc, with nothing burned after. */
  function openErase() {
    open({
      title: () => t('process.eraseDisc'),
      note: '',
      writes: false,
      doneMessage: () => t('process.eraseDone'),
      steps: [{
        label: () => t('process.eraseDisc'),
        estimate: () => ERASE_SECONDS,
        timing: () => ({ key: 'erase', scope: driveScope(s.drive) }),
        run: async () => s.take(await call<Drives>('erase_disc', { driveKey: s.drive!.key, discId: s.drive!.discId })),
      }],
    })
  }

  /** `again` starts a failed job over, with the calibration and the image it had. */
  async function start(again = false) {
    if (starting) return
    starting = true
    const asked = request.value
    let confirmed = false
    try {
      if (request.value?.restep) {
        const shown = s.presetId
        const now = await request.value.restep()
        if (request.value !== asked) return
        request.value = { ...request.value, ...now }
        // Being read again, or gone: the page says which, and nothing is made for a disc of unknown size.
        if (!canBurn(s.drive) || sizeUnknown(s.drive)) return
        // A disc only now read may have changed which calibration is selected: the user has not
        // compared that one's code with the disc yet.
        await nextTick()
        if (!again && request.value?.usesCalibration && s.presetId !== shown) {
          notifyWarning(t('burn.calibrationChanged'))
          return
        }
      }
      const takeUp = () => again || (request.value?.recalibrate?.() ?? true)
      // The image a retry writes was made for its calibration, so only a fresh start can switch.
      const switches = !again && !!request.value?.usesCalibration
      // Taken up again after each question: another may have been picked in it.
      const rightDisc = async () => {
        for (let wrong = request.value?.wrongDisc?.(); wrong; wrong = request.value?.wrongDisc?.()) {
          if (!(await ask(wrong, undefined, switches)) || !takeUp()) return false
        }
        return true
      }
      confirmed = takeUp() && (await rightDisc()) && (await confirmMid(request.value?.mid, s.drive?.mediaId, switches)) && takeUp()
    } catch (e) {
      if (e !== CANCELLED) notifyError(e)
      return
    } finally {
      starting = false
    }
    // Declined before anything started: stay on the burn page with its buttons.
    if (!confirmed || !request.value) return
    status.value = 'running'
    stopping.value = stopped.value = false
    failureText.value = ''
    const req = request.value
    const began = Date.now()
    /** Of the disc as the job began: what a stop costs is told of that one, wherever the drive is by then. */
    const rewritable = !!s.drive?.rewritable
    let wrote = false
    let failed = false
    recordDiag('process', again ? 'resume' : 'start', {
      ...captureJob(say(req.title), req.steps.length, req.writeStep),
      steps: req.steps.map((x) => say(x.label)),
      writes: req.writes,
      speed: burnSettings.speed,
      verify: burnSettings.verify,
      drive: captureDrive(s.drive),
    })
    const ok = await s.run(say(req.title), async () => {
      try {
        for (let i = 0; i < req.steps.length; i++) {
          // A stop landing as one step ends must not start the next: it may be the laser.
          if (stopping.value) throw CANCELLED
          stepIndex.value = i
          percent.value = null
          messageText.value = req.steps[i].label
          publish()
          const kind = req.steps[i].timing?.()
          const prior = req.steps[i].estimate()
          lastMilestone = 0
          stepBegan = performance.now() / 1000
          recordDiag('process', 'step', {
            job: say(req.title),
            stepIndex: i,
            stepCount: req.steps.length,
            step: say(req.steps[i].label),
            phase: kind?.key ?? 'step',
          })
          await req.steps[i].run({ report: reportStep, ask })
          wrote ||= !!req.steps[i].dangerous?.()
          const seconds = performance.now() / 1000 - stepBegan
          if (kind) recordRun({ ...kind, prior, seconds })
          recordDiag('process', 'step-done', {
            stepIndex: i,
            step: say(req.steps[i].label),
            seconds: Math.round(seconds * 10) / 10,
          })
        }
        return true
      } catch (e) {
        failed = true
        throw e
      } finally {
        // The image of a failed burn on a rewritable disc is what redo writes again.
        if (!failed || !keepImage.value) await req.cleanup?.().catch(() => {})
      }
    })
    pendingAsk.value = null
    removeTask(TASK_KEY)
    await s.refreshDrives(true)
    if (ok) {
      // The done page below says it itself; the title bar only speaks when it is not in
      // view, the same rule a failure follows in `studio.run`.
      if (s.view !== 'process') notifySuccess(req.doneMessage ? say(req.doneMessage) : t('process.doneSuffix', { title: say(req.title) }))
      status.value = 'done'
      percent.value = 100
      if (req.writeStep != null) written.value = 1
      messageText.value = req.doneMessage ?? (() => t('process.finished'))
      // A job that ended while the user was elsewhere waits in the rail for them to look.
      burned.value = wrote
      recordDiag('process', 'done', {
        ...captureJob(say(req.title), req.steps.length, req.writeStep),
        burned: wrote,
        seconds: Math.round((Date.now() - began) / 100) / 10,
        speed: burnSettings.speed,
        verify: burnSettings.verify,
        drive: captureDrive(s.drive),
      })
      if (burned.value) req.onBurned?.(burnRecord.value)
      if (wrote || req.counts) countForStar()
      req.onDone?.()
    } else if (stopping.value && !req.steps[stepIndex.value]?.dangerous?.()) {
      // Stopped while nothing was being written: a cancel, whatever ran before it.
      close()
    } else {
      failedStep.value = stepIndex.value
      const failedPercent = percent.value
      // A tool may report 100% on its way out of a failed write: the figure would claim a finished step.
      percent.value = null
      const terminated = rewritable ? 'process.terminatedRw' : 'process.terminatedBad'
      failureText.value = stopping.value ? () => t(terminated) : stopped.value ? () => t('burn.midDeclined') : s.error
      stopped.value ||= stopping.value
      canReport.value = !stopped.value && reportable(s.error)
      status.value = 'failed'
      const stepAtFail = req.steps[stepIndex.value]
      const context = {
        ...captureJob(say(req.title), req.steps.length, req.writeStep),
        stepIndex: stepIndex.value,
        step: stepAtFail ? say(stepAtFail.label) : '',
        percent: failedPercent ?? undefined,
        speed: burnSettings.speed,
        verify: burnSettings.verify,
        burned: burned.value,
        reason: terminated,
        drive: captureDrive(s.drive),
      }
      if (stopped.value) recordDiag('process', 'stopped', context)
      else recordFailure('process', s.error || say(failureText.value), context)
    }
    stopping.value = false
  }

  /** The step the job failed at, for an offer that depends on it. */
  const failedStep = ref(0)

  /** The job failed where one click still fixes it: the page offers that instead of 返回. */
  // Offered only while the disc in the drive can still be burned: the drive was asked
  // again as the job ended, so this is the disc as it is now.
  const redo = computed(() => {
    const r = request.value?.redo
    const offer = status.value === 'failed' ? r?.(failedStep.value) : undefined
    return offer && (!offer.writes || canBurn(s.drive)) ? offer : null
  })

  function stop() {
    stopping.value = true
    // A step waiting for an answer would never notice.
    answerAsk(false)
    call('cancel_job')
  }

  function close() {
    // Start may still be waiting for the drive.
    if (starting) call('cancel_job')
    // The image of a failed burn was kept for redo; leaving the page drops it.
    if (keepImage.value) {
      keepImage.value = false
      void request.value?.cleanup?.().catch(() => {})
    }
    status.value = 'idle'
    request.value = null
    if (s.view === 'process') s.back()
  }

  /** What a wait for the drive is for, for the line under the progress. */
  function waitText(seen: Seen, seconds: number) {
    if (seen === 'busy') return 'drive.busy'
    if (seen === 'settling') return 'drive.probing'
    // Only a disc gone for longer than a drive takes to find it again was really let out.
    return seen === 'empty' && seconds > EJECTED_SECONDS ? 'disc.putBack' : 'cal.waitDisc'
  }

  function listen() {
    on<number>('compose://progress', (p) => report(p))
    on<number>('job://progress', (p) => report(p))
    on<BurnProgress>('burn://progress', (p) => {
      // The step's own label says what is happening; the tools' English lines do not.
      reportStep(p.percent)
    })
    on<[Seen, number]>('drive://waiting', ([seen, seconds]) => {
      report(null, seen === 'ready' ? step.value?.label : () => t(waitText(seen, seconds)))
      // The page shows the drive as the wait sees it.
      void s.refreshDrives()
    })
  }

  return { request, burned, burnRecord, written, status, stepIndex, percent, message, failure, canReport, stopping, stopped, burnSettings, dangerous, totalSeconds, eta, stepSeconds, laterSeconds, burnAheadSeconds, open, openBurn, openErase, start, redo, stop, close, listen, pendingAsk, answerAsk }
})