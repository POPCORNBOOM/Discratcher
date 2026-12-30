// Which failures offer 反馈问题. The default is yes: only what the user can put right is held
// back, so a sentence missing here costs a spare button, never a lost report. The help menu can
// always open the form.
import { t } from './i18n'
import { sentenceOf } from './messages'

/** The sentences about something the user can put right. Not here: a burn or a drive that fails
 *  with nothing wrong on the user's side, and 0402, a disc the app found burnable and Windows did not. */
const USERS_OWN = [
  // The drive and the disc.
  'drive.none', 'drive.lost', 'drive.busy', 'drive.busyLong', 'drive.probing', 'drive.probingLong', 'drive.noDisc', 'drive.unsupported', 'drive.written',
  'drive.noSize', 'drive.several', 'drive.noLetter', 'drive.inUse', 'drive.noAccess', 'drive.noAccessLinux', 'drive.notReady', 'drive.notEjected',
  'disc.refused', 'disc.protected', 'disc.upsideDown', 'disc.unreadable', 'disc.faulty', 'disc.replaced', 'disc.putBack', 'disc.alreadyBlank', 'disc.noErase', 'disc.linuxCd',
  'burn.powerCal', 'burn.powerCalLater', 'burn.writeError', 'burn.badSpeed', 'burn.noTool', 'process.familyMismatch',
  'cal.checking', 'cal.notCalDisc', 'cal.unreadable', 'cal.dirty', 'cal.noCav',
  // Files, folders and names.
  'file.missing', 'file.unreadable', 'file.unwritable', 'file.badImage', 'file.diskFull', 'file.noRoom',
  'data.fileTooBig', 'data.tooMuch', 'data.tooManyFolders', 'data.clash', 'data.changed', 'video.tooBig', 'video.unreadable', 'video.spin', 'depth.gone',
  'holo.nameEmpty', 'holo.nameInvalidChars', 'holo.nameReserved', 'holo.nameTooLong', 'holo.folderOccupied', 'holo.templateNameTaken', 'holo.templateGone', 'wizard.saveFailed',
  // What a design or a calibration file holds.
  'design.none', 'design.newer', 'model.broken', 'model.tooBig', 'holo.previewEmpty', 'holo.spinNoModels', 'holo.framesTooMany', 'holo.sizeMismatch', 'holo.submitName', 'holo.submitTooBig',
  'import.unknownFile', 'import.incomplete', 'import.impossible', 'import.outside', 'import.notNumber', 'import.badCorrection', 'models.dvdOnly', 'models.gone',
  // The network, and what comes over it.
  'models.offline', 'wizard.communityFailed', 'wizard.badDownload', 'depth.missing', 'depth.offline', 'depth.badFile', 'update.failed',
  'settings.localeInvalid', 'settings.mcpPortRange',
]

/** Whether `sentence` is the text under `key`, whatever its blanks were filled with. */
function says(sentence: string, key: string) {
  const parts = t(key).split(/\{\w+\}/).map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'))
  return new RegExp(`^${parts.join('.*')}$`).test(sentence)
}

export const reportable = (message: string) => !USERS_OWN.some((key) => says(sentenceOf(message), key))
