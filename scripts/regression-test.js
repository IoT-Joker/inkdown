const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const os = require('node:os')
const vm = require('node:vm')
const { test } = require('node:test')
const ts = require('typescript')

const root = path.resolve(__dirname, '..')

test('Word export layout probe remains valid JavaScript after template escaping', () => {
  const source = fs.readFileSync(path.join(root, 'src/main/exportVisualDocx.ts'), 'utf8')
  const raw = source.match(/executeJavaScript\(`([\s\S]*?)`\)/)[1]
  const script = vm.runInNewContext('`' + raw + '`')
  assert.doesNotThrow(() => new vm.Script(script))
})


test('launcher refuses incomplete builds instead of opening a blank window', () => {
  for (const missing of ['out/main/index.js', 'out/preload/index.js', 'out/renderer/index.html']) {
    const messages = []
    let spawned = false
    const context = {
      __dirname: path.join(root, 'scripts'),
      require: (name) => ({
        child_process: { spawn() { spawned = true } }, path,
        fs: { existsSync: (file) => file !== path.join(root, missing) }
      })[name],
      console: { error: (...args) => messages.push(args.join(' ')), log() {} },
      process: { env: {}, argv: [], exit(code) { throw new Error('exit:' + code) } }
    }
    assert.throws(() => vm.runInNewContext(fs.readFileSync(path.join(root, 'scripts/start.js'), 'utf8'), context), /exit:1/)
    assert.equal(spawned, false)
    assert.ok(messages.some((message) => message.includes(missing)))
  }
})

test('PlantUML waits for image load and reports network failures', async () => {
  let img
  const Diagram = load('packages/muya/src/utils/diagram/plantuml/index.ts', {
    'plantuml-encoder': { default: { encode: () => 'encoded' } }
  }, { URL, setTimeout, clearTimeout, document: { createElement: () => (img = {}) } }).default
  const target = { tagName: 'DIV', replaceChildren() {} }
  const diagram = Diagram.parse('diagram', 'https://example.test/plantuml/')
  let finished = false
  const pending = Promise.resolve(diagram.insertImgElement(target)).then(() => { finished = true })
  await Promise.resolve()
  assert.equal(finished, false, 'must not treat an unloaded image as a rendered diagram')
  assert.equal(img.src, 'https://example.test/plantuml/svg/encoded')
  img.onload()
  await pending
  const failed = diagram.insertImgElement(target)
  img.onerror()
  await assert.rejects(failed, /PlantUML.*(network|server)/i)
})

