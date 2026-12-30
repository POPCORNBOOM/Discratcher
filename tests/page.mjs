// The app's own modules, loaded without a browser.
import { createServer } from 'vite'

// What the stores touch of a page.
const kept = {}
globalThis.localStorage = { getItem: (k) => kept[k] ?? null, setItem: (k, v) => (kept[k] = v), removeItem: (k) => delete kept[k] }
globalThis.window = globalThis
globalThis.addEventListener ??= () => {}
globalThis.matchMedia = () => ({ matches: false, addEventListener() {} })
globalThis.document = {
  documentElement: { style: { setProperty() {} }, setAttribute() {}, dataset: {}, classList: { toggle() {} } },
  addEventListener() {}, querySelector: () => null, createElement: () => ({ style: {}, getContext: () => null }),
}

export const serve = () => createServer({ server: { middlewareMode: true, hmr: false, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } })
