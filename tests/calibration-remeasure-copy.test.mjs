import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'

for (const [locale, retryText, driveText, reportText] of [
  ['en', 'If this happens again', 'another drive', 'diagnostic report'],
  ['zh-CN', '若再次失败', '更换光驱', '诊断报告'],
]) {
  test(`${locale} directs repeated timing failures to diagnostics and another drive`, async () => {
    const messages = JSON.parse(await readFile(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), 'utf8'))
    const note = messages['cal.remeasureNote']
    assert.ok(note.includes(retryText), note)
    assert.ok(note.includes(driveText), note)
    assert.ok(note.includes(reportText), note)
  })
}