test('renderer CSP permits remote diagram images but not remote scripts', () => {
  const html = fs.readFileSync(path.join(root, 'src/renderer/index.html'), 'utf8')
  assert.match(html, /img-src[^;]*https:/)
  assert.match(html, /script-src 'self';/)
})
function load(file, deps = {}, globals = {}) {
  const code = ts.transpileModule(fs.readFileSync(path.join(root, file), 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const exports = {}
  vm.runInNewContext('(function(require,exports){' + code + '\n})', globals)((name) => {
    if (Object.hasOwn(deps, name)) return deps[name]
    if (name.startsWith('node:')) return require(name)
    throw new Error('Unexpected dependency: ' + name)
  }, exports)
  return exports
}

function fileHarness(bridge = {}) {
  const tab = { id: 'test', filePath: 'E:/docs/a.md', title: 'a.md', content: 'A', savedContent: 'original' }
  const state = { tabs: [tab], activeId: tab.id, deferredSessionFiles: [] }
  const storage = new Map()
  const recent = load('src/renderer/src/store/index.ts', {
    vue: { reactive: value => value, ref: value => ({ value }) },
    '../../../shared/i18n': { translate: (_locale, key) => key }, '../composables/useI18n': { currentLocale: { value: 'en' } }
  }, { localStorage: { getItem: key => storage.get(key), setItem: (key, value) => storage.set(key, value) } })
  const store = { ...recent, state, settings: { lineEnding: 'lf' }, getActiveTab: () => tab,
    isDirty: (t) => t.content !== t.savedContent }
  const api = { watch: async () => true, unwatch: async () => true, ...bridge }
  const renderer = { inkdown: api }
  const files = load('src/renderer/src/composables/useFile.ts', {
    vue: require('vue'),
    '../store': store, '../../../shared/i18n': { translate: (_l, key) => key },
    './useI18n': { currentLocale: { value: 'en' } }
  }, { window: renderer }).useFile()
  return { tab, state, files, store, api, renderer }
}

function componentFunction(file, name) {
  const script = fs.readFileSync(path.join(root, file), 'utf8').match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const ast = ts.createSourceFile(file, script, ts.ScriptTarget.Latest, true)
  return ast.statements.find((node) => ts.isFunctionDeclaration(node) && node.name?.text === name).getText(ast)
}

function ipcHarness(clipboard = {}) {
  const handlers = new Map()
  const ipc = load('src/main/ipc.ts', {
    '../shared/localLink': load('src/shared/localLink.ts'),
    '../shared/tableClipboard': load('src/shared/tableClipboard.ts'),
    './recoveryIpc': { registerRecoveryIpc() {} },
    electron: { app: {}, dialog: {}, shell: {}, clipboard, BrowserWindow: {}, ipcMain: { handle: (key, fn) => handlers.set(key, fn) } },
    './window': {}, './menu': {}, './locale': { getLocale: () => 'en' },
    '../shared/i18n': { translate: (_locale, key) => key }, './fileAssociation': {},
    './updater': {}, './exportDocx': {}, './exportPreviewIpc': { registerExportPreviewIpc() {} }, './folderSearch': {}, './exportWindow': {}, './exportVisualDocx': {}
  }, { Buffer, console, process, setTimeout, clearTimeout })
  ipc.registerIpc()
  return handlers
}

test('clipboard write reports whether the requested text reached the clipboard', () => {
  let stored = 'before'
  const copy = ipcHarness({ writeText(value) { stored = value }, readText() { return stored } }).get('clipboard:writeText')
  assert.equal(copy(null, '  example\n中文'), true)
  const denied = ipcHarness({ writeText() {}, readText() { return '' } }).get('clipboard:writeText')
  assert.equal(denied(null, 'unchanged content'), false)
})

test('source and split commands do not touch the hidden Muya document', async () => {
  for (const mode of ['source', 'split']) {
    const calls = []
    const context = {
      isSource: { value: mode === 'source' }, isSplit: { value: mode === 'split' },
      muya: new Proxy({}, { get: (_target, method) => () => { throw new Error('Hidden editor called: ' + method) } }),
      runSourceCommand: async (id) => calls.push(id),
      registerCommands: (map) => { context.commands = map },
      focusForEditing() { assert.fail('Source editing commands must not focus Muya') },
      insertImage() {}, exportHtml() {}, exportPdf() {}, exportDocxFile() {}
    }
    vm.runInNewContext(ts.transpileModule(componentFunction('src/renderer/src/components/EditorHost.vue', 'registerEditorCommands') + '\nregisterEditorCommands();', { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText, context)
    await context.commands['edit:undo']()
    await context.commands['paragraph:h1']()
    await context.commands['format:strong']()
    assert.deepEqual(calls, ['edit:undo', 'paragraph:h1', 'format:strong'])
  }
})

test('recent history records successful Save As and first save and survives reload', async () => {
  const h = fileHarness({ saveAsDialog: async () => 'E:/docs/copy.md', writeFile: async () => ({ mtimeMs: 2 }) })
  h.store.pushRecent('E:/docs/a.md')
  assert.equal(await h.files.saveTab(h.tab, true), true)
  h.store.pushRecent('e:\\docs\\COPY.md')
  assert.deepEqual([...h.store.recentFiles.value], ['e:\\docs\\COPY.md', 'E:/docs/a.md'])
  h.store.recentFiles.value = []
  h.store.loadRecent()
  assert.deepEqual([...h.store.recentFiles.value], ['e:\\docs\\COPY.md', 'E:/docs/a.md'])
  h.tab.filePath = null
  h.api.saveAsDialog = async () => 'E:/docs/first.md'
  assert.equal(await h.files.saveTab(h.tab), true)
  assert.equal(h.store.recentFiles.value[0], h.tab.filePath)
  h.store.pushRecent('E:/docs/other.md')
  await h.files.saveTab(h.tab)
  assert.equal(h.store.recentFiles.value[0], 'E:/docs/other.md')
})

test('recent history survives cancellation, write failure and background restore', async () => {
  const h = fileHarness({ saveAsDialog: async () => null, exists: async () => true, readFile: async () => ({ content: 'b', mtimeMs: 1 }) })
  h.store.pushRecent('E:/docs/last.md')
  assert.equal(await h.files.saveTab(h.tab, true), false)
  h.api.saveAsDialog = async () => 'E:/denied.md'
  h.api.writeFile = async () => { throw Error('write failed') }
  assert.equal(await h.files.saveTab(h.tab, true), false)
  await h.files.restoreSessionFiles({ files: ['E:/docs/background.md'] })
  assert.deepEqual([...h.store.recentFiles.value], ['E:/docs/last.md'])
})

function deferredIO() {
  let resolve, reject
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail })
  return { promise, resolve, reject }
}

function notifyTab(h, tab = h.tab) {
  h.files.externalChange(tab.filePath)
  return h.files.fileNotices.get(tab.id)
}

for (const scenario of ['decline discard', 'cancel large read', 'read failure', 'edit during confirmation', 'edit during read']) {
  test('external reload preserves edits on ' + scenario, async () => {
    const confirmation = deferredIO(), read = deferredIO()
    let reads = 0, refreshes = 0
    const h = fileHarness({ messageBox: () => confirmation.promise, readFile: () => { reads++; return read.promise } })
    const notice = notifyTab(h)
    const pending = h.files.resolveFileNotice(notice, 'reload', () => refreshes++)
    await new Promise(setImmediate)
    if (scenario === 'edit during confirmation') h.tab.content = 'new draft'
    confirmation.resolve(scenario === 'decline discard' ? 1 : 0)
    await new Promise(setImmediate)
    if (scenario === 'edit during read') h.tab.content = 'new draft'
    if (scenario === 'read failure') read.reject(Error('I/O error'))
    else read.resolve(scenario === 'cancel large read' ? null : { content: 'disk', mtimeMs: 9 })
    await pending
    assert.equal(reads, ['decline discard', 'edit during confirmation'].includes(scenario) ? 0 : 1)
    assert.equal(h.tab.content, scenario.startsWith('edit during') ? 'new draft' : 'A')
    assert.equal(h.tab.savedContent, 'original')
    assert.equal(refreshes, 0)
    assert.equal(h.files.fileNotices.get(h.tab.id).text, scenario === 'read failure' ? 'file.reloadFailed' : notice.text)
    assert.equal(h.files.busyNotices.size, 0)
  })
}

test('external reload follows its tab through a switch and leaves a newer notice visible', async () => {
  const read = deferredIO()
  const h = fileHarness({ readFile: () => read.promise, messageBox: async () => 0 })
  const other = { ...h.tab, id: 'other', filePath: 'E:/other/a.md' }
  h.state.tabs.push(other)
  h.files.externalChange('e:\\DOCS\\A.md')
  let refreshes = 0
  const pending = h.files.resolveFileNotice(h.files.fileNotices.get(h.tab.id), 'reload', () => refreshes++)
  await new Promise(setImmediate)
  h.state.activeId = other.id
  const newer = notifyTab(h, other)
  read.resolve({ content: 'disk\r\n', mtimeMs: 8 })
  await pending
  assert.deepEqual([h.tab.content, h.tab.savedContent, h.tab.mtimeMs], ['disk\n', 'disk\n', 8])
  assert.equal(other.content, 'A')
  assert.equal(h.state.activeId, other.id)
  assert.equal(refreshes, 0)
  assert.deepEqual([...h.files.fileNotices.values()], [newer])
})

for (const scenario of ['same-tab newer event', 'closed and reopened', 'source renamed', 'dismissed', 'late error']) {
  test('external reload discards stale I/O after ' + scenario, async () => {
    const read = deferredIO()
    const h = fileHarness({ readFile: () => read.promise, messageBox: async () => 0 })
    const old = notifyTab(h)
    let refreshes = 0
    const pending = h.files.resolveFileNotice(old, 'reload', () => refreshes++)
    await new Promise(setImmediate)
    if (scenario === 'closed and reopened') h.state.tabs = [{ ...h.tab, id: 'reopened' }]
    if (scenario === 'source renamed') h.tab.filePath = 'E:/renamed.md'
    if (scenario === 'dismissed') h.files.dismissFileNotice(old)
    h.files.pruneFileNotices()
    const newer = scenario === 'dismissed' ? null : notifyTab(h, h.state.tabs[0])
    if (scenario === 'late error') read.reject(Error('stale read'))
    else read.resolve({ content: 'stale disk', mtimeMs: 9 })
    await pending
    assert.equal(h.tab.content, 'A')
    assert.equal(h.state.tabs[0].savedContent, 'original')
    assert.equal(refreshes, 0)
    assert.deepEqual([...h.files.fileNotices.values()], newer ? [newer] : [])
  })
}

test('external save copy writes the affected background draft and keeps its original available for reload', async () => {
  const write = deferredIO(), writes = []
  const h = fileHarness({
    saveAsDialog: async () => 'E:/docs/copy.md',
    writeFile: (...args) => { writes.push(args); return write.promise },
    messageBox: async () => 0, readFile: async () => ({ content: 'disk', mtimeMs: 3 })
  })
  const other = { ...h.tab, id: 'other', filePath: 'E:/other/a.md', content: 'other draft' }
  h.state.tabs.push(other)
  h.state.activeId = other.id
  const notice = notifyTab(h)
  let refreshes = 0
  const refresh = () => refreshes++
  const saving = h.files.resolveFileNotice(notice, 'copy', refresh)
  await new Promise(setImmediate)
  h.tab.content = 'new draft'
  write.resolve({ mtimeMs: 2 })
  await saving
  assert.deepEqual(writes, [['E:/docs/copy.md', 'A', undefined]])
  assert.deepEqual([h.tab.filePath, h.tab.content, h.tab.savedContent], ['E:/docs/a.md', 'new draft', 'original'])
  assert.deepEqual([...h.store.recentFiles.value], ['E:/docs/copy.md'])
  assert.equal(h.state.activeId, other.id)
  assert.equal(other.content, 'other draft')
  assert.equal(h.files.fileNotices.get(h.tab.id).text, 'file.copyWritten')
  h.state.activeId = h.tab.id
  await h.files.resolveFileNotice(h.files.fileNotices.get(h.tab.id), 'reload', refresh)
  assert.equal(refreshes, 1)
  assert.equal(h.tab.content, 'disk')
  assert.equal(h.files.fileNotices.size, 0)
})

test('external save copy refuses its source and retains actions after a failed write', async () => {
  const writes = [], picks = ['e:\\docs\\A.md', 'E:/copy.md']
  const h = fileHarness({ saveAsDialog: async () => picks.shift(), messageBox: async () => 1,
    writeFile: async target => { writes.push(target); throw Error('full') } })
  await h.files.resolveFileNotice(notifyTab(h), 'copy', () => {})
  assert.deepEqual(writes, ['E:/copy.md'])
  assert.equal(h.tab.content, 'A')
  assert.equal(h.tab.savedContent, 'original')
  assert.equal(h.files.fileNotices.get(h.tab.id).text, 'notice.saveFailed')
  assert.deepEqual([...h.store.recentFiles.value], [])
})

for (const [choice, label] of ['switch', 'rename', 'cancel'].entries()) {
  test('Save As collision supports ' + label + ' without overwriting the open destination', async () => {
    const picks = ['e:\\OTHER\\A.md', 'E:/docs/free.md'], writes = []
    const h = fileHarness({ saveAsDialog: async () => picks.shift(), messageBox: async () => choice,
      writeFile: async target => { writes.push(target); return { mtimeMs: 1 } } })
    const other = { ...h.tab, id: 'other', filePath: 'E:/other/a.md', content: 'other draft' }
    h.state.tabs.push(other)
    assert.equal(await h.files.saveTab(h.tab, true), choice === 1)
    assert.deepEqual(writes, choice === 1 ? ['E:/docs/free.md'] : [])
    assert.equal(h.state.activeId, choice === 0 ? other.id : h.tab.id)
    assert.equal(h.tab.filePath, choice === 1 ? 'E:/docs/free.md' : 'E:/docs/a.md')
    assert.equal(other.content, 'other draft')
    assert.equal(other.savedContent, 'original')
  })
}

test('viewing external changes compares the latest draft and disk without acknowledging or saving either', async () => {
  const read = deferredIO()
  const h = fileHarness({ readFile: () => read.promise })
  h.state.viewMode = 'wysiwyg'
  h.renderer.__inkdownMuya = { flush() { h.tab.content = 'last keystroke' } }
  const notice = notifyTab(h)
  const pending = h.files.readFileComparison(notice)
  assert.equal(h.files.busyNotices.has(notice), true)
  assert.equal(await h.files.readFileComparison(notice), null)
  read.resolve({ content: 'disk\r\n', mtimeMs: 42 })
  const snapshot = await pending
  assert.equal(snapshot.notice, notice)
  assert.equal(snapshot.currentText, 'last keystroke')
  assert.equal(snapshot.diskText, 'disk\r\n')
  assert.equal(h.tab.savedContent, 'original')
  assert.equal(h.tab.mtimeMs, undefined)
  assert.equal(h.files.latestFileNotice(), notice)
  assert.equal(h.files.busyNotices.size, 0)
})

test('comparison uses the notification owner even when another document has focus', async () => {
  const h = fileHarness({ readFile: async path => ({content: path}) })
  const notice = notifyTab(h)
  const other = { ...h.tab, id: 'other', filePath: 'E:/docs/other.md', content: 'another tab' }
  h.state.tabs.push(other)
  h.state.activeId = other.id
  const snapshot = await h.files.readFileComparison(notice)
  assert.equal(snapshot.currentText, h.tab.content)
  assert.equal(snapshot.diskText, h.tab.filePath)
  assert.equal(h.state.activeId, other.id)
})

test('canceled reads and superseded external changes never show obsolete comparisons', async () => {
  const read = deferredIO()
  const h = fileHarness({ readFile: () => read.promise })
  const notice = notifyTab(h)
  const pending = h.files.readFileComparison(notice)
  const newer = notifyTab(h)
  read.resolve({content: 'old result'})
  assert.equal(await pending, null)
  h.api.readFile = async () => null
  assert.equal(await h.files.readFileComparison(newer), null)
  assert.equal(h.files.latestFileNotice(), newer)
  h.api.readFile = async () => { throw Error('file disappeared') }
  assert.equal(await h.files.readFileComparison(newer), null)
  assert.equal(h.files.latestFileNotice().text, 'file.compareFailed')
  assert.equal(h.tab.content, 'A')
  assert.equal(h.tab.savedContent, 'original')
})

test('external reload flushes pending WYSIWYG input before replacing the active draft', async () => {
  const read = deferredIO()
  const h = fileHarness({ readFile: () => read.promise, messageBox: async () => 0 })
  h.state.viewMode = 'wysiwyg'
  let buffered = null, refreshes = 0
  h.renderer.__inkdownMuya = { flush() {
    if (buffered !== null) { h.tab.content = buffered; buffered = null }
  } }
  const notice = notifyTab(h)
  const pending = h.files.resolveFileNotice(notice, 'reload', () => refreshes++)
  await new Promise(setImmediate)
  buffered = 'last keystroke'
  read.resolve({ content: 'disk', mtimeMs: 2 })
  await pending
  assert.equal(h.tab.content, 'last keystroke')
  assert.equal(h.tab.savedContent, 'original')
  assert.equal(refreshes, 0)
  assert.equal(h.files.latestFileNotice(), notice)
})

test('external reload failure leaves a newer ordinary notification visible and retryable', async () => {
  const read = deferredIO()
  const h = fileHarness({ readFile: () => read.promise, messageBox: async () => 0 })
  const notice = notifyTab(h)
  const pending = h.files.resolveFileNotice(notice, 'reload', () => {})
  await new Promise(setImmediate)
  h.state.notice = { text: 'new message' }
  read.reject(Error('late error'))
  await pending
  assert.equal(h.files.latestFileNotice(), undefined)
  assert.equal(h.state.notice.text, 'new message')
  h.state.notice = null
  assert.equal(h.files.latestFileNotice().text, 'file.reloadFailed')
})

test('a late save conflict keeps newer external notices ahead of the affected tab', async () => {
  const write = deferredIO()
  const h = fileHarness({ writeFile: () => write.promise })
  const other = { ...h.tab, id: 'other', filePath: 'E:/other/a.md' }
  h.state.tabs.push(other)
  const saving = h.files.saveTab(h.tab)
  await new Promise(setImmediate)
  const newer = notifyTab(h, other)
  write.reject(Error('notice.saveConflict'))
  assert.equal(await saving, false)
  assert.equal(h.files.latestFileNotice(), newer)
  h.files.dismissFileNotice(newer)
  assert.equal(h.files.latestFileNotice().tabId, h.tab.id)
})

test('external save copy cancels cleanly and cannot write after the source tab closes', async () => {
  const pick = deferredIO(), writes = []
  const h = fileHarness({ saveAsDialog: async () => null, writeFile: async target => { writes.push(target); return { mtimeMs: 1 } } })
  const notice = notifyTab(h)
  await h.files.resolveFileNotice(notice, 'copy', () => {})
  assert.equal(h.files.latestFileNotice(), notice)
  h.api.saveAsDialog = () => pick.promise
  const copying = h.files.resolveFileNotice(notice, 'copy', () => {})
  await new Promise(setImmediate)
  h.state.tabs = []
  h.files.pruneFileNotices()
  pick.resolve('E:/copy.md')
  await copying
  assert.deepEqual(writes, [])
  assert.equal(h.files.latestFileNotice(), undefined)
})

test('concurrent Save As and Open share one destination owner', async () => {
  const write = deferredIO(), writes = []
  const picks = ['E:/shared.md', 'e:\\SHARED.md']
  const h = fileHarness({ saveAsDialog: async () => picks.shift(), messageBox: async () => 2,
    writeFile: (...args) => { writes.push(args); return write.promise } })
  const other = { ...h.tab, id: 'other', filePath: null }
  h.state.tabs.push(other)
  const first = h.files.saveTab(h.tab, true)
  await new Promise(setImmediate)
  const opening = h.files.openPath('e:\\shared.md')
  assert.equal(await h.files.saveTab(other), false)
  write.resolve({ mtimeMs: 2 })
  assert.equal(await first, true)
  await opening
  assert.deepEqual(writes, [['E:/shared.md', 'A', undefined]])
  assert.deepEqual(h.state.tabs.map(tab => tab.filePath), ['E:/shared.md', null])
})

test('Save As sees a destination already opening and releases a failed reservation', async () => {
  const read = deferredIO(), writes = []
  let target = 'E:/shared.md'
  const h = fileHarness({ saveAsDialog: async () => target, readFile: () => read.promise,
    messageBox: async () => 2, writeFile: async p => { writes.push(p); throw Error('write failed') } })
  const opening = h.files.openPath(target, { activate: false })
  const saving = h.files.saveTab(h.tab, true)
  await new Promise(setImmediate)
  read.resolve({ content: 'shared disk', mtimeMs: 1 })
  await opening
  assert.equal(await saving, false)
  assert.deepEqual(writes, [])
  target = 'E:/free.md'
  assert.equal(await h.files.saveTab(h.tab, true), false)
  h.api.writeFile = async () => ({ mtimeMs: 3 })
  assert.equal(await h.files.saveTab(h.tab, true), true)
  assert.equal(h.tab.filePath, target)
})

test('recent tree history follows file and directory moves and deletes, including closed files', async () => {
  const h = fileHarness({ rename: async () => true, remove: async () => true })
  for (const p of ['E:/oldish/a.md', 'E:/new/b.md', 'E:/old/b.md', 'e:\\OLD\\sub\\c.md']) h.store.pushRecent(p)
  await h.files.renamePath('E:/old', 'E:/new')
  assert.deepEqual([...h.store.recentFiles.value], ['E:/new/sub/c.md', 'E:/new/b.md', 'E:/oldish/a.md'])
  await h.files.renamePath('E:/new/b.md', 'E:/new/renamed.md')
  await h.files.removePath('E:/new/sub/c.md')
  h.store.loadRecent()
  assert.deepEqual([...h.store.recentFiles.value], ['E:/new/renamed.md', 'E:/oldish/a.md'])
  await h.files.removePath('E:/new')
  h.store.loadRecent()
  assert.deepEqual([...h.store.recentFiles.value], ['E:/oldish/a.md'])
})

test('recent tree operations preserve history on failure and a missing entry can be removed alone', async () => {
  const h = fileHarness({ rename: async () => { throw Error('denied') }, remove: async () => { throw Error('denied') },
    messageBox: async () => 2 })
  h.store.pushRecent('E:/docs/missing.md')
  h.store.pushRecent(h.tab.filePath)
  await assert.rejects(h.files.renamePath('E:/docs', 'E:/new'), /denied/)
  assert.equal(await h.files.removePath('E:/docs'), false)
  await assert.rejects(h.files.removePath('E:/docs/missing.md'), /denied/)
  assert.deepEqual([...h.store.recentFiles.value], [h.tab.filePath, 'E:/docs/missing.md'])
  h.store.removeRecent('e:\\docs\\MISSING.md')
  h.store.loadRecent()
  assert.deepEqual([...h.store.recentFiles.value], [h.tab.filePath])
})

test('renaming a directory updates all descendant document paths', async () => {
  const h = fileHarness({ rename: async () => true })
  h.tab.filePath = 'E:/docs/folder/a.md'
  h.state.tabs.push({ ...h.tab, id: 'second', filePath: 'E:/docs/folder/sub/b.md' })
  await h.files.renamePath('E:/docs/folder', 'E:/docs/renamed')
  assert.deepEqual(h.state.tabs.map((tab) => tab.filePath), ['E:/docs/renamed/a.md', 'E:/docs/renamed/sub/b.md'])
})

test('source history supports formatting undo/redo and drops obsolete redo after editing', () => {
  const { TextHistory, editSource } = load('src/renderer/src/editor/sourceEditing.ts')
  const original = { text: 'source only', start: 0, end: 6 }
  const history = new TextHistory(original)
  const formatted = editSource(original, 'format:strong')
  history.record(formatted)
  assert.equal(formatted.text, '**source** only')
  assert.equal(history.undo().text, original.text)
  assert.equal(history.redo().text, formatted.text)
  history.undo()
  history.record({ text: 'different', start: 9, end: 9 })
  assert.equal(history.redo(), undefined)
})

test('source regex replacement handles captures, literal dollars and zero-width matches', () => {
  const { textMatches, replaceTextMatch } = load('src/renderer/src/editor/sourceEditing.ts')
  const options = { isRegexp: true, isCaseSensitive: false, isWholeWord: false }
  assert.equal(textMatches('a1 a2', 'a(\\d)', options).length, 2)
  assert.equal(replaceTextMatch('a1 a2', 'a(\\d)', '$1!', options, 1), 'a1 2!')
  assert.equal(replaceTextMatch('a1 a2', 'a(\\d)', '$1!', options), '1! 2!')
  assert.equal(textMatches('ab', '(?=.)', options).length, 2)
  assert.equal(replaceTextMatch('abc', 'a', '$&', { ...options, isRegexp: false }), '$&bc')
  assert.equal(textMatches('abc', '[', options).length, 0)
  assert.equal(textMatches('cat catch', 'cat', { ...options, isWholeWord: true }).length, 1)
  assert.equal(textMatches('猫 猫咪', '猫', { ...options, isWholeWord: true }).length, 1)
  assert.equal(replaceTextMatch('a1 a2', '(?<=a)(\\d)', '$1!', options, 1), 'a1 a2!')
  assert.equal(replaceTextMatch('abc', 'a', '$<missing>', options, 0), '$<missing>bc')
})

test('source line prefixes preserve the selected line and repeated heading changes', () => {
  const { editSource } = load('src/renderer/src/editor/sourceEditing.ts')
  const first = editSource({ text: 'first\nsecond', start: 6, end: 12 }, 'paragraph:h1')
  assert.equal(first.text, 'first\n# second')
  const second = editSource({ ...first, start: 8, end: 14 }, 'paragraph:h2')
  assert.equal(second.text, 'first\n## second')
})

test('saving an older snapshot keeps edits made during the write dirty', async () => {
  let finish
  let written
  const h = fileHarness({ writeFile: async (_path, content) => {
    written = content
    return new Promise((resolve) => { finish = resolve })
  } })
  const pending = h.files.saveTab(h.tab)
  await new Promise(setImmediate)
  h.tab.content = 'B'
  finish({ mtimeMs: 1 })
  await pending
  assert.equal(written, 'A')
  assert.equal(h.tab.savedContent, 'A')
  assert.equal(h.store.isDirty(h.tab), true)
})

test('reopening a dirty file preserves its unsaved contents', async () => {
  const h = fileHarness({ openFileDialog: async () => ['E:/docs/a.md'] })
  await h.files.openDialog()
  assert.equal(h.tab.content, 'A')
  assert.equal(h.tab.savedContent, 'original')
})

test('Ctrl+O shares guarded reads, skips cancellation and initializes each file mode', async () => {
  const reads = []
  const h = fileHarness({
    openFileDialog: async () => ['E:/docs/large.md', 'E:/docs/small.md'],
    readFile: async p => { reads.push(p); return p.endsWith('large.md') ? null : { content: 'ok', mtimeMs: 12 } }
  })
  h.store.settings.openInReadingMode = true
  await h.files.openDialog()
  assert.deepEqual(reads, ['E:/docs/large.md', 'E:/docs/small.md'])
  assert.equal(h.state.tabs.length, 2)
  assert.equal(h.state.tabs[1].readingMode, true)
  assert.equal(h.state.tabs[1].mtimeMs, 12)
})

test('capped restore keeps the active file and continues the remaining batch without changing focus', async () => {
  const read = []
  const paths = Array.from({ length: 23 }, (_, i) => 'E:/docs/test-' + i + '.md')
  const h = fileHarness({ exists: async () => true, readFile: async p => { read.push(p); return { content: p, mtimeMs: 1 } } })
  h.state.tabs = []; h.state.activeId = ''
  await h.files.restoreSessionFiles({ files: paths, activeFile: paths.at(-1) })
  assert.equal(read[0], paths.at(-1))
  assert.equal(read.length, 20)
  assert.equal(h.state.tabs.find(t => t.id === h.state.activeId).filePath, paths.at(-1))
  assert.deepEqual([...h.state.deferredSessionFiles], paths.slice(19, 22))
  const active = h.state.activeId
  await h.files.restoreMoreTabs()
  assert.equal(h.state.activeId, active)
  assert.equal(new Set(h.state.tabs.map(t => t.filePath)).size, 23)
  assert.equal(h.state.deferredSessionFiles.length, 0)
})

test('overlapping saves run in order and the newest edit reaches disk', async () => {
  let disk = ''
  const h = fileHarness({ writeFile: async (_path, content) => {
    await new Promise((resolve) => setTimeout(resolve, content === 'A' ? 30 : 1))
    disk = content
    return { mtimeMs: 1 }
  } })
  const first = h.files.saveTab(h.tab)
  await new Promise(setImmediate)
  h.tab.content = 'B'
  await Promise.all([first, h.files.saveTab(h.tab)])
  assert.equal(disk, 'B')
  assert.equal(h.tab.savedContent, 'B')
})

test('copying two same-name pictures preserves both originals', async (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-images-'))
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }))
  const doc = path.join(dir, 'note.md')
  fs.mkdirSync(path.join(dir, 'assets'))
  fs.mkdirSync(path.join(dir, 'other'))
  fs.writeFileSync(path.join(dir, 'assets', 'image.png'), 'first-picture')
  const source = path.join(dir, 'other', 'image.png')
  fs.writeFileSync(source, 'second-picture')
  const handlers = ipcHarness()
  const result = await handlers.get('fs:copyImage')({}, doc, source)
  assert.equal(fs.readFileSync(path.join(dir, 'assets', 'image.png'), 'utf8'), 'first-picture')
  assert.notEqual(result, 'assets/image.png')
  assert.equal(fs.readFileSync(path.join(dir, result), 'utf8'), 'second-picture')
  const concurrent = await Promise.all(Array.from({ length: 5 }, () => handlers.get('fs:copyImage')({}, doc, source)))
  assert.equal(new Set(concurrent).size, 5)
})

