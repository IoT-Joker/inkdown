// Isolated native component test. Run with node scripts/file-diff-dialog-test.js.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { spawnSync } = require('node:child_process')

function mountFixture(createApp, h, reactive, component) {
  const state = reactive({ visible: false, filePath: '草稿.md', currentText: '', diskText: '', stale: false, refreshing: false })
  window.fixture = { state, requests: 0, escapedKeys: 0 }
  window.addEventListener('keydown', () => window.fixture.escapedKeys++)
  createApp({
    setup: () => () => h('main', [
      h('button', { id: 'open', onClick: () => { state.visible = true } }, 'Open'),
      state.visible && h(component, {
        filePath: state.filePath, currentText: state.currentText, diskText: state.diskText,
        stale: state.stale, refreshing: state.refreshing,
        onClose: () => { state.visible = false },
        onRefresh: () => { window.fixture.requests++; state.refreshing = true }
      })
    ])
  }).mount('#app')
}

async function buildFixture(directory) {
  const root = path.resolve(__dirname, '..')
  const entry = path.join(directory, 'entry.mjs')
  const local = name => JSON.stringify(path.join(root, name).replaceAll('\\', '/'))
  const source = [
    'import { createApp, h, reactive } from ' + local('node_modules/vue/dist/vue.runtime.esm-bundler.js'),
    'import component from ' + local('src/renderer/src/components/FileDiffDialog.vue'),
    'import ' + local('src/renderer/src/assets/styles/themes.css'),
    '(' + mountFixture.toString() + ')(createApp, h, reactive, component)'
  ].join('\n')
  fs.writeFileSync(entry, source)
  const { build } = await import('vite')
  await build({
    root, configFile: false, logLevel: 'error',
    define: { 'process.env.NODE_ENV': '"production"' },
    plugins: [require('@vitejs/plugin-vue')()],
    build: { outDir: directory, emptyOutDir: false, minify: false,
      lib: { entry, formats: ['iife'], name: 'DiffFixture', fileName: () => 'fixture.js', cssFileName: 'fixture' } }
  })
  fs.writeFileSync(path.join(directory, 'index.html'), '<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="fixture.css"><body class="theme-light"><div id="app"></div><script src="fixture.js"></script>')
}

