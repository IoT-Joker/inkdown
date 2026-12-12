// Run with node scripts/tab-window-native-test.js after pnpm run build.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { spawnSync } = require('node:child_process')
const root = path.resolve(__dirname, '..')
const delay = ms => new Promise(resolve => setTimeout(resolve, ms))

async function check(directory) {
  const { app, session, screen } = require('electron')
  const wins = []
  app.on('browser-window-created', (_event, win) => {
    wins.push(win)
    win.show = () => { win.testShown = true }
    win.webContents.setBackgroundThrottling(false)
    win.webContents.on('console-message', (_e, level, message) => { if (level >= 3) console.error(message) })
  })
  app.whenReady().then(() => session.defaultSession.webRequest.onBeforeRequest(
    { urls: ['https://*/*', 'http://*/*'] }, (_request, done) => done({ cancel: true })
  ))
  require(path.join(root, 'out/main/index.js'))
  const evaluate = (index, fn, ...args) => wins[index].webContents.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')')
  async function wait(check, label) {
    for (let i = 0; i < 300; ++i) {
      if (await check()) return
      await delay(40)
    }
    throw Error('Timed out waiting for ' + label)
  }
  const run = (fn, ...args) => evaluate(0, fn, ...args)
  const cmd = id => run(id => window.__inkdownCommands.execute(id), id)
  const ready = i => wait(() => wins[i]?.testShown && evaluate(i, () => !!window.__inkdownApp?.activeTab()), 'window ' + i)
  await ready(0)
  const file = path.join(directory, 'first.md')
  const content = '中文 hello\n\nSecond paragraph.\n'
  fs.writeFileSync(file, content)
  await run(async file => {
    window.a = window.__inkdownApp
    a.settings().autoSave = false
    window.pick = sel => document.querySelector(sel)
    window.selectText = sel => {
      if (sel) document.activeElement.blur()
      const el = sel ? pick(sel) : window.__inkdownMuya.domNode
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
      let node
      while ((node = walker.nextNode())) {
        const offset = node.data.indexOf('中文 hello')
        if (offset < 0) continue
        window.getSelection().setBaseAndExtent(node, offset, node, offset + 8)
        if (!sel) node.parentElement.dispatchEvent(new MouseEvent('mouseup', { bubbles: true }))
        return
      }
      throw Error('missing text: ' + el.textContent.slice(0, 80))
    }
    window.moveMenu = async (selector = '.tab.active') => {
      pick(selector).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
      await new Promise(r => setTimeout(r, 20))
      const item = [...document.querySelectorAll('.tab-path-menu button')].find(b => /新窗口|New Window/.test(b.textContent))
      if (!item || item.disabled) throw Error('menu missing or disabled')
      item.click()
    }
    await a.openPath(file)
  }, file)
  await wait(() => run(() => a.readingMode() && !!window.__inkdownMuya?.domNode.textContent.includes('中文')), 'read mode')
  const selected = () => run(() => pick('.word-count strong')?.textContent.includes('3'))
  assert.equal(await run(() => !!pick('.orb-wrap') || a.settings().orbEnabled), false)
  await run(() => selectText())
  await wait(selected, 'read selection')
  await run(() => getSelection().removeAllRanges())
  await wait(() => run(() => !pick('.word-count strong')), 'collapsed read selection')
  await cmd('view:toggleColumns')
  await run(() => selectText())
  await wait(selected, 'double-page read selection')
  await cmd('view:toggleColumns')
  await cmd('app:preferences')
  await wait(() => run(() => !!pick('#pref-orbEnabled')), 'preference')
  await run(() => { pick('#pref-orbEnabled').click(); pick('.dialog-foot .primary').click() })
  await wait(() => run(() => a.settings().orbEnabled && !pick('.orb')), 'palette hidden in read mode')
  await cmd('view:toggleReading')
  await wait(() => run(() => !!pick('.orb')), 'edit mode orb')
  await run(() => { window.__inkdownMuya.domNode.focus(); selectText() })
  await wait(selected, 'edit selection')
  console.log('PASS read/edit selection, default palette off and read-only guard')
  await run(() => {
    pick('.orb').click()
    pick('[data-orb-id="text"]').dispatchEvent(new MouseEvent('click', { bubbles: true }))
  })
  await wait(() => run(() => !!pick('[data-orb-id="strong"]')), 'bold action')
  await run(() => pick('[data-orb-id="strong"]').dispatchEvent(new MouseEvent('click', { bubbles: true })))
  const markdown = () => run(() => { const m = window.__inkdownMuya; m.flush(); return m.getMarkdown() })
  assert.match(await markdown(), /\*\*中文 hello\*\*/)
  await cmd('edit:undo')
  await run(() => window.__inkdownOrb.insert('codeJs'))
  assert.ok((await markdown()).includes('```js'))
  await run(() => window.__inkdownOrb.insert('frontmatter'))
  const withHeader = await markdown()
  assert.ok(withHeader.startsWith('---\n') && withHeader.includes('Second paragraph.'))
  await run(() => window.__inkdownOrb.insert('frontmatter'))
  assert.equal(await markdown(), withHeader)
  await cmd('view:toggleSplit')
  await wait(() => run(() => !!pick('.split-preview-body')?.textContent.includes('中文 hello')), 'preview content')
  await run(() => selectText('.split-preview-body'))
  await wait(selected, 'split preview selection')
  await cmd('view:toggleSource')
  await run(() => {
    const el = pick('.source-editor')
    el.focus()
    el.value = '中文 hello\n\nunsaved'
    el.dispatchEvent(new Event('input', { bubbles: true }))
    el.setSelectionRange(0, 8, 'backward')
  })
  await wait(selected, 'source selection')
  assert.equal(await run(() => !!pick('.orb')), true)
  console.log('PASS edit palette formatting, source and preview selection')
  await run(() => moveMenu())
  await ready(1)
  await wait(() => run(() => !a.tabs().some(t => t.filePath)), 'source removal')
  assert.equal(await run(() => !!pick('.word-count strong')), false)
  const moved = await evaluate(1, () => {
    const t = window.__inkdownApp.activeTab()
    const el = document.querySelector('.source-editor')
    return [t.filePath, t.content, t.savedContent, el.selectionStart, el.selectionEnd, el.selectionDirection,
      !!document.querySelector('.orb'), window.__inkdownApp.tabs().length]
  })
  assert.deepEqual(moved, [file, '中文 hello\n\nunsaved', content, 0, 8, 'backward', true, 1])
  assert.equal(fs.readFileSync(file, 'utf8'), content)
  assert.ok(wins[1].getTitle().includes('first.md') && !wins[0].getTitle().includes('first.md'))
  await evaluate(1, () => document.querySelector('.orb').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })))
  await wait(() => run(() => !a.settings().orbEnabled && !pick('.orb')), 'palette disabled in original')
  assert.equal(await evaluate(1, () => JSON.parse(localStorage.getItem('inkdown-settings')).orbEnabled), false)
  console.log('PASS right click move, unsaved content, selection and window titles, palette sync')
  await run(async () => {
    const el = pick('.source-editor')
    el.value = 'draft #1'
    el.dispatchEvent(new Event('input', { bubbles: true }))
    await moveMenu()
  })
  await wait(() => wins.length >= 3, 'pending window')
  await run(() => {
    const el = pick('.source-editor')
    el.value = 'draft #2'
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })
  await wait(() => wins[2].isDestroyed(), 'stale destination discarded')
  assert.equal(await run(() => a.activeTab().content), 'draft #2')
  console.log('PASS changing a pending draft keeps the original and cancels the hidden copy')
  const bounds = wins[0].getBounds()
  screen.getCursorScreenPoint = () => ({ x: bounds.x + 8, y: bounds.y + 8 })
  const drag = () => run(() => {
    const tab = pick('.tab.active'), dataTransfer = new DataTransfer()
    for (const type of ['dragstart', 'dragend']) tab.dispatchEvent(new DragEvent(type, { dataTransfer, bubbles: true }))
  })
  await drag()
  await wait(() => run(() => !pick('.tab[aria-busy="true"]')), 'inside drag')
  assert.equal(wins.length, 3)
  screen.getCursorScreenPoint = () => ({ x: bounds.x - 25, y: bounds.y + 8 })
  await drag()
  await ready(3)
  await wait(() => run(() => a.activeTab()?.content === ''), 'empty source')
  assert.equal(await evaluate(3, () => window.__inkdownApp.activeTab().content), 'draft #2')
  assert.equal(await evaluate(3, () => !!document.querySelector('.orb')), false)
  console.log('PASS simulated inside/outside drag, untitled draft and persisted palette switch')
  await evaluate(3, () => { window.__inkdownApp.activeTab().savedContent = 'draft #2'; void window.inkdown.quit() }).catch(() => {})
  await wait(() => wins[3].isDestroyed(), 'child close')
  assert.equal(wins[1].isDestroyed() || wins[0].isDestroyed(), false)
  console.log('PASS close only the requested editor')
  const reading = path.join(directory, 'reading.md')
  fs.writeFileSync(reading, ('## Heading\n\n中文 hello\n\n').repeat(80))
  await cmd('view:toggleSource')
  await run(file => a.openPath(file), reading)
  await wait(() => run(() => a.readingMode() && window.__inkdownMuya?.domNode.textContent.includes('Heading')), 'reading tab')
  await run(() => { pick('.editor-scroll').scrollTop = 850 })
  await delay(120)
  await run(() => moveMenu())
  await ready(4)
  await wait(() => evaluate(4, () => document.querySelector('.editor-scroll').scrollTop === 850), 'reading scroll')
  assert.deepEqual(await evaluate(4, () => [
    window.__inkdownApp.readingMode(), window.__inkdownMuya.domNode.isContentEditable,
    window.__inkdownApp.activeTab().title
  ]), [true, false, 'reading.md'])
  console.log('PASS reading mode and scroll restoration')
  const initial = await run(() => a.activeTab().id)
  await run(() => moveMenu())
  await wait(() => wins.length >= 6, 'opening window')
  wins[5].destroy()
  await wait(() => run(() => !pick('.tab[aria-busy="true"]')), 'interrupted move')
  assert.equal(await run(() => a.activeTab().id), initial)
  console.log('PASS closing the loading window keeps the original tab')
  fs.writeFileSync(path.join(directory, 'passed'), 'ok')
  app.exit(0)
}
if (process.versions.electron) {
  check(process.env.INKDOWN_TAB_TEST).catch(error => { console.error(error); require('electron').app.exit(1) })
} else {
  const directory = fs.mkdtempSync(path.join(process.env.INKDOWN_TEST_TMP || os.tmpdir(), 'tab-window-'))
  const env = { ...process.env, INKDOWN_TAB_TEST: directory, INKDOWN_NO_SESSION_RESTORE: '1', INKDOWN_NO_SESSION_PERSIST: '1' }
  delete env.ELECTRON_RUN_AS_NODE
  const result = spawnSync(require('electron'), [__filename, '--user-data-dir=' + path.join(directory, 'profile')], {
    cwd: root, env, windowsHide: true, stdio: 'inherit', timeout: 100000
  })
  if (result.error) throw result.error
  assert.equal(result.status, 0)
  assert.ok(fs.existsSync(path.join(directory, 'passed')))
}
