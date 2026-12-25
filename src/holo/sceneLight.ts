// The lamp and the eye's distance being set: the design's own, shared by the groups without one,
// or a group's. They are the scene's, so they are saved, opened and undone with it; what the
// controls show is only read off them.
import { computed, ref, type Ref } from 'vue'
import { cylindricalToLampMm, DEFAULT_DISTANCE_MM, LAMP_PRESETS, LAMP_REACH_MM, LAMP_RIGHT_MM, lampMmToCylindrical, type LampPresetId, type Vec3 } from './constants'
import { lampPresetOf } from './lampMatch'
import { lightOf, type HoloLight, type HoloPosition, type HoloScene } from './scene'
import { deleteUserLamp, saveUserLamp, userLamps } from './userLamps'

export function useSceneLight(opts: {
  scene: Ref<HoloScene>
  /** The group shown. */
  position: () => HoloPosition
  /** The shown group and any picked with it: they take a light of their own together. */
  picked: () => HoloPosition[]
  /** The design is selected, so its shared light is the one being set, whatever the shown group has. */
  forDesign: () => boolean
  pushHistory: () => void
}) {
  const { scene, pushHistory } = opts
  /** The light being set. */
  const light = computed<HoloLight>(() => {
    if (!opts.forDesign()) return lightOf(scene.value, opts.position())
    const { lampMm, distanceMm, ...group } = opts.position()
    return lightOf(scene.value, group)
  })
  /** The shown group has a light of its own. */
  const own = computed(() => !!opts.position().lampMm)

  function setLight(to: Partial<HoloLight>) {
    const next = { ...light.value, ...to }
    const targets = opts.forDesign() || !own.value ? [scene.value] : opts.picked()
    for (const x of targets) Object.assign(x, { lampMm: [...next.lampMm], distanceMm: next.distanceMm })
  }
  /** Gives the picked groups a light of their own, starting from the one they are under, or back the shared one. */
  function setOwn(on: boolean) {
    if (on === own.value) return
    pushHistory()
    const now = light.value
    for (const q of opts.picked()) {
      if (on) Object.assign(q, { lampMm: [...now.lampMm], distanceMm: now.distanceMm })
      else {
        delete q.lampMm
        delete q.distanceMm
      }
    }
  }

  /** The radius and azimuth last set, kept while they still give the lamp: rounding, or a lamp straight ahead, would lose the azimuth. */
  const lampSet = ref({ radiusMm: LAMP_RIGHT_MM, azimuthDeg: 90 })
  const lampAt = computed(() => {
    const { lampMm } = light.value
    const { radiusMm, azimuthDeg } = lampSet.value
    return String(cylindricalToLampMm(radiusMm, azimuthDeg, lampMm[2])) === String(lampMm) ? lampSet.value : lampMmToCylindrical(lampMm, azimuthDeg)
  })
  function setLamp(to: { radiusMm?: number; azimuthDeg?: number; upMm?: number }) {
    const { radiusMm, azimuthDeg } = { ...lampAt.value, ...to }
    lampSet.value = { radiusMm: Math.min(LAMP_REACH_MM, Math.max(0, Math.round(radiusMm))), azimuthDeg: ((Math.round(azimuthDeg) % 360) + 360) % 360 }
    setLight({ lampMm: cylindricalToLampMm(lampSet.value.radiusMm, lampSet.value.azimuthDeg, to.upMm ?? light.value.lampMm[2]) })
  }

  /** The lamp's name, after what it is. */
  const preset = computed(() => lampPresetOf(light.value))
  function setPreset(id: string) {
    const mine = userLamps.value.find((l) => l.id === id)
    if (!mine && !(id in LAMP_PRESETS)) return
    const to: HoloLight = mine ?? { lampMm: LAMP_PRESETS[id as LampPresetId], distanceMm: DEFAULT_DISTANCE_MM }
    if (String(to.lampMm) === String(light.value.lampMm) && to.distanceMm === light.value.distanceMm) return
    pushHistory()
    setLight({ lampMm: [...to.lampMm] as Vec3, distanceMm: to.distanceMm })
  }

  return {
    light, own, setLight, setOwn, lampAt, setLamp, preset, setPreset,
    setDistance: (mm: number) => setLight({ distanceMm: Math.round(mm) }),
    save: (name: string) => void saveUserLamp(name, light.value.lampMm, light.value.distanceMm),
    forget: () => deleteUserLamp(preset.value),
  }
}
export type SceneLight = ReturnType<typeof useSceneLight>
