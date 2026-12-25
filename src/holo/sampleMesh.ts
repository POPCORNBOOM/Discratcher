/**
 * Binary display-mesh decoder (matches `disc_core::holo::model3d::mesh_to_display_bytes`)
 * plus a lightweight bundled sample mesh generator for browser mock mode.
 */

export const NO_MATERIAL = 0xffffffff

export interface DisplayMaterial {
  /** Linear RGBA base-colour multiplier. */
  color: [number, number, number, number]
  /** PNG bytes for the base-colour texture, if any. */
  texture: Uint8Array | null
}

export interface DisplayGroup {
  /** Index into `materials`, or `NO_MATERIAL` for the editor's plain clay material. */
  material: number
  start: number
  count: number
}

export interface DisplayMeshData {
  positions: Float32Array
  normals: Float32Array
  uvs: Float32Array
  indices: Uint32Array
  groups: DisplayGroup[]
  materials: DisplayMaterial[]
  triangles: number
}

/**
 * Decode binary payload from `holo_load_mesh`:
 * `[version:u32=2][vCount][iCount][groupCount][materialCount]`
 * `[positions:f32*3V][normals:f32*3V][uvs:f32*2V][indices:u32*I]`
 * `[groups:(material,start,count)*G]`
 * `[materials:(rgba:f32*4, pngLen:u32, png:u8*N)*M]`
 */
