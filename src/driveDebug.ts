import { ref, watch } from 'vue'

const KEY = 'discratcher.driveDebug'

function load() {
  try {
    return (localStorage.getItem(KEY) ?? (import.meta.env.DEV ? 'on' : 'off')) === 'on'
  } catch {
    return import.meta.env.DEV
  }
}
/** Whether what the app knows of the drive is shown over the page; off until turned on, save in development. */
export const driveDebug = ref(load())
watch(driveDebug, (on) => {
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off')
  } catch {
    // Kept for this session only.
  }
})
