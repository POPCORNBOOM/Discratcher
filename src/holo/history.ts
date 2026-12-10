// Undo and redo for the design: whole scenes, taken just before each change.
import { ref, type Ref } from 'vue'
import { cloneScene, type HoloScene } from './scene'

const MAX_HISTORY = 60
/** A slider sends many changes; those starting within this long of one another are one step, ms. */
const ONE_EDIT_MS = 350

export function useSceneHistory(scene: Ref<HoloScene>) {
  const undoStack = ref<HoloScene[]>([])
  const redoStack = ref<HoloScene[]>([])

  function record(before: HoloScene) {
    undoStack.value.push(before)
    if (undoStack.value.length > MAX_HISTORY) undoStack.value.shift()
    redoStack.value = []
  }
  /** Call just before a change: it is one step. */
  const pushHistory = () => record(cloneScene(scene.value))

  let editing = false
  /** Call as a control is taken hold of: the changes it then makes are one step. */
  function beginControlEdit() {
    if (editing) return
    pushHistory()
    editing = true
    window.setTimeout(() => (editing = false), ONE_EDIT_MS)
  }

  /** Go to the last scene of `from`, leaving the one now on `to`; false when there is none. */
  function step(from: Ref<HoloScene[]>, to: Ref<HoloScene[]>): boolean {
    const next = from.value.pop()
    if (!next) return false
    to.value.push(cloneScene(scene.value))
    scene.value = next
    return true
  }

  /** For `useListDrag`: a drag is one step, and only when the order did change. */
  let dragBefore: HoloScene | null = null
  const dragHistory = {
    begin: () => {
      dragBefore = cloneScene(scene.value)
    },
    finish: (changed: boolean) => {
      if (changed && dragBefore) record(dragBefore)
      dragBefore = null
    },
  }

  function clearHistory() {
    undoStack.value = []
    redoStack.value = []
  }

  return { undoStack, redoStack, pushHistory, beginControlEdit, dragHistory, clearHistory, stepBack: () => step(undoStack, redoStack), stepForward: () => step(redoStack, undoStack) }
}
