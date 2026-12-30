// The flat positions' pictures in the 3D editor: each lies on the disc in its position's frame,
// greyed as `artwork::Composition::sample` greys it, clipped to the kept region unless selected.
// One with depth is raised by it, and stands there as a model does.
import {
  AlwaysDepth,
  BufferGeometry,
  DoubleSide,
  EqualStencilFunc,
  Float32BufferAttribute,
  FrontSide,
  Group,
  KeepStencilOp,
  LineBasicMaterial,
  LineLoop,
  LinearFilter,
  LinearMipmapLinearFilter,
  Matrix4,
  Mesh,
  NearestFilter,
  PlaneGeometry,
  ReplaceStencilOp,
  ShaderMaterial,
  TextureLoader,
  Vector2,
  Vector4,
  ZeroStencilOp,
  type Texture,
} from 'three'
import { tint } from '../theme'
import { layerBox, layerExtent } from '../layers'
import { RING_GLSL, ringBand } from '../ringMap'
import type { DepthMap } from './relief'
import type { HoloImage, HoloPosition, Placed } from './scene'

const VERTEX = `
uniform mat4 toGroup;
varying vec2 vUv;
varying vec2 vAt;
void main() {
  vUv = uv;
  vAt = (toGroup * vec4(position, 1.0)).xy;
  gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
}
`
const FRAGMENT = `
uniform sampler2D map;
uniform sampler2D cropMap;
uniform float gain, shift, invert, colour, hasCrop, inner, outer, opacity, picked;
// Placed as \`Composition\` places it. ext is the picture's width and height, box the square or
// rectangle it fills (a ring's square), ring 1 when it is bent into a ring. A repeating picture is
// drawn over the whole disc (wide 1) and placed here: place its centre and turn's cosine and
// sine, grid a tile cell's width and height, the grid's turn, and the row stagger.
uniform float wide, ring;
// The ring's band, as \`ringBand\` gives it.
uniform vec4 band;
uniform vec4 place, grid;
uniform vec2 ext, box;
uniform float stagger;
// A pixelated picture takes each of its own pixels (pixels across and down) whole, as the burn
// does; the texture is only a thumbnail, so its filter alone cannot.
uniform float pixelated;
uniform vec2 pixels;
varying vec2 vUv;
varying vec2 vAt;
${RING_GLSL}
void main() {
  float r = length(vAt);
  vec2 cuv = vec2(vAt.x, -vAt.y) / max(2.0 * outer, 1e-4) + 0.5;
  bool kept = r >= inner && r <= outer && (hasCrop < 0.5 || texture2D(cropMap, cuv).r >= 0.5);
  if (!kept && picked < 0.5) discard;
  // From the picture's centre, unturned, y down.
  vec2 local = vec2(vUv.x - 0.5, 0.5 - vUv.y) * box;
  if (wide > 0.5) {
    vec2 d = vec2(vAt.x, -vAt.y) / max(2.0 * outer, 1e-4) - place.xy;
    if (grid.x > 0.0) {
      float gc = cos(grid.z), gs = sin(grid.z);
      vec2 g = vec2(gc * d.x + gs * d.y, -gs * d.x + gc * d.y);
      float row = floor(g.y / grid.y + 0.5);
      g.x -= mod(row, 2.0) * stagger * grid.x;
      g.x -= floor(g.x / grid.x + 0.5) * grid.x;
      g.y -= row * grid.y;
      d = vec2(gc * g.x - gs * g.y, gs * g.x + gc * g.y);
    }
    local = vec2(place.z * d.x + place.w * d.y, -place.w * d.x + place.z * d.y);
  }
  vec2 st = ring > 0.5 ? ringUv(local, ext, band) : local / ext + 0.5;
  if (st.x < 0.0 || st.y < 0.0 || st.x > 1.0 || st.y > 1.0) discard;
  if (pixelated > 0.5) st = (min(floor(st * pixels), pixels - 1.0) + 0.5) / pixels;
  vec2 uv = vec2(st.x, 1.0 - st.y);
  vec4 t = texture2D(map, uv);
  vec3 base = colour > 0.5 ? t.rgb * 255.0 : vec3(dot(t.rgb, vec3(0.299, 0.587, 0.114)) * 255.0);
  vec3 v = clamp((base - 128.0) * gain + 128.0 + shift, 0.0, 255.0);
  if (invert > 0.5) v = 255.0 - v;
  // Raised, what is not there must hide nothing.
  if (t.a < 0.02) discard;
  gl_FragColor = vec4(v / 255.0, t.a * opacity * (kept ? 0.95 : 0.2));
}
`

