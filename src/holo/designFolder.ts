// The name and folder a design is saved under.
import { t } from '../i18n'

const INVALID_DESIGN_NAME_RE = /[\/\\:*?"<>|]/
const MAX_DESIGN_NAME_LEN = 100

/** What is at a path a design would be saved to (`design_folder_state`). */
export type DesignFolderState = 'missing' | 'empty' | 'design' | 'other'

/** Why `name` (trimmed) cannot name a design folder, or ''. */
export function designNameError(name: string): string {
  if (!name) return t('holo.nameEmpty')
  if (name === '.' || name === '..') return t('holo.nameReserved')
  if (INVALID_DESIGN_NAME_RE.test(name)) return t('holo.nameInvalidChars')
  if (name.length > MAX_DESIGN_NAME_LEN) return t('holo.nameTooLong')
  return ''
}

export function joinFolderPath(parent: string, name: string): string {
  const p = parent.trim()
  if (!p) return name
  const sep = p.includes('\\') && !p.includes('/') ? '\\' : '/'
  if (p === '/' || p === '\\') return `${p}${name}`
  return `${p.replace(/[\\/]+$/, '')}${sep}${name}`
}