export function decodeDisplayMesh(raw: ArrayBuffer | Uint8Array): DisplayMeshData {
  // From the start of its buffer, so that the numbers in it can be read where they are.
  const bytes = raw instanceof Uint8Array ? raw.slice() : new Uint8Array(raw)
  if (bytes.byteLength < 20) {
    throw new Error('Display mesh buffer is truncated')
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  const version = view.getUint32(0, true)
  if (version !== 2) throw new Error(`Unsupported display mesh version ${version}`)
  const vCount = view.getUint32(4, true)
  const iCount = view.getUint32(8, true)
  const groupCount = view.getUint32(12, true)
  const materialCount = view.getUint32(16, true)
  let offset = 20
  const need = (n: number) => {
    if (offset + n > bytes.byteLength) throw new Error('Display mesh buffer is truncated')
  }
  need(vCount * 12 + vCount * 12 + vCount * 8)
  const positions = new Float32Array(bytes.buffer, offset, vCount * 3)
  offset += vCount * 12
  const normals = new Float32Array(bytes.buffer, offset, vCount * 3)
  offset += vCount * 12
  const uvs = new Float32Array(bytes.buffer, offset, vCount * 2)
  offset += vCount * 8
  need(iCount * 4)
  const indices = new Uint32Array(bytes.buffer, offset, iCount)
  offset += iCount * 4
  need(groupCount * 12)
  const groups: DisplayGroup[] = []
  for (let i = 0; i < groupCount; i++) {
    const material = view.getUint32(offset, true)
    const start = view.getUint32(offset + 4, true)
    const count = view.getUint32(offset + 8, true)
    groups.push({ material, start, count })
    offset += 12
  }
  need(materialCount * 20)
  const materials: DisplayMaterial[] = []
  for (let i = 0; i < materialCount; i++) {
    const color: [number, number, number, number] = [
      view.getFloat32(offset, true),
      view.getFloat32(offset + 4, true),
      view.getFloat32(offset + 8, true),
      view.getFloat32(offset + 12, true),
    ]
    const texLen = view.getUint32(offset + 16, true)
    offset += 20
    need(texLen)
    const texture = texLen ? bytes.slice(offset, offset + texLen) : null
    offset += texLen
    materials.push({ color, texture })
  }
  if (vCount === 0 || iCount === 0) throw new Error('Display mesh has no geometry')
  return { positions, normals, uvs, indices, groups, materials, triangles: Math.floor(iCount / 3) }
}

/** Pack normalized flat-shaded triangles into the exact binary format returned by `holo_load_mesh`. */
export function packDisplayMesh(rawVerts: [number, number, number][], faces: [number, number, number][]): ArrayBuffer {
  let minX = Infinity, minY = Infinity, minZ = Infinity
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity
  for (const [x, y, z] of rawVerts) {
    if (x < minX) minX = x; if (x > maxX) maxX = x
    if (y < minY) minY = y; if (y > maxY) maxY = y
    if (z < minZ) minZ = z; if (z > maxZ) maxZ = z
  }
  const cx = 0.5 * (minX + maxX)
  const cy = 0.5 * (minY + maxY)
  const cz = 0.5 * (minZ + maxZ)
  const extent = Math.max(maxX - minX, maxY - minY, maxZ - minZ, 1e-6)
  const norm = rawVerts.map(([x, y, z]): [number, number, number] => [
    (x - cx) / extent,
    (y - cy) / extent,
    (z - cz) / extent,
  ])

  const vCount = faces.length * 3
  const iCount = vCount
  const header = 20
  const posOff = header
  const nrmOff = posOff + vCount * 12
  const uvOff = nrmOff + vCount * 12
  const idxOff = uvOff + vCount * 8
  const grpOff = idxOff + iCount * 4
  const total = grpOff + 12
  const buf = new ArrayBuffer(total)
  const dv = new DataView(buf)
  dv.setUint32(0, 2, true)
  dv.setUint32(4, vCount, true)
  dv.setUint32(8, iCount, true)
  dv.setUint32(12, 1, true)
  dv.setUint32(16, 0, true)
  const pos = new Float32Array(buf, posOff, vCount * 3)
  const nrm = new Float32Array(buf, nrmOff, vCount * 3)
  const uv = new Float32Array(buf, uvOff, vCount * 2)
  const idx = new Uint32Array(buf, idxOff, iCount)

  let vi = 0
  for (const [a, b, c] of faces) {
    const p0 = norm[a], p1 = norm[b], p2 = norm[c]
    const ux = p1[0] - p0[0], uy = p1[1] - p0[1], uz = p1[2] - p0[2]
    const vx = p2[0] - p0[0], vy = p2[1] - p0[1], vz = p2[2] - p0[2]
    let nx = uy * vz - uz * vy
    let ny = uz * vx - ux * vz
    let nz = ux * vy - uy * vx
    const nl = Math.hypot(nx, ny, nz) || 1
    nx /= nl; ny /= nl; nz /= nl

    for (const p of [p0, p1, p2]) {
      pos[vi * 3] = p[0]
      pos[vi * 3 + 1] = p[1]
      pos[vi * 3 + 2] = p[2]
      nrm[vi * 3] = nx
      nrm[vi * 3 + 1] = ny
      nrm[vi * 3 + 2] = nz
      uv[vi * 2] = 0
      uv[vi * 2 + 1] = 0
      idx[vi] = vi
      vi++
    }
  }
  dv.setUint32(grpOff, NO_MATERIAL, true)
  dv.setUint32(grpOff + 4, 0, true)
  dv.setUint32(grpOff + 8, iCount, true)
  return buf
}

/** Bundled 3D five-pointed star matching `BUILTIN_STAR_OBJ` in Rust `model3d.rs`. */
export function buildSampleStarBuffer(): ArrayBuffer {
  const verts: [number, number, number][] = [
    [0.0, 1.0, -0.3],
    [-0.2586, 0.356, 0.05],
    [-0.9511, 0.309, -0.3],
    [-0.4185, -0.136, 0.05],
    [-0.5878, -0.809, -0.3],
    [0.0, -0.44, 0.05],
    [0.5878, -0.809, -0.3],
    [0.4185, -0.136, 0.05],
    [0.9511, 0.309, -0.3],
    [0.2586, 0.356, 0.05],
    [0.0, 0.0, 1.05],
    [0.0, 0.0, -0.45],
  ]
  const faces: [number, number, number][] = [
    [10, 0, 1], [10, 1, 2], [10, 2, 3], [10, 3, 4], [10, 4, 5],
    [10, 5, 6], [10, 6, 7], [10, 7, 8], [10, 8, 9], [10, 9, 0],
    [11, 1, 0], [11, 2, 1], [11, 3, 2], [11, 4, 3], [11, 5, 4],
    [11, 6, 5], [11, 7, 6], [11, 8, 7], [11, 9, 8], [11, 0, 9],
  ]
  return packDisplayMesh(verts, faces)
}

/** Faceted crystal / octahedron for secondary mock models so multiple objects are visually distinct. */
export function buildMockGemBuffer(): ArrayBuffer {
  const verts: [number, number, number][] = [
    [0, 1, 0],
    [0.75, 0, 0.45],
    [-0.75, 0, 0.45],
    [-0.75, 0, -0.45],
    [0.75, 0, -0.45],
    [0, -1, 0],
  ]
  const faces: [number, number, number][] = [
    [0, 2, 1], [0, 3, 2], [0, 4, 3], [0, 1, 4],
    [5, 1, 2], [5, 2, 3], [5, 3, 4], [5, 4, 1],
  ]
  return packDisplayMesh(verts, faces)
}