/** `artwork::contrast_gain`. */
const contrastGain = (contrast: number) => {
  const c = Math.min(100, Math.max(-100, contrast)) * 2.55
  return (259 * (c + 255)) / (255 * (259 - c))
}

/** A picture as the editor draws it. */
export type DrawnImage = Placed<HoloImage> & {
  /** Raised by the depth of its picture: from its nearest part to its farthest as a share of its long edge, and how far its middle stands off the disc, mm. */
  raised?: { thickness: number; depthMm: number }
}

/** Points along the long edge of a raised picture: finer shows no more, and the pointer has all of them to look through. */
const RAISED_POINTS = 180
/** A sheet a unit across, its points as near as `map` has them: half a unit to either side of its middle. */
function raisedSheet(map: DepthMap): PlaneGeometry {
  const { width: w, height: h, near } = map
  const step = Math.max(1, Math.max(w, h) / RAISED_POINTS)
  const [nx, ny] = [Math.max(1, Math.round(w / step)), Math.max(1, Math.round(h / step))]
  const sheet = new PlaneGeometry(1, 1, nx, ny)
  const at = sheet.getAttribute('position')
  // By rows from the top, as the map is.
  for (let j = 0, i = 0; j <= ny; j++) {
    const y = Math.min(h - 1, Math.round((j / ny) * (h - 1)))
    for (let k = 0; k <= nx; k++, i++) at.setZ(i, near[y * w + Math.min(w - 1, Math.round((k / nx) * (w - 1)))] - 0.5)
  }
  return sheet
}

interface Entry {
  mesh: Mesh<PlaneGeometry, ShaderMaterial>
  /** What the sheet of a raised picture was made by; it is the entry's own. Any other has the one plane. */
  depth: DepthMap | null
  outline: LineLoop
  /** Drawn right after a raised picture (`sinkMaterial`). */
  sink: Mesh
  url: string
  texture: Texture | null
  /** As last drawn, and the diameter in mm, for `place` while a handle is dragged. */
  img: DrawnImage | null
  across: number
}

/** The placement a handle changes. */
export type PicturePlacement = Pick<HoloImage, 'x' | 'y' | 'size' | 'stretchX' | 'stretchY' | 'rotationDeg'>

/**
 * Lay `e` where `img` stands, `across` mm being the diameter: a plane over the box it fills, or for
 * a repeating picture over the whole disc with the placement in the shader, as `Composition` has it.
 */