test('document saves replace complete files and refuse external conflicts', async (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-save-'))
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }))
  const file = path.join(dir, 'note.md')
  fs.writeFileSync(file, 'original\r\n')
  const write = ipcHarness().get('fs:writeFile')
  await write({}, file, 'saved\n', 'original\n')
  assert.equal(fs.readFileSync(file, 'utf8'), 'saved\n')
  assert.deepEqual(fs.readdirSync(dir), ['note.md'])
  fs.writeFileSync(file, 'external changes')
  await assert.rejects(write({}, file, 'overwrite', 'saved\n'), /notice.saveConflict/)
  assert.equal(fs.readFileSync(file, 'utf8'), 'external changes')
})

test('a failed save reports the error and keeps the document dirty', async () => {
  const h = fileHarness({ writeFile: async () => { throw new Error('disk full') } })
  assert.equal(await h.files.saveTab(h.tab), false)
  assert.equal(h.tab.savedContent, 'original')
  assert.equal(h.store.isDirty(h.tab), true)
  assert.ok(h.state.notice)
})

require('./recovery-storage-test')

test('opening a background restored file never activates or rebuilds the current editor', async () => {
  const h = fileHarness({ readFile: async () => ({ content: 'Background body', mtimeMs: 10 }) })
  await h.files.openPath('E:/docs/background.md', { activate: false })
  assert.equal(h.state.activeId, h.tab.id)
  assert.equal(h.state.tabs.length, 2)
  assert.equal(h.state.tabs[1].content, 'Background body')
  h.state.activeId = h.state.tabs[1].id
  await h.files.openPath(h.tab.filePath, { activate: false })
  assert.equal(h.state.activeId, h.state.tabs[1].id)
})

