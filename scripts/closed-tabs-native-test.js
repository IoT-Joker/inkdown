// Run with node scripts/closed-tabs-native-test.js against a built app or a local renderer dev server.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { spawnSync } = require('node:child_process')
const root = path.resolve(__dirname, '..')
const delay = ms => new Promise(resolve => setTimeout(resolve, ms))

async function check(directory) {
  const { app, session } = require('electron')
  app.on('browser-window-created', (_event, win) => {
    win.show = () => {}
    win.webContents.setBackgroundThrottling(false)
    win.webContents.on('console-message', (_event, level, message) => { if (level >= 3) console.error(message) })
    win.webContents.on('did-fail-load', (_e, code, message) => console.error(code, message))
  })
  app.whenReady().then(() => session.defaultSession.webRequest.onBeforeRequest(
    { urls: ['https://*/*', 'http://*/*'] }, (request, done) =>
      done({ cancel: new URL(request.url).origin !== process.env.ELECTRON_RENDERER_URL })
  ))
  const created = new Promise(resolve => app.once('browser-window-created', (_event, win) => resolve(win)))
  require(path.join(root, 'out/main/index.js'))
  const win = await created
  win.setSize(1500, 850)
  const evaluate = (fn, ...args) => win.webContents.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')')
  const wait = async (fn, label) => {
    for (let i = 0; i < 600; i++) {
      if (await evaluate(fn).catch(() => false)) return
      await delay(50)
    }
    throw Error('Timed out waiting for ' + label)
  }
  await wait(() => !!window.__inkdownApp && window.__inkdownCommands?.has('file:reopenClosed'), 'current renderer')
  const doc = path.join(directory, 'chapters.md')
  const other = path.join(directory, 'other.md')
  const third = path.join(directory, 'third.md')
  fs.writeFileSync(doc, Array.from({ length: 120 }, (_, i) => '## Chapter ' + i + '\n\nA line of text.\n\n').join(''))
  for (const file of [other, third]) fs.writeFileSync(file, '# Other\n')
  const open = p => evaluate(p => window.__inkdownApp.openPath(p), p)
  const command = id => evaluate(id => window.__inkdownCommands.execute(id), id)
  await evaluate(() => {
    window.closedTest = {
      app: window.__inkdownApp,
      scroller: document.querySelector('.editor-scroll'),
      source: document.querySelector('.source-editor'),
      sourceScroll: document.querySelector('.source-scroll'),
      key(target, key, modifiers) {
        target.dispatchEvent(new KeyboardEvent('keydown', { key, ...modifiers, bubbles: true, cancelable: true }))
      }
    }
    window.__inkdownApp.settings().autoSave = false
  })
  await open(other)
  await open(doc)
  await wait(() => closedTest.app.readingMode() && closedTest.scroller.scrollHeight > 2200, 'single-page reader')
  await evaluate(() => { closedTest.scroller.scrollTop = 1320 })
  await command('file:closeTab')
  await evaluate(() => closedTest.key(document.body, 'T', { ctrlKey: true, shiftKey: true }))
  await wait(() => closedTest.app.activeTab()?.title === 'chapters.md' && closedTest.scroller.scrollTop === 1320, 'default shortcut and vertical position')
  assert.equal(await evaluate(() => closedTest.app.readingMode()), true)
  console.log('PASS single-page reading position and default shortcut')

  await command('view:toggleColumns')
  await wait(() => document.querySelectorAll('.columns-snap').length > 4, 'two-page layout')
  const left = await evaluate(() => {
    const snap = document.querySelectorAll('.columns-snap')[3]
    closedTest.scroller.scrollLeft = parseFloat(snap.style.left) - 44
    return closedTest.scroller.scrollLeft
  })
  assert.ok(left > 0)
  await open(third)
  await command('view:toggleColumns')
  await evaluate(() => [...document.querySelectorAll('.tab')].find(el => el.title.endsWith('chapters.md')).querySelector('.tab-close').click())
  await wait(() => !closedTest.app.tabs().some(t => t.title === 'chapters.md'), 'background close')
  await evaluate(() => document.querySelector('.menu-label').click())
  const alignment = await evaluate(() => {
    const panel = document.querySelector('.menu-root.open > .menu-panel')
    const recent = panel.querySelector('.menu-sub-trigger')
    const regular = panel.querySelector(':scope > button.menu-item')
    const bounds = (row, selector) => row.querySelector(selector).getBoundingClientRect()
    return {
      label: bounds(recent, '.menu-item-label').left - bounds(regular, '.menu-item-label').left,
      arrow: bounds(recent, '.menu-item-accel').right - bounds(regular, '.menu-item-accel').right
    }
  })
  assert.ok(Math.abs(alignment.label) < 0.5 && Math.abs(alignment.arrow) < 0.5, JSON.stringify(alignment))
  console.log('PASS Recent Files label and arrow align with adjacent file commands')
  await evaluate(() => [...document.querySelectorAll('.menu-item')].find(el => el.textContent.includes('Ctrl+Shift+T')).click())
  await wait(() => closedTest.app.activeTab()?.title === 'chapters.md' && closedTest.scroller.scrollLeft > 0, 'file menu and two-page reader')
  assert.ok(Math.abs(await evaluate(() => closedTest.scroller.scrollLeft) - left) <= 2)
  console.log('PASS background close, file menu and logical page')

  await command('view:toggleColumns')
  await evaluate(() => closedTest.app.setReadingMode(false))
  await evaluate(() => window.__inkdownMuya.setCursorByOffset({ anchor: { line: 4, ch: 4 }, focus: { line: 4, ch: 4 } }))
  const caret = await evaluate(() => window.__inkdownMuya.getCursorOffset())
  assert.ok(caret?.anchor)
  await evaluate(() => { closedTest.scroller.scrollTop = 720 })
  await command('file:closeTab')
  await command('file:reopenClosed')
  assert.equal(await evaluate(() => closedTest.app.readingMode()), false)
  assert.deepEqual(await evaluate(() => window.__inkdownMuya.getCursorOffset()), caret)
  assert.equal(await evaluate(() => closedTest.scroller.scrollTop), 720)
  console.log('PASS editable document caret and viewport')

  for (const mode of ['split', 'source']) {
    await command('view:toggleSource')
    await wait(() => closedTest.source.offsetHeight > 1200, 'source height')
    assert.equal(await evaluate(() => closedTest.app.viewMode()), mode)
    await evaluate(() => {
      closedTest.source.focus()
      closedTest.source.setSelectionRange(310, 330, 'backward')
      closedTest.sourceScroll.scrollTop = 550
    })
    // Each tab owns its viewport and selection, even when switching several
    // times before Vue commits another frame.
    await evaluate(() => {
      const { app } = closedTest
      const doc = app.activeTab().id
      const other = app.tabs().find(t => t.title === 'other.md').id
      app.setActive(other)
      app.setActive(doc)
      app.setActive(other)
    })
    await wait(() => closedTest.source.value === '# Other\n', 'source switched to other')
    await evaluate(() => closedTest.app.setActive(closedTest.app.tabs().find(t => t.title === 'chapters.md').id))
    await wait(() => closedTest.sourceScroll.scrollTop === 550, mode + ' live scroll restoration')
    assert.deepEqual(await evaluate(() => [closedTest.source.selectionStart,
      closedTest.source.selectionEnd, closedTest.source.selectionDirection]), [310, 330, 'backward'])
    await command('file:closeTab')
    await command('view:toggleSource')
    await command('file:reopenClosed')
    assert.deepEqual(await evaluate(() => [closedTest.app.viewMode(), closedTest.source.selectionStart,
      closedTest.source.selectionEnd, closedTest.source.selectionDirection, closedTest.sourceScroll.scrollTop]),
      [mode, 310, 330, 'backward', 550])
    console.log('PASS ' + mode + ' selection and viewport')
  }

  const points = await evaluate(() => {
    const tabs = [...document.querySelectorAll('.tab')]
    const rect = title => tabs.find(el => el.title.endsWith(title)).getBoundingClientRect()
    const origin = rect('other.md'), target = rect('third.md')
    closedTest.before = closedTest.app.activeTab().id
    closedTest.source.focus()
    return { x: origin.left + 18, y: origin.top + origin.height / 2, end: target.right - 5 }
  })
  const debug = win.webContents.debugger
  debug.attach('1.3')
  try {
    await debug.sendCommand('Input.setInterceptDrags', { enabled: true })
    const data = new Promise(resolve => debug.on('message', (_event, method, payload) => {
      if (method === 'Input.dragIntercepted') resolve(payload.data)
    }))
    const mouse = (type, x, buttons) => debug.sendCommand('Input.dispatchMouseEvent',
      { type, x, y: points.y, button: 'left', buttons, clickCount: 1 })
    await mouse('mousePressed', points.x, 1)
    await mouse('mouseMoved', points.x + 12, 1)
    await mouse('mouseMoved', points.end, 1)
    const transfer = await Promise.race([data, delay(3000).then(() => { throw Error('Chromium did not start dragging') })])
    for (const type of ['dragEnter', 'dragOver', 'drop']) {
      await debug.sendCommand('Input.dispatchDragEvent', { type, x: points.end, y: points.y, data: transfer })
    }
    await mouse('mouseReleased', points.end, 0)
  } finally { debug.detach() }
  assert.equal(await evaluate(() => closedTest.app.activeTab().id === closedTest.before && document.activeElement === closedTest.source), true)
  assert.equal(await evaluate(() => {
    const titles = closedTest.app.tabs().map(t => t.title)
    return titles.indexOf('other.md') === titles.indexOf('third.md') + 1
  }), true)
  console.log('PASS background drag order and editor keyboard focus')
  await command('help:shortcuts')
  await evaluate(() => [...document.querySelectorAll('.sc-key')].find(el => el.textContent.trim() === 'Ctrl+Shift+T').click())
  await evaluate(() => closedTest.key(document.querySelector('.sc-dialog'), 't', { altKey: true }))
  assert.equal(await evaluate(() => [...document.querySelectorAll('.sc-key')].some(el => el.textContent.trim() === 'Alt+T')), true)
  await evaluate(() => document.querySelector('.sc-close').click())
  await command('file:closeTab')
  const handled = await evaluate(() => {
    const target = closedTest.source
    const dispatch = modifiers => !target.dispatchEvent(new KeyboardEvent('keydown', {
      key: 't', ...modifiers, bubbles: true, cancelable: true
    }))
    return [dispatch({ ctrlKey: true, shiftKey: true }), dispatch({ altKey: true })]
  })
  assert.deepEqual(handled, [false, true])
  await wait(() => closedTest.app.activeTab()?.title === 'chapters.md', 'custom shortcut from source editor')
  console.log('PASS shortcut recorder, old binding released and new binding dispatched')

  const large = path.join(directory, 'long.md')
  fs.writeFileSync(large, Array.from({ length: 2250 }, (_, i) => 'Paragraph ' + i + '.').join('\n\n'))
  await command('view:toggleSource') // source -> wysiwyg
  await open(large)
  await wait(() => window.__inkdownMuya.domNode.querySelector('.mu-container')?.childElementCount >= 2250, 'last batch before close')
  const tail = await evaluate(() => {
    closedTest.scroller.scrollTop = closedTest.scroller.scrollHeight - 1600
    closedTest.tail = closedTest.scroller.scrollTop
    return closedTest.tail
  })
  assert.ok(tail > 20000)
  await command('file:closeTab')
  await command('file:reopenClosed')
  await wait(() => window.__inkdownMuya.domNode.querySelector('.mu-container')?.childElementCount >= 2250, 'last batch after reopen')
  await wait(() => Math.abs(closedTest.scroller.scrollTop - closedTest.tail) <= 2, 'restored position near document end')
  console.log('PASS long document restores the final viewport after batched rendering')

  await evaluate(() => {
    const { app } = closedTest
    closedTest.longId = app.activeTab().id
    closedTest.longRoot = window.__inkdownMuya.domNode
    closedTest.altId = app.tabs().find(t => t.title === 'chapters.md').id
    app.setActive(closedTest.altId)
  })
  await wait(() => !closedTest.longRoot.checkVisibility(), 'parked document is hidden')
  assert.equal(await evaluate(() => {
    const root = closedTest.longRoot
    root.focus()
    return root.isConnected && !root.contains(document.activeElement) &&
      root.parentElement.offsetHeight === 0 && closedTest.scroller.scrollHeight < closedTest.tail
  }), true)
  // A hidden Chromium surface throttles rAF to 1 Hz even with timers enabled.
  win.setOpacity(0)
  win.showInactive()
  const times = await evaluate(async () => {
    const { app, longId, altId } = closedTest
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
    const durations = []
    for (let i = 0; i < 12; i++) {
      const start = performance.now()
      app.setActive(i % 2 ? altId : longId)
      await frame()
      await frame()
      durations.push(Math.round(performance.now() - start))
    }
    app.setActive(longId)
    app.setActive(altId)
    app.setActive(longId)
    return durations
  })
  await wait(() => Math.abs(closedTest.scroller.scrollTop - closedTest.tail) <= 2, 'rapid round trip')
  assert.equal(await evaluate(() => closedTest.longRoot === window.__inkdownMuya.domNode &&
    closedTest.longRoot.checkVisibility() && !closedTest.longRoot.isContentEditable &&
    document.querySelectorAll('.editor-session:not([aria-hidden])').length === 1), true)
  console.log('PASS warm switches reuse the live document and restore its own viewport (two frames, ms)', times)
  for (let i = 0; i < 3; i++) {
    const next = path.join(directory, 'eviction-' + i + '.md')
    fs.writeFileSync(next, '# Short ' + i + '\n')
    await open(next)
  }
  assert.equal(await evaluate(() => !closedTest.longRoot.isConnected &&
    document.querySelectorAll('.editor-session').length <= 3), true)
  await evaluate(() => closedTest.app.setActive(closedTest.longId))
  await wait(() => Math.abs(closedTest.scroller.scrollTop - closedTest.tail) <= 2, 'evicted tab restore')
  assert.equal(await evaluate(() => window.__inkdownMuya.domNode !== closedTest.longRoot &&
    window.__inkdownMuya.domNode.querySelector('.mu-container').childElementCount === 2250), true)
  console.log('PASS cold return after cache eviction restores the final viewport')

  // Identical text does not trigger a v-model change when the active tab changes.
  // The selection and any input immediately before switching still belong to the sender.
  await command('view:toggleSource')
  await command('view:toggleSource')
  const twin = path.join(directory, 'same.md')
  fs.copyFileSync(large, twin)
  await wait(() => closedTest.source.offsetHeight > 2000, 'first source document')
  await evaluate(() => {
    closedTest.source.setSelectionRange(40, 44, 'forward')
    closedTest.sourceScroll.scrollTop = 320
  })
  await open(twin)
  await wait(() => closedTest.source.offsetHeight > 2000, 'identical source documents')
  await evaluate(() => {
    const { app, source, sourceScroll, longId } = closedTest
    closedTest.twinId = app.activeTab().id
    source.setSelectionRange(94, 105, 'backward')
    sourceScroll.scrollTop = 860
    app.setActive(longId)
  })
  assert.deepEqual(await evaluate(() => [closedTest.source.selectionStart, closedTest.source.selectionEnd,
    closedTest.sourceScroll.scrollTop]), [40, 44, 320])
  await evaluate(() => {
    const { app, source, twinId } = closedTest
    source.value = 'last keystroke\n' + source.value
    source.dispatchEvent(new Event('input', { bubbles: true }))
    app.setActive(twinId)
  })
  await wait(() => closedTest.sourceScroll.scrollTop === 860, 'same-text tab restoration')
  assert.deepEqual(await evaluate(() => {
    const { app, source, longId } = closedTest
    const sender = app.tabs().find(t => t.id === longId)
    return [sender.content.startsWith('last keystroke'), app.activeTab().content === app.activeTab().savedContent,
      source.selectionStart, source.selectionEnd, source.selectionDirection]
  }), [true, true, 94, 105, 'backward'])
  console.log('PASS synchronous source input and identical document selections')

  fs.writeFileSync(path.join(directory, 'passed'), 'ok')
  app.exit(0)
}

if (process.versions.electron) {
  check(process.env.INKDOWN_CLOSED_DIR).catch(error => { console.error(error); require('electron').app.exit(1) })
} else {
  const directory = fs.mkdtempSync(path.join(process.env.INKDOWN_TEST_TMP || os.tmpdir(), 'closed-tabs-'))
  const env = { ...process.env, INKDOWN_CLOSED_DIR: directory, INKDOWN_NO_SESSION_RESTORE: '1', INKDOWN_NO_SESSION_PERSIST: '1' }
  delete env.ELECTRON_RUN_AS_NODE
  const result = spawnSync(require('electron'), [__filename, '--user-data-dir=' + path.join(directory, 'profile')], {
    cwd: root, env, windowsHide: true, stdio: 'inherit', timeout: 120000
  })
  if (result.error) throw result.error
  assert.equal(result.status, 0)
  assert.ok(fs.existsSync(path.join(directory, 'passed')))
}