function placeEntry(e: Entry, img: DrawnImage, across: number) {
  const [ew, eh] = layerExtent(img)
  const [bw, bh] = layerBox(img)
  const turn = (img.rotationDeg * Math.PI) / 180
  const raised = e.depth && img.raised
  const z = raised ? raised.depthMm : e.mesh.position.z
  // Never quite flat: a sheet with no depth at all cannot be found by the pointer.
  const deep = raised ? Math.max(0.01, raised.thickness * img.size * across) : 1
  if (img.repeat) {
    e.mesh.scale.set(across, across, 1)
    e.mesh.position.set(0, 0, z)
    e.mesh.rotation.set(0, 0, 0)
  } else {
    e.mesh.scale.set(bw * across, bh * across, deep)
    e.mesh.position.set(img.x * across, -img.y * across, z)
    // Clockwise as seen.
    e.mesh.rotation.set(0, 0, -turn)
  }
  e.mesh.updateMatrix()
  const u = e.mesh.material.uniforms
  u.toGroup.value.copy(e.mesh.matrix)
  u.wide.value = img.repeat ? 1 : 0
  u.ring.value = img.ring ? 1 : 0
  ;(u.band.value as Vector4).set(...ringBand(img, (ew || 1) / (eh || 1)))
  ;(u.place.value as Vector4).set(img.x, img.y, Math.cos(turn), Math.sin(turn))
  ;(u.ext.value as Vector2).set(ew || 1, eh || 1)
  ;(u.box.value as Vector2).set(bw || 1, bh || 1)
  const fill = Math.min(1, Math.max(0.1, img.repeatDensity / 100))
  ;(u.grid.value as Vector4).set(img.repeat ? (bw || 1) / fill : 0, img.repeat ? (bh || 1) / fill : 0, (img.repeatAngle * Math.PI) / 180, 0)
  u.stagger.value = Math.min(1, Math.max(0, img.repeatStagger / 100))
}

export interface FlatPictureState {
  images: readonly DrawnImage[]
  /** How near the parts of a raised picture are, by path. */
  depths: ReadonlyMap<string, DepthMap>
  positions: readonly HoloPosition[]
  positionId: string
  /** Each picture's thumbnail, a data URL, by path. */
  thumbnails: Readonly<Record<string, string>>
  /** Position crop mask lookup. */
  cropFor: (positionId: string) => { texture: Texture; hasCrop: boolean }
  /** Picture shown unclipped at full bounds when picked. */
  pickedId: string | null
  /** When set, the only picture drawn. */
  only: string | null
  innerRadiusMm: number
  outerRadiusMm: number
}

function pictureMaterial(cropMap: Texture | null): ShaderMaterial {
  return new ShaderMaterial({
    vertexShader: VERTEX,
    fragmentShader: FRAGMENT,
    transparent: true,
    depthWrite: false,
    uniforms: {
      map: { value: null }, cropMap: { value: cropMap }, toGroup: { value: new Matrix4() },
      gain: { value: 1 }, shift: { value: 0 }, invert: { value: 0 }, colour: { value: 0 },
      hasCrop: { value: 0 }, inner: { value: 0 }, outer: { value: 0 }, opacity: { value: 1 }, picked: { value: 0 },
      wide: { value: 0 }, ring: { value: 0 }, band: { value: new Vector4() }, place: { value: new Vector4() }, grid: { value: new Vector4() }, ext: { value: new Vector2(1, 1) }, box: { value: new Vector2(1, 1) }, stagger: { value: 0 },
      pixelated: { value: 0 }, pixels: { value: new Vector2(1, 1) },
    },
  })
}

/** Standing in space, near parts hide far ones, seen from either side; flat, a picture only lies over what is below it in the list. */
function raise(m: ShaderMaterial, on: boolean) {
  if (m.depthWrite !== on) Object.assign(m, { depthWrite: on, side: on ? DoubleSide : FrontSide, stencilWrite: on, stencilRef: 1, stencilZPass: on ? ReplaceStencilOp : KeepStencilOp, needsUpdate: true })
}

/**
 * Takes the depth of the raised picture just drawn away again, where it is seen (its stencil).
 * Its parts hide each other by it, but a picture higher in the list covers it however near it
 * comes, as on the disc; models drawn before keep theirs. Needs a stencil buffer.
 */
const sinkMaterial = () => new ShaderMaterial({
  // The whole view, as far as can be.
  vertexShader: 'void main() { gl_Position = vec4(position.xy * 2.0, 1.0, 1.0); }',
  fragmentShader: 'void main() { gl_FragColor = vec4(0.0); }',
  transparent: true,
  side: DoubleSide,
  colorWrite: false,
  depthFunc: AlwaysDepth,
  stencilWrite: true,
  stencilRef: 1,
  stencilFunc: EqualStencilFunc,
  stencilZPass: ZeroStencilOp,
})

export function createFlatPictures(groupFor: (positionId: string) => Group, redraw: () => void) {
  const entries = new Map<string, Entry>()
  const loader = new TextureLoader()
  /** Pictures on their way to the graphics card. */
  const coming = new Set<Promise<void>>()
  function load(url: string): Texture {
    let texture!: Texture
    const here: Promise<void> = new Promise<void>((done) => {
      texture = loader.load(url, () => (redraw(), done()), undefined, () => done())
    }).then(() => void coming.delete(here))
    coming.add(here)
    return texture
  }
  /** Once every picture asked for so far can be drawn. */
  const loaded = async () => {
    while (coming.size) await Promise.all(coming)
  }
  const square = new BufferGeometry().setAttribute('position', new Float32BufferAttribute([-0.5, -0.5, 0, 0.5, -0.5, 0, 0.5, 0.5, 0, -0.5, 0.5, 0], 3))
  // Transparent, so `renderOrder` puts it over the (transparent) pictures.
  const outlineMaterial = tint(new LineBasicMaterial({ transparent: true, depthTest: false }), '--oc-primary')
  const plane = new PlaneGeometry(1, 1)
  /** Never drawn: there for the shaders to be made before the first picture needs them, flat or raised. */
  const standIn = new Group()
  for (const raised of [false, true]) {
    const m = new Mesh(plane, pictureMaterial(null))
    raise(m.material, raised)
    standIn.add(m)
  }
  const sinks = sinkMaterial()
  standIn.add(new Mesh(plane, sinks))

  /** The picture outlined, for the pointer is on it. */
  let outlined: string | null = null

  function drop(id: string, e: Entry) {
    e.mesh.removeFromParent()
    if (e.depth) e.mesh.geometry.dispose()
    e.mesh.material.dispose()
    e.texture?.dispose()
    entries.delete(id)
  }

  function sync(st: FlatPictureState) {
    // Lower in its position's list is drawn first, under what is higher.
    const depth = (i: Placed<HoloImage>) => st.positions.find((q) => q.id === i.positionId)?.items.findIndex((x) => x.id === i.id) ?? 0
    const shown = [...st.images].sort((a, b) => depth(b) - depth(a))
    const ids = new Set(shown.map((i) => i.id))
    for (const [id, e] of entries) if (!ids.has(id)) drop(id, e)
    // Share of the diameter to mm, y down to y up: the picture's frame to the scene's.
    const across = 2 * st.outerRadiusMm
    /** The lowest one's `renderOrder`: under the zones of the disc (3), but not from a raised one up, for they would lie over what of it is below the disc. */
    let lowest = 2
    shown.forEach((img, order) => {
      const url = st.thumbnails[img.path] ?? ''
      let e = entries.get(img.id)
      if (!e) {
        const mesh = new Mesh(plane, pictureMaterial(st.cropFor(img.positionId).texture))
        mesh.userData.imageId = img.id
        const outline = new LineLoop(square, outlineMaterial)
        outline.raycast = () => {}
        outline.renderOrder = 49
        const sink = new Mesh(plane, sinks)
        sink.frustumCulled = false
        mesh.add(outline, sink)
        e = { mesh, outline, sink, depth: null, url: '', texture: null, img: null, across }
        entries.set(img.id, e)
      }
      if (e.url !== url) {
        e.texture?.dispose()
        e.texture = url ? load(url) : null
        e.url = url
      }
      if (e.texture) {
        // Pixelated samples each pixel's centre (the shader), so neighbouring screen pixels can
        // jump a whole picture pixel: a mipmap would read that jump as minification and blur.
        const mag = img.pixelated ? NearestFilter : LinearFilter
        if (e.texture.magFilter !== mag) {
          e.texture.magFilter = mag
          e.texture.minFilter = img.pixelated ? NearestFilter : LinearMipmapLinearFilter
          // Not before it has come: it is sent to the graphics card then anyway.
          if (e.texture.image) e.texture.needsUpdate = true
        }
      }
      const depth = (img.raised && st.depths.get(img.path)) ?? null
      if (e.depth !== depth) {
        if (e.depth) e.mesh.geometry.dispose()
        e.mesh.geometry = depth ? raisedSheet(depth) : plane
        e.depth = depth
      }
      raise(e.mesh.material, !!depth)
      e.sink.visible = !!depth
      if (depth) lowest = Math.max(lowest, 5 - order)
      const group = groupFor(img.positionId)
      if (e.mesh.parent !== group) group.add(e.mesh)
      e.mesh.position.z = 0.06 + order * 0.002
      e.img = img
      e.across = across
      placeEntry(e, img, across)
      // Kept under the outline and handles (49 up); pictures that tie go by their height, set above.
      e.mesh.renderOrder = Math.min(48, lowest + order)
      e.sink.renderOrder = e.mesh.renderOrder + 0.5
      e.mesh.visible = !!e.texture && (!st.only || st.only === img.id)
      e.outline.visible = img.id === outlined && !img.repeat
      const crop = st.cropFor(img.positionId)
      const u = e.mesh.material.uniforms
      u.map.value = e.texture
      u.cropMap.value = crop.texture
      u.hasCrop.value = crop.hasCrop ? 1 : 0
      u.gain.value = contrastGain(img.contrast)
      u.shift.value = Math.min(100, Math.max(-100, img.brightness)) * 2.55
      u.invert.value = img.invert ? 1 : 0
      u.colour.value = img.colour ? 1 : 0
      u.pixelated.value = img.pixelated ? 1 : 0
      ;(u.pixels.value as Vector2).set(Math.max(1, img.width), Math.max(1, img.height))
      u.inner.value = st.innerRadiusMm
      u.outer.value = st.outerRadiusMm
      u.opacity.value = img.positionId === st.positionId ? 1 : 0.4
      u.picked.value = img.id === st.pickedId ? 1 : 0
    })
  }

  /** Shows picture `id` at `at` while a handle is dragged, before the scene takes it. */
  function place(id: string, at: PicturePlacement) {
    const e = entries.get(id)
    if (e?.img) placeEntry(e, { ...e.img, ...at }, e.across)
  }

  /** The picture's mesh, to hang the move, turn and size handles on. */
  function meshOf(id: string | null): Mesh | undefined {
    return id ? entries.get(id)?.mesh : undefined
  }

  /** A position's pictures that are drawn, to pick with the pointer. */
  function pickable(positionId: string, images: readonly Placed<HoloImage>[]): Mesh[] {
    return images.filter((i) => i.positionId === positionId).flatMap((i) => entries.get(i.id)?.mesh ?? []).filter((m) => m.visible)
  }

  function outline(id: string | null) {
    outlined = id
    for (const [key, e] of entries) e.outline.visible = key === id && !e.img?.repeat
  }

  /** Clips the picked picture as the others are, for a picture of the design; call what it returns to undo it. */
  function clipAll(): () => void {
    const picked = [...entries.values()].map((e) => e.mesh.material.uniforms.picked).filter((u) => u.value)
    for (const u of picked) u.value = 0
    return () => picked.forEach((u) => (u.value = 1))
  }

  function dispose() {
    for (const [id, e] of entries) drop(id, e)
    square.dispose()
    plane.dispose()
    for (const m of standIn.children) ((m as Mesh).material as ShaderMaterial).dispose()
    outlineMaterial.dispose()
  }

  return { sync, place, meshOf, pickable, outline, clipAll, loaded, standIn, dispose }
}
