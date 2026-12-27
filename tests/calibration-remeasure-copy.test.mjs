import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'

for (const [locale, retryText, driveText, reportText] of [
  ['en', 'Measuring again', 'cache eviction', 'diagnostic report'],
  ['zh-CN', '重新测量', '逐出缓存', '诊断报告'],
]) {
  test(`${locale} directs repeated timing failures to diagnostics and another drive`, async () => {
    const messages = JSON.parse(await readFile(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), 'utf8'))
    const note = messages['cal.remeasureNote']
    assert.ok(note.includes(retryText), note)
    assert.ok(note.includes(driveText), note)
    assert.ok(note.includes(reportText), note)
  })
}

test('diagnostics retain the strategy and timing comparison fields', async () => {
  const source = await readFile(new URL('../src/diag.ts', import.meta.url), 'utf8')
  assert.match(source, /'strategy', 'timingcheck'/)
})
