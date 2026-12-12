// Shared by the real Electron reading suite. The renderer's HTML includes Prism
// tokens, a language control and line numbers; none belong on the clipboard.
module.exports = async function checkReadingCodeCopy({ win, run, check, readClipboard }) {
  const first = ['const html = "<em>&amp; 中文</em>"', '', '  console.log(html)'].join('\n')
  const second = '  keep the indent\nnext line'
  const markdown = ['---', 'title: Copy fixture', '---', '', 'Selected prose.', '',
    '```js', first, '```', '', '```text', second, '```', ''].join('\n').replace(/\r?\n/g, '\r\n')
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms))
  const evaluate = (fn, ...args) => win.webContents.executeJavaScript('(' + fn + ')(' + args.map(arg => JSON.stringify(arg)).join(',') + ')')
  async function until(fn) {
    for (let i = 0; i < 80; i++) { if (await fn()) return true; await pause(25) }
    return false
  }
  const isDual = () => run(() => document.querySelector('.editor-scroll').classList.contains('is-columns'))
  const keys = async (key, code, vk) => {
    const args = { key, code, windowsVirtualKeyCode: vk }
    await win.webContents.debugger.sendCommand('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...args })
    await win.webContents.debugger.sendCommand('Input.dispatchKeyEvent', { type: 'keyUp', ...args })
  }
  await run(() => { window.__inkdownApp.settings().autoSave = false; window.__inkdownApp.settings().codeBlockLineNumbers = true })
  // Build a real disk tab with the current settings so the line-number gutter is present.
  const fs = require('node:fs'), path = require('node:path')
  const file = path.join(process.env.INKDOWN_READING_OUTPUT, 'reading-code-copy.md')
  fs.writeFileSync(file, markdown)
  await evaluate(file => window.__inkdownApp.openPath(file), file)
  const ready = await until(() => run(() => window.__inkdownMuya.domNode.querySelectorAll('.mu-code-copy[role="button"]').length === 2))
  check('reading promotes exactly the two code blocks, including after a file switch', ready)
  if (!ready) return
  const snapshot = () => run(() => {
    const tab = window.__inkdownApp.activeTab(), editor = window.__inkdownMuya
    return { raw: tab.content, saved: tab.savedContent, model: editor.getMarkdown(), locked: !editor.domNode.isContentEditable }
  })
  const before = await snapshot()
  const fixtureBytes = Buffer.from(markdown)
  check('CRLF disk fixture opens as a clean LF reading tab before copying', before.raw === markdown.replace(/\r\n/g, '\n') && before.saved === before.raw && before.locked && fs.readFileSync(file).equals(fixtureBytes))
  const attached = win.webContents.debugger.isAttached()
  if (!attached) win.webContents.debugger.attach('1.3')
  try {
    for (const [dual, locale, label, feedback] of [[false, 'en', 'Copy code', 'Code copied'], [true, 'zh-CN', '复制代码', '代码已复制']]) {
      const mode = dual ? 'dual-page' : 'single-page'
      if (await isDual() !== dual) await run(() => window.__inkdownCommands.execute('view:toggleColumns'))
      check(mode + ' uses the requested layout', await until(async () => (await isDual()) === dual))
      await evaluate(language => window.__inkdownI18n.setAppLocale(language), locale)
      const appearance = await run(() => {
        const root = window.__inkdownMuya.domNode, b = root.querySelector('[data-reading-copy-title]')
        return { label: b.getAttribute('aria-label'), title: b.title, tabIndex: b.tabIndex, visible: getComputedStyle(b).display !== 'none',
          gutters: root.querySelectorAll('.mu-line-numbers-rows > span').length,
          extras: [...root.querySelectorAll('.mu-code-copy:not([data-reading-copy-title])')].every(el => getComputedStyle(el).display === 'none') }
      })
      check(mode + ' exposes a localized, focusable copy button only on code', appearance.title === label && appearance.label === label && appearance.visible && appearance.tabIndex === 0 && appearance.gutters >= 5 && appearance.extras, appearance)
      const point = await run(() => {
        const root = window.__inkdownMuya.domNode, b = root.querySelector('[data-reading-copy-title]')
        b.scrollIntoView({ block: 'center', inline: 'nearest' })
        const prose = root.querySelector('.mu-paragraph .mu-content'), range = document.createRange()
        range.selectNodeContents(prose)
        const sel = getSelection(); sel.removeAllRanges(); sel.addRange(range)
        const rect = b.getClientRects()[0], x = rect.x + rect.width/2, y = rect.y + rect.height/2
        return { x, y, hit: b.contains(document.elementFromPoint(x,y)), selection: sel.toString() }
      })
      check(mode + ' discovered button is hittable while prose remains selected', point.hit && point.selection === 'Selected prose.', point)
      for (const type of ['mousePressed', 'mouseReleased']) {
        await win.webContents.debugger.sendCommand('Input.dispatchMouseEvent', { type, x: point.x, y: point.y, button: 'left', clickCount: 1 })
      }
      const copied = await until(async () => readClipboard() === first && (await run(() => document.querySelector('.reading-copy-feedback').textContent)) === feedback)
      check(mode + ' mouse copies raw multiline code and announces success', copied)
      check(mode + ' mouse copy preserves the existing prose selection', await run(() => getSelection().toString()) === point.selection)
      await run(() => { const root = window.__inkdownMuya.domNode; getSelection().removeAllRanges(); root.focus() })
      // Advance through the actual tab order, including any other links in this theme.
      let reached = false
      for (let i = 0; i < 12 && !reached; i++) {
        await keys('Tab','Tab',9)
        reached = await run(() => document.activeElement === window.__inkdownMuya.domNode.querySelectorAll('[data-reading-copy-title]')[1])
      }
      check(mode + ' Tab reaches the second code block with a visible focus indicator', reached && await run(() => document.activeElement.matches(':focus-visible') && getComputedStyle(document.activeElement).outlineStyle !== 'none'))
      await keys(dual ? ' ' : 'Enter', dual ? 'Space' : 'Enter', dual ? 32 : 13)
      check(mode + ' keyboard copies only the focused block and keeps it focused',
        await until(() => readClipboard() === second) && await run(() => document.activeElement === window.__inkdownMuya.domNode.querySelectorAll('[data-reading-copy-title]')[1]))
      const after = await snapshot()
      const intact = { raw: after.raw === before.raw, saved: after.saved === before.saved,
        model: after.model === before.model, locked: after.locked, clean: after.raw === after.saved,
        diskBytes: fs.readFileSync(file).equals(fixtureBytes) }
      check(mode + ' copy leaves Markdown, saved state and read-only protection intact', Object.values(intact).every(Boolean), intact)
    }
    await run(() => window.__inkdownCommands.execute('view:toggleReading'))
    check('editing mode restores the original Muya copy control', await until(() => run(() => {
      const b = window.__inkdownMuya.domNode.querySelector('pre.mu-code-block .mu-code-copy')
      return b && !b.hasAttribute('data-reading-copy-title') && !b.hasAttribute('role') && !b.hasAttribute('tabindex') && !b.hasAttribute('aria-label')
    })))
  } finally {
    if (!attached) win.webContents.debugger.detach()
  }
}