test('session restore activates only its final visible file', async () => {
  const h = fileHarness({ exists: async () => true, readFile: async p => ({ content: 'Body of ' + p, mtimeMs: 1 }) })
  let active = h.state.activeId, activations = 0
  Object.defineProperty(h.state, 'activeId', { get: () => active, set: value => { active = value; activations++ } })
  await h.files.restoreSessionFiles({ files: ['E:/docs/b.md', 'E:/docs/c.md'], activeFile: 'E:/docs/c.md' })
  assert.equal(activations, 1)
  assert.equal(h.state.tabs.find(t => t.id === h.state.activeId).filePath, 'E:/docs/c.md')
})

test('a foreground open during a background read still activates the requested file', async () => {
  let complete, reads = 0
  const h = fileHarness({ readFile: () => { reads++; return new Promise(resolve => { complete = resolve }) } })
  const background = h.files.openPath('E:/docs/b.md', { activate: false })
  const foreground = h.files.openPath('E:/docs/b.md')
  complete({ content: 'B', mtimeMs: 1 })
  await Promise.all([background, foreground])
  assert.equal(reads, 1)
  assert.equal(h.state.tabs.find(t => t.id === h.state.activeId).filePath, 'E:/docs/b.md')
})

test('session restore does not steal focus after the user switches tabs', async () => {
  let complete
  const h = fileHarness({ exists: async () => true, readFile: () => new Promise(resolve => { complete = resolve }) })
  const pending = h.files.restoreSessionFiles({ files: ['E:/docs/b.md'], activeFile: 'E:/docs/b.md' })
  await new Promise(resolve => setImmediate(resolve))
  h.state.activeId = 'user-selected-tab'
  complete({ content: 'B', mtimeMs: 1 })
  await pending
  assert.equal(h.state.activeId, 'user-selected-tab')
})

test('closing a background tab while restoring cannot select a removed tab', async () => {
  let finishExists
  const h = fileHarness({
    exists: p => p.endsWith('/c.md') ? new Promise(resolve => { finishExists = resolve }) : Promise.resolve(true),
    readFile: async () => ({ content: 'B', mtimeMs: 1 })
  })
  const pending = h.files.restoreSessionFiles({ files: ['E:/docs/b.md', 'E:/docs/c.md'], activeFile: 'E:/docs/b.md' })
  await new Promise(resolve => setImmediate(resolve))
  h.state.tabs.splice(h.state.tabs.findIndex(t => t.filePath === 'E:/docs/b.md'), 1)
  finishExists(false)
  await pending
  assert.equal(h.state.activeId, h.tab.id)
})
