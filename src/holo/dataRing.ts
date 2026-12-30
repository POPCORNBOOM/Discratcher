// Files written in the inner ring, so the disc is a data disc too: the list, the ring's width, and
// what the app says the files need.
import { computed, ref, watch, type Ref } from 'vue'
import { call, pickDataSources, pickFolder } from '../api'
import { worded } from '../messages'
import type { DiscGeometryPreset } from '../types'
import { asVolumeLabel, tidyData, type HoloDataArea, type HoloScene } from './scene'

/** What `data_area::plan` says about the area (`DataSummary`). */
interface DataSummary { files: number; bytes: number; maxBytes: number; outerMm: number }

export function useDataRing(opts: {
  scene: Ref<HoloScene>
  /** The disc it is laid out on. */
  preset: () => DiscGeometryPreset
  pushHistory: () => void
}) {
  const { scene, pushHistory } = opts
  const dataSources = computed(() => scene.value.data?.sources ?? [])
  const dataSummary = ref<DataSummary | null>(null)
  const dataError = ref('')

  function setData(sources: HoloDataArea['sources'], roomBytes: number | undefined) {
    pushHistory()
    scene.value.data = tidyData({ sources, roomBytes })
  }
  function addDataPaths(paths: string[]) {
    const have = new Set(dataSources.value.map((s) => s.path))
    const fresh = paths.filter((p) => !have.has(p))
    if (fresh.length) setData([...dataSources.value, ...fresh.map((path) => ({ path }))], scene.value.data?.roomBytes)
  }
  async function addDataFiles() {
    addDataPaths(await pickDataSources())
  }
  async function addDataFolder() {
    const dir = await pickFolder()
    if (dir) addDataPaths([dir])
  }
  function removeDataSource(path: string) {
    setData(dataSources.value.filter((s) => s.path !== path), scene.value.data?.roomBytes)
  }
  /** Automatic: the room fits the files. Off: it starts as they need it, to be made more. */
  function setDataAuto(auto: boolean) {
    setData([...dataSources.value], auto ? undefined : (dataSummary.value?.bytes ?? 0))
  }
  function setDataRoom(bytes: number) {
    if (scene.value.data) scene.value.data.roomBytes = bytes
  }

  /** The disc's name from its field, which is left showing what the disc will carry. */
  function setVolumeLabel(field: HTMLInputElement) {
    const label = asVolumeLabel(field.value)
    field.value = label
    if (label === (scene.value.volumeLabel ?? '')) return
    pushHistory()
    scene.value.volumeLabel = label || undefined
  }

  let asked = 0
  watch(
    [() => JSON.stringify(scene.value.data ?? null), opts.preset],
    async () => {
      const data = scene.value.data
      const ask = ++asked
      if (!data) {
        dataSummary.value = null
        dataError.value = ''
        return
      }
      const preset = opts.preset()
      try {
        const now = await call<DataSummary | null>('holo_data_area', { data, preset })
        if (ask !== asked) return
        dataSummary.value = now
        dataError.value = ''
      } catch (e) {
        if (ask !== asked) return
        dataError.value = worded(e)
      }
    },
    { immediate: true },
  )

  return { dataSources, dataSummary, dataError, addDataFiles, addDataFolder, removeDataSource, setDataAuto, setDataRoom, setVolumeLabel }
}
