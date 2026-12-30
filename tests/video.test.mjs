// The sound of a video is passed over: only its pictures are used. Run by `pnpm test`.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { serve } from './page.mjs'

let vite, dropSound
before(async () => {
  vite = await serve()
  ;({ dropSound } = await vite.ssrLoadModule('/src/holo/video.ts'))
})
after(() => vite.close())

const box = (kind, ...inside) => {
  const body = Buffer.concat(inside)
  const head = Buffer.alloc(8)
  head.writeUInt32BE(8 + body.length)
  head.write(kind, 4, 'latin1')
  return Buffer.concat([head, body])
}
const longBox = (kind, body) => {
  const head = Buffer.alloc(16)
  head.writeUInt32BE(1)
  head.write(kind, 4, 'latin1')
  head.writeBigUInt64BE(BigInt(16 + body.length), 8)
  return Buffer.concat([head, body])
}
const track = (kind, as = 'trak') => box(as, box('tkhd', Buffer.alloc(84)), box('mdia', box('mdhd', Buffer.alloc(24)), box('hdlr', Buffer.alloc(8), Buffer.from(kind), Buffer.alloc(13))))
const dropped = (file) => {
  const own = new Uint8Array(file).buffer
  dropSound(own)
  return Buffer.from(own)
}

test('sound tracks are passed over and nothing else changes', () => {
  const film = (sound) => Buffer.concat([box('ftyp', Buffer.from('qt  ')), longBox('mdat', Buffer.from('trak soun')), box('moov', box('mvhd', Buffer.alloc(100)), track('vide'), track('soun', sound))])
  assert.deepEqual(dropped(film('trak')), film('free'))
})

test('files that are not MP4, or are cut short, are left as they are', () => {
  const cut = box('moov', track('soun')).subarray(0, 60)
  for (const file of [Buffer.alloc(0), Buffer.from('1a45dfa3', 'hex'), Buffer.from('1a45dfa3a34286810142f7810142f281', 'hex'), cut]) assert.deepEqual(dropped(file), Buffer.from(file))
})
