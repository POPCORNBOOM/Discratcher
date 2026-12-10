// Reordering a list by dragging its items, be it a column of rows or tabs that wrap: the held item
// follows the pointer, the others glide to their new places as the order changes, and on release
// the held one settles into its own. Items picked together move together: they first close up round
// the held one, then go as a block. Alt with an arrow key moves the focused item, or its group, one
// place.
import { nextTick, ref, type Ref } from 'vue'

export interface ListDrag {
  /** The items being dragged, by id. */
  dragging: Ref<string[]>
  start: (e: PointerEvent, id: string) => void
  move: (e: PointerEvent) => void
  end: (e: PointerEvent) => void
  key: (e: KeyboardEvent, id: string) => void
  /** True once for the click that ends a drag, which should pick nothing. */
  swallowClick: () => boolean
}

const motionMs = () =>
  matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--oc-duration-layout')) || 0
const motionEase = () => getComputedStyle(document.documentElement).getPropertyValue('--oc-ease').trim() || 'ease'
const shift = (x: number, y: number) => `translate(${x}px, ${y}px)`

/** `list` with the `group` items gathered in order, `id` among them landing at index `to`. */
export function placedGroup<T extends { id: string }>(list: T[], group: string[], id: string, to: number): T[] {
  const rest = list.filter((x) => !group.includes(x.id))
  const moving = group.map((g) => list.find((x) => x.id === g)!).filter(Boolean)
  const at = Math.max(0, Math.min(rest.length, to - group.indexOf(id)))
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)]
}

/**
 * `list` holds items marked `data-drag-id` (or `attr`, for a list inside another's), and must be
 * their offset parent. It is a column, moved along with Up and Down, unless it `wraps`: then items
 * run left to right and over into further lines, moved along with Left and Right. `ids` is the
 * order now; `group` names the items that move with `id`, in list order (just `id` when it is not
 * picked with others); `place` sets the order to `placedGroup`'s. `begin` is called once a drag (or
 * key) is about to change the order, and `finish` once it is over, told whether the order did
 * change: one step of history.
 */
