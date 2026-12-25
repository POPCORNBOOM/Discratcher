// Dragging rows of the design's tree. The tree keeps its order while a row is held; a line shows
// where it would land, or the group lights up when it would go inside. Nothing changes until it is
// let go, so a drag is one step of history, and Escape drops it.
//
// Rows are marked `data-kind` (group or item), `data-id` and `data-group`. `root` is their
// offset parent and does the scrolling.
import { onBeforeUnmount, reactive, ref, type Ref } from 'vue'
import type { Landing, Lane } from './treeMoves'

const THRESHOLD_PX = 4
/** This near the top or bottom the tree scrolls, px, and this fast, px a frame. */
const EDGE_PX = 24
const EDGE_STEP_PX = 6

export function useTreeDrag(opts: {
  root: Ref<HTMLElement | null>
  /** Everything that moves with `id`. */
  group: (lane: Lane, id: string) => string[]
  allowed: (ids: string[], to: Landing) => boolean
  drop: (ids: string[], to: Landing) => void
}) {
  const dragging = ref<string[]>([])
  /** The insertion line's height in the tree, px, or the group it would go inside. */
  const mark = reactive<{ top: number | null; into: string | null; refused: boolean }>({ top: null, into: null, refused: false })
  let held: { lane: Lane; id: string; ids: string[]; pointer: number; x: number; y: number; moved: boolean; el: HTMLElement } | null = null
  let at = { x: 0, y: 0 }
  let landing: Landing | null = null
  let frame = 0
  let dragged = false

  const rows = (kind: Lane, group?: string) =>
    [...(opts.root.value?.querySelectorAll<HTMLElement>(`[data-kind="${kind}"]`) ?? [])].filter((el) => !group || el.dataset.group === group)

  /** Where the pointer is among the rows, and what marks it. */
  function locate(lane: Lane): { to: Landing; top: number | null; into: string | null } | null {
    const root = opts.root.value
    if (!root) return null
    const box = root.getBoundingClientRect()
    if (at.x < box.left - 40 || at.x > box.right + 40) return null
    const inTree = (y: number) => y - box.top + root.scrollTop
    const groups = rows('group').map((el) => el.closest<HTMLElement>('[data-block]')!)
    if (!groups.length) return null
    if (lane === 'group') {
      const index = groups.findIndex((el) => { const r = el.getBoundingClientRect(); return at.y < r.top + r.height / 2 })
      const edge = index < 0 ? groups[groups.length - 1].getBoundingClientRect().bottom : groups[index].getBoundingClientRect().top
      return { to: { lane, groupId: '', index: index < 0 ? groups.length : index }, top: inTree(edge), into: null }
    }
    const block = groups.find((el) => at.y < el.getBoundingClientRect().bottom) ?? groups[groups.length - 1]
    const groupId = block.dataset.block!
    const mine = rows(lane, groupId)
    const index = mine.findIndex((el) => { const r = el.getBoundingClientRect(); return at.y < r.top + r.height / 2 })
    // Folded or empty, the group itself is the place: its top, where new things go.
    if (!mine.length) return { to: { lane, groupId, index: 0 }, top: null, into: groupId }
    const edge = index < 0 ? mine[mine.length - 1].getBoundingClientRect().bottom : mine[index].getBoundingClientRect().top
    return { to: { lane, groupId, index: index < 0 ? mine.length : index }, top: inTree(edge), into: null }
  }

  function look() {
    if (!held?.moved) return
    const found = locate(held.lane)
    const fits = !!found && opts.allowed(held.ids, found.to)
    landing = fits ? found.to : null
    mark.top = fits ? found.top : null
    mark.into = fits ? found.into : null
    mark.refused = !!found && !fits
  }
  /** The tree may scroll under a pointer that keeps still. */
  function tick() {
    const root = opts.root.value
    if (!held?.moved || !root) return
    const box = root.getBoundingClientRect()
    if (at.y < box.top + EDGE_PX) root.scrollTop -= EDGE_STEP_PX
    else if (at.y > box.bottom - EDGE_PX) root.scrollTop += EDGE_STEP_PX
    look()
    frame = requestAnimationFrame(tick)
  }

  function start(e: PointerEvent, lane: Lane, id: string) {
    dragged = false
    // Shift and Ctrl/Cmd pick, they do not drag; a row's buttons do their own thing.
    if (e.button !== 0 || e.shiftKey || e.metaKey || e.ctrlKey || (e.target as HTMLElement).closest('button')) return
    held = { lane, id, ids: [id], pointer: e.pointerId, x: e.clientX, y: e.clientY, moved: false, el: e.currentTarget as HTMLElement }
  }
  function move(e: PointerEvent) {
    if (!held || e.pointerId !== held.pointer) return
    at = { x: e.clientX, y: e.clientY }
    if (held.moved || Math.hypot(e.clientX - held.x, e.clientY - held.y) < THRESHOLD_PX) return
    held.moved = dragged = true
    held.ids = opts.group(held.lane, held.id)
    dragging.value = held.ids
    try {
      held.el.setPointerCapture(e.pointerId)
    } catch {
      // A pointer that is already gone cannot be held.
    }
    window.addEventListener('keydown', escape, true)
    tick()
  }
  function stop(drop: boolean) {
    const was = held
    held = null
    cancelAnimationFrame(frame)
    window.removeEventListener('keydown', escape, true)
    dragging.value = []
    Object.assign(mark, { top: null, into: null, refused: false })
    if (drop && was?.moved && landing) opts.drop(was.ids, landing)
    landing = null
  }
  function end(e: PointerEvent) {
    if (!held || e.pointerId !== held.pointer) return
    at = { x: e.clientX, y: e.clientY }
    look()
    stop(e.type === 'pointerup')
  }
  function escape(e: KeyboardEvent) {
    if (e.key !== 'Escape') return
    e.preventDefault()
    e.stopPropagation()
    stop(false)
  }
  onBeforeUnmount(() => stop(false))

  /** True once for the click that ends a drag, which should pick nothing. */
  function swallowClick() {
    const was = dragged
    dragged = false
    return was
  }
  return { dragging, mark, start, move, end, swallowClick }
}