async function checkWindow(directory) {
  const { app, BrowserWindow } = require('electron')
  await app.whenReady()
  const win = new BrowserWindow({ show: false, webPreferences: { backgroundThrottling: false } })
  win.webContents.on('console-message', (_event, level, message) => {
    if (level >= 3) console.error(message)
  })
  await win.loadFile(path.join(directory, 'index.html'))
  const wc = win.webContents
  const run = (fn, ...args) => wc.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')')
  const wait = async (fn, description) => {
    for (let i = 0; i < 200; i++) {
      if (await wc.executeJavaScript('Boolean((' + fn.toString() + ')())')) return
      await new Promise(resolve => setTimeout(resolve, 10))
    }
    throw Error(description)
  }
  const key = async (key, code, modifiers = 0) => {
    for (const type of ['rawKeyDown', 'keyUp']) {
      await wc.debugger.sendCommand('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, modifiers })
    }
  }
  const mutate = props => run(props => { Object.assign(window.fixture.state, props) }, props)
  const click = selector => run(s => document.querySelector(s).click(), selector)
  const rows = () => run(() => document.querySelectorAll('.file-diff-row').length)
  const body = () => run(() => document.querySelector('dialog').textContent)
  wc.debugger.attach('1.3')
  const head = '共同\n'.repeat(20)
  await mutate({ currentText: head + '原文', diskText: head + '新版\r\n' })
  await run(() => { const open = document.querySelector('#open'); open.focus(); open.click() })
  await wait(() => document.querySelector('dialog:modal .file-diff-fold'), 'dialog or context missing')
  assert.equal(await run(() => document.activeElement.className), 'file-diff-close')
  assert.equal(await rows(), 6)
  assert.deepEqual(await run(() => Array.from(document.querySelectorAll('.diff-legend span'), el => el.textContent.trim())), ['− 当前编辑内容', '+ 磁盘版本'])
  const sides = await run(() => ['remove', 'add'].map(kind => Array.from(document.querySelector('[data-kind="' + kind + '"]').cells, td => td.textContent)))
  assert.deepEqual(sides.map(side => side.slice(0, 2)), [['21', ''], ['', '21']])
  assert.match(sides[0][2], /−原文.*无换行/)
  assert.match(sides[1][2], /\+新版.*有换行/)
  await click('.file-diff-fold')
  assert.equal(await rows(), 23)
  await click('.file-diff-fold')
  assert.equal(await rows(), 6)
  console.log('PASS Chinese rows, EOF markers and context folding')

  await key('Tab', 9, 8)
  assert.equal(await run(() => document.activeElement.className), 'file-diff-fold')
  await key('Tab', 9)
  assert.equal(await run(() => document.activeElement.className), 'file-diff-close')
  assert.equal(await run(() => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'c', ctrlKey: true, bubbles: true, cancelable: true }))), true)
  await key('Escape', 27)
  await wait(() => !document.querySelector('dialog'), 'Escape did not close')
  assert.equal(await run(() => document.activeElement.id), 'open')
  assert.equal(await run(() => window.fixture.escapedKeys), 0)
  console.log('PASS native Tab, Shift+Tab, Escape, restored focus and copy key propagation')

  await click('#open')
  await mutate({ stale: true })
  assert.equal(await run(() => window.fixture.requests), 0)
  assert.match(await body(), /磁盘已有新版本/)
  assert.match(await body(), /原文/)
  await click('.file-diff-refresh')
  assert.equal(await run(() => document.querySelector('.file-diff-refresh').disabled), true)
  await click('.file-diff-refresh')
  assert.equal(await run(() => window.fixture.requests), 1)
  await mutate({ stale: false, refreshing: false, diskText: head + '原文' })
  assert.match(await body(), /逐行内容相同/)
  assert.equal(await run(() => !!document.querySelector('.file-diff-refresh')), false)
  console.log('PASS stale snapshot, explicit refresh and disabled pending action')

  await mutate({ currentText: '', diskText: '新\n'.repeat(25_000) })
  await wait(() => document.querySelector('.file-diff-next'), 'large diff did not render')
  assert.equal(await rows(), 120)
  await click('.file-diff-next')
  assert.equal(await rows(), 120)
  assert.equal(await run(() => document.querySelector('tbody tr').cells[1].textContent), '121')
  await mutate({ currentText: 'a'.repeat(1023) + '🍵a', diskText: 'b\n' })
  await wait(() => document.querySelector('[data-kind="remove"] code')?.textContent.length === 1023, 'clipped line missing')
  assert.match(await body(), /仅显示开头/)
  const light = await run(() => getComputedStyle(document.querySelector('.removed')).color)
  await run(() => { document.body.className = 'theme-dark'; return window.__inkdownI18n.setAppLocale('en') })
  assert.notEqual(await run(() => getComputedStyle(document.querySelector('.removed')).color), light)
  assert.deepEqual(await run(() => Array.from(document.querySelectorAll('.diff-legend span'), el => el.textContent.trim())), ['− Current editor text', '+ On disk'])
  assert.match(await body(), /line preview truncated to at most 1024 UTF-16/)
  await mutate({ currentText: 'a\n'.repeat(800), diskText: 'b\n'.repeat(850) })
  await wait(() => document.querySelector('[data-kind="gap"]'), 'unresolved region missing')
  assert.match(await body(), /Editor lines 1–800 and disk lines 1–850/)
  assert.match(await body(), /256 edit steps and 1,000,000 line matches/)
  await mutate({ currentText: '\n'.repeat(100_001), diskText: '' })
  await wait(() => document.querySelector('.file-diff-status')?.textContent.includes('exceeds'), 'limit message missing')
  assert.equal(await rows(), 0)
  assert.match(await body(), /100,000 lines or 4,194,304 UTF-16/)
  console.log('PASS bounded DOM, pagination, long lines, dark theme, English, complexity and size limits')
  wc.debugger.detach()
}

async function main() {
  if (process.versions.electron) {
    const { app } = require('electron')
    try {
      await checkWindow(process.env.INKDOWN_DIFF_FIXTURE)
      app.exit(0)
    } catch (error) { console.error(error); app.exit(1) }
    return
  }
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-file-diff-'))
  try {
    await buildFixture(directory)
    const runner = path.join(directory, 'runner.cjs')
    fs.copyFileSync(__filename, runner)
    const env = { ...process.env, INKDOWN_DIFF_FIXTURE: directory }
    delete env.ELECTRON_RUN_AS_NODE
    const child = spawnSync(require('electron'), [runner, '--user-data-dir=' + path.join(directory, 'profile')], {
      env, stdio: 'inherit', timeout: 60_000, windowsHide: true
    })
    if (child.error) throw child.error
    assert.equal(child.status, 0, 'Native dialog checks failed')
  } finally {
    fs.rmSync(directory, { recursive: true, force: true, maxRetries: 4 })
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })

