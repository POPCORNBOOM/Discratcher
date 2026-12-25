// Moving things about the design's tree: groups among themselves, models and pictures within a
// group or into another. Only the scene is worked on here; `treeDrag.ts` says where to.
import { isModel, positionOf, type HoloPosition, type HoloScene } from './scene'

export type Lane = 'group' | 'item'
/** A place in a lane: before the thing now at `index`, in the group `groupId` (unused for groups). */
export interface Landing { lane: Lane; groupId: string; index: number }

/** `list` with `moving` taken out and set down before what was at `index`. */
function insertedAt<T extends { id: string }>(list: T[], moving: T[], index: number): T[] {
  const ids = new Set(moving.map((x) => x.id))
  const rest = list.filter((x) => !ids.has(x.id))
  const at = list.slice(0, index).filter((x) => !ids.has(x.id)).length
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)]
}

/** A group at every angle holds pictures only. */
export function canLand(scene: HoloScene, ids: string[], to: Landing): boolean {
  if (to.lane === 'group') return true
  const q = scene.positions.find((x) => x.id === to.groupId)
  return !!q && !(q.spin && ids.some((id) => positionOf(scene, id)?.items.some((i) => i.id === id && isModel(i))))
}

const orderOf = (scene: HoloScene) => scene.positions.map((q) => [q.id, ...q.items.map((i) => i.id)].join()).join(';')

/** Set the things `ids` down at `to`, together and in the order the tree has them. `before` is called once if that changes anything. */
export function moveTo(scene: HoloScene, ids: string[], to: Landing, before: () => void): boolean {
  if (!canLand(scene, ids, to)) return false
  const target = scene.positions.find((q) => q.id === to.groupId)
  const moving = scene.positions.flatMap((q) => q.items.filter((i) => ids.includes(i.id)))
  const positions = to.lane === 'group'
    ? insertedAt(scene.positions, scene.positions.filter((q) => ids.includes(q.id)), to.index)
    : scene.positions.map((q): HoloPosition => ({ ...q, items: q === target ? insertedAt(q.items, moving, to.index) : q.items.filter((i) => !ids.includes(i.id)) }))
  if (orderOf({ ...scene, positions }) === orderOf(scene)) return false
  before()
  scene.positions = positions
  return true
}

/** One place up or down the tree for `ids`, on past the end of a group into its neighbour; null at the very end. A scattered pick first closes up. */
export function stepFrom(scene: HoloScene, lane: Lane, ids: string[], by: 1 | -1): Landing | null {
  const at = lane === 'group' ? 0 : scene.positions.findIndex((q) => q.items.some((x) => ids.includes(x.id)))
  if (at < 0) return null
  const listOf = (q: HoloPosition): { id: string }[] => (lane === 'group' ? scene.positions : q.items)
  const list = listOf(scene.positions[at])
  const places = list.flatMap((x, i) => (ids.includes(x.id) ? [i] : []))
  const [first, last] = [places[0], places[places.length - 1]]
  const here = scene.positions[at].id
  if (last - first !== places.length - 1) return { lane, groupId: here, index: first }
  if (by < 0 ? first > 0 : last < list.length - 1) return { lane, groupId: here, index: by < 0 ? first - 1 : last + 2 }
  if (lane === 'group') return null
  for (let k = at + by; scene.positions[k]; k += by) {
    const to = { lane, groupId: scene.positions[k].id, index: by < 0 ? listOf(scene.positions[k]).length : 0 }
    if (canLand(scene, ids, to)) return to
  }
  return null
}
