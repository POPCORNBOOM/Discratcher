// The designs opened or saved before, newest first, as the app keeps them.
import { ref } from 'vue'
import { call, type RecentDesign } from '../api'

export const recentDesigns = ref<RecentDesign[]>([])

export async function loadRecents() {
  try {
    recentDesigns.value = await call<RecentDesign[]>('design_recents')
  } catch {
    recentDesigns.value = []
  }
}

export async function forgetRecent(dir: string) {
  recentDesigns.value = await call<RecentDesign[]>('design_forget_recent', { dir })
}

/** Point a moved design at its new folder. */
export async function relocateRecent(old: string, dir: string) {
  recentDesigns.value = await call<RecentDesign[]>('design_relocate_recent', { old, dir })
}