export function useListDrag(opts: {
  list: Ref<HTMLElement | null>
  ids: () => string[]
  group?: (id: string) => string[]
  place: (group: string[], id: string, to: number) => void
  begin: () => void
  finish: (changed: boolean) => void
  attr?: string
  wraps?: boolean
}): ListDrag {
  const attr = opts.attr ?? 'data-drag-id'
  const [backKey, onKey] = opts.wraps ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown']
  /** Sideways counts only where items stand side by side. */
  const across = (dx: number) => (opts.wraps ? dx : 0)
  const dragging = ref<string[]>([])
  let drag: { id: string; group: string[]; pointer: number; x: number; y: number; grabX: number; grabY: number; order: string; moved: boolean } | null = null
  let dragged = false
  const elements = () => [...(opts.list.value?.querySelectorAll<HTMLElement>(`[${attr}]`) ?? [])]
  const element = (id: string) => opts.list.value?.querySelector<HTMLElement>(`[${attr}="${CSS.escape(id)}"]`) ?? null
  const groupOf = (id: string) => {
    const g = opts.group?.(id) ?? [id]
    return g.includes(id) ? g : [id]
  }

  // Places come from layout (offsetLeft, offsetTop), which animations do not move, so the target
  // never jitters. Glides are added to a held item's own offset, so it can glide and follow at once.
  const glideFrom = (el: HTMLElement, from: string, ms: number) =>
    el.animate([{ transform: from }, { transform: shift(0, 0) }], { duration: ms, easing: motionEase(), composite: 'add' })

  /** Run `change` to the order, then glide every item from where it was seen to where it now is. */
  async function glide(change: () => void, after?: () => void) {
    const seen = elements().map((el) => ({ el, was: el.getBoundingClientRect() }))
    change()
    await nextTick()
    after?.()
    const ms = motionMs()
    if (!ms) return
    for (const { el, was } of seen) {
      const now = el.getBoundingClientRect()
      const [dx, dy] = [across(was.left - now.left), was.top - now.top]
      if (Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5) glideFrom(el, shift(dx, dy), ms)
    }
  }

  /** Move the held items, all by the held one's offset from its slot, so the group keeps together. */
  function follow(d: NonNullable<typeof drag>, x: number, y: number) {
    const el = element(d.id)
    const box = opts.list.value?.getBoundingClientRect()
    if (!el || !box) return
    const t = shift(across(x - d.grabX - box.left - el.offsetLeft), y - d.grabY - box.top - el.offsetTop)
    for (const g of d.group) {
      const held = element(g)
      if (held) held.style.transform = t
    }
  }

  function start(e: PointerEvent, id: string) {
    dragged = false
    const el = e.currentTarget as HTMLElement
    // Buttons in the item do their own thing; Shift and Ctrl/Cmd pick, they do not drag.
    const button = (e.target as HTMLElement).closest('button')
    if (e.button !== 0 || opts.ids().length < 2 || e.shiftKey || e.metaKey || e.ctrlKey || (button && button !== el)) return
    const r = el.getBoundingClientRect()
    drag = { id, group: [id], pointer: e.pointerId, x: e.clientX, y: e.clientY, grabX: e.clientX - r.left, grabY: e.clientY - r.top, order: opts.ids().join(), moved: false }
  }

  async function move(e: PointerEvent) {
    const d = drag
    if (!d || e.pointerId !== d.pointer) return
    const followNow = () => drag === d && follow(d, e.clientX, e.clientY)
    if (!d.moved) {
      if (Math.hypot(across(e.clientX - d.x), e.clientY - d.y) < 4) return
      d.moved = true
      d.group = groupOf(d.id)
      dragging.value = d.group
      opts.begin()
      try {
        ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
      } catch {
        // A pointer that is already gone cannot be held; the drag still follows its moves.
      }
      // A picked group closes up round the held item before it goes anywhere.
      if (d.group.length > 1) {
        await glide(() => opts.place(d.group, d.id, opts.ids().indexOf(d.id)), followNow)
        return
      }
    }
    followNow()
    // The slot whose middle is nearest the held item's middle is where it goes.
    const box = opts.list.value?.getBoundingClientRect()
    const held = element(d.id)
    if (!box || !held) return
    const x = e.clientX - d.grabX - box.left + held.offsetWidth / 2
    const y = e.clientY - d.grabY - box.top + held.offsetHeight / 2
    let to = -1
    let best = Infinity
    for (const el of elements()) {
      const dist = Math.hypot(across(x - el.offsetLeft - el.offsetWidth / 2), y - el.offsetTop - el.offsetHeight / 2)
      if (dist < best) {
        best = dist
        to = opts.ids().indexOf(el.getAttribute(attr)!)
      }
    }
    if (to < 0 || to === opts.ids().indexOf(d.id)) return
    await glide(() => opts.place(d.group, d.id, to), followNow)
  }

  function end(e: PointerEvent) {
    const d = drag
    if (!d || e.pointerId !== d.pointer) return
    drag = null
    dragging.value = []
    dragged = d.moved
    const ms = motionMs()
    for (const g of d.group) {
      const el = element(g)
      if (!el?.style.transform) continue
      const held = el.style.transform
      el.style.transform = ''
      if (ms) glideFrom(el, held, ms)
    }
    if (d.moved) opts.finish(opts.ids().join() !== d.order)
  }

  function key(e: KeyboardEvent, id: string) {
    if (!e.altKey || (e.key !== backKey && e.key !== onKey)) return
    e.preventDefault()
    const ids = opts.ids()
    const group = groupOf(id)
    const first = ids.indexOf(group[0])
    const last = ids.indexOf(group[group.length - 1])
    const step = e.key === backKey ? -1 : 1
    // A scattered group first closes up; a gathered one moves past its neighbour.
    const gathered = last - first === group.length - 1
    if (gathered && (step < 0 ? first === 0 : last === ids.length - 1)) return
    const to = ids.indexOf(id) + (gathered ? step : 0)
    opts.begin()
    void glide(() => opts.place(group, id, to), () => element(id)?.focus()).then(() => opts.finish(opts.ids().join() !== ids.join()))
  }

  function swallowClick() {
    const was = dragged
    dragged = false
    return was
  }

  return { dragging, start, move, end, key, swallowClick }
}
