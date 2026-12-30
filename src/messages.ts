import { CANCELLED } from './api'
import { t } from './i18n'

// A message is a sentence to act on and, on a second line where there is one, the technical
// detail behind it (`words` in disc-core). Shown with UiMessage.

export const sentenceOf = (message: string) => message.split('\n', 1)[0]
/** What happened, without what to do about it, for where there is room for no more. */
export const headlineOf = (message: string) => sentenceOf(message).split(/。|\. /, 1)[0]
export const detailOf = (message: string) => message.split('\n').slice(1).join('\n')

/** `sentence` with `why` behind it: the detail of another message, or a tool's own words. */
export function because(sentence: string, why: unknown) {
  const text = String(why)
  return `${sentence}\n${detailOf(text) || text}`
}

/** What went wrong, in words: the app throws its own sentences, and anything else is a fault in it.
 *  Nothing for a job the user stopped. */
export const worded = (e: unknown) => (e === CANCELLED ? '' : e instanceof Error ? because(t('app.internal'), e) : String(e))
