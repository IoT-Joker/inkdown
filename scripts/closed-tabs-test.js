const assert = require('node:assert/strict')
const { beforeEach, test } = require('node:test')
const fs = require('node:fs')
const ts = require('typescript')

// Load the real renderer modules with Vue reactivity. Only the preload bridge is replaced.
require.extensions['.ts'] = (module, file) => {
  const { outputText } = ts.transpileModule(fs.readFileSync(file, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  })
  module._compile(outputText, file)
}
global.window = {}
const store = require('../src/renderer/src/store/index.ts')
const commands = require('../src/renderer/src/composables/useCommands.ts')
const { state, closedTabs, createTab, closeTab, getActiveTab, moveTab } = store
const reopen = () => commands.executeCommand('file:reopenClosed')
const close = () => commands.executeCommand('file:closeTab')
const named = name => createTab({ title: name, filePath: 'E:/docs/' + name, content: name, savedContent: name })

beforeEach(() => {
  state.tabs = []
  state.activeId = ''
  state.viewMode = 'wysiwyg'
  state.wysiwygColumns = false
  state.notice = null
  closedTabs.length = 0
  delete store.closedTabEditor.capture
  delete store.closedTabEditor.restore
  window.inkdown = { watch: async () => {}, readFile: async () => ({ content: 'disk', mtimeMs: 2 }) }
  commands.registerGlobalCommands()
})

test('reopen restores original slot, view and latest disk content in LIFO order', async () => {
  const a = named('a.md'), b = named('b.md'), c = named('c.md')
  const view = { mode: 'wysiwyg', columns: true, position: { top: 0, left: 1240, column: 2 } }
  b.readingMode = true
  store.closedTabEditor.capture = () => view
  const restored = []
  store.closedTabEditor.restore = async (tab, snapshot) => restored.push([tab.title, snapshot])
  closeTab(b.id)
  closeTab(c.id)
  await Promise.all([reopen(), reopen()])
  assert.deepEqual(state.tabs.map(t => t.title), [a.title, b.title, c.title])
  assert.deepEqual(restored, [[c.title, view], [b.title, view]])
  assert.equal(getActiveTab().content, 'disk')
  assert.equal(state.readingMode, true)
  assert.equal(state.wysiwygColumns, true)
})

test('a missing file is skipped during the same command', async () => {
  closeTab(named('available.md').id)
  closeTab(named('deleted.md').id)
  window.inkdown.readFile = async path => {
    if (path.endsWith('deleted.md')) throw Error('ENOENT: file disappeared')
    return { content: 'available', mtimeMs: 2 }
  }
  await reopen()
  assert.equal(getActiveTab().title, 'available.md')
  assert.equal(closedTabs.length, 0)
})

test('a manually reopened file keeps its unsaved content, current view and single tab', async () => {
  closeTab(named('note.md').id)
  const existing = createTab({ filePath: 'e:\\DOCS\\NOTE.MD', content: 'unsaved edit' })
  named('other.md')
  window.inkdown.readFile = async () => assert.fail('unexpected disk read')
  store.closedTabEditor.restore = async () => assert.fail('existing view overwritten')
  await reopen()
  assert.equal(state.activeId, existing.id)
  assert.equal(getActiveTab().content, 'unsaved edit')
  assert.equal(state.tabs.length, 2)
})

test('cancelled close and discarded untitled drafts never enter the stack; named discard reads disk', async () => {
  const tab = named('saved.md')
  tab.content = 'discard me'
  window.inkdown.messageBox = async () => 2
  await close()
  assert.equal(state.activeId, tab.id)
  assert.equal(closedTabs.length, 0)
  window.inkdown.messageBox = async () => 1
  await close()
  createTab({ content: 'private untitled draft' })
  await close()
  assert.equal(closedTabs.length, 1)
  assert.doesNotMatch(JSON.stringify(closedTabs), /private untitled draft|discard me/)
  await reopen()
  assert.equal(getActiveTab().content, 'disk')
  assert.equal(store.isDirty(getActiveTab()), false)
})

test('cancelled large-file open and transient read errors leave the entry retryable', async () => {
  closeTab(named('large.md').id)
  window.inkdown.readFile = async () => null
  await reopen()
  assert.equal(closedTabs.length, 1)
  window.inkdown.readFile = async () => { throw Error('EBUSY') }
  await reopen()
  assert.match(state.notice.text, /EBUSY/)
  assert.equal(closedTabs.length, 1)
  window.inkdown.readFile = async () => ({ content: 'retry', mtimeMs: 3 })
  await reopen()
  assert.equal(getActiveTab().content, 'retry')
})

test('background moves in both directions preserve the active tab and its order relative to neighbours', () => {
  const a = named('a.md'), b = named('b.md'), c = named('c.md')
  moveTab(a.id, c.id, false)
  assert.deepEqual(state.tabs.map(tab => tab.id), [b.id, c.id, a.id])
  assert.equal(state.activeId, c.id)
  moveTab(a.id, b.id, true)
  assert.deepEqual(state.tabs.map(tab => tab.id), [a.id, b.id, c.id])
  assert.equal(state.activeId, c.id)
})

test('reopen uses the customizable shortcut registry and the bilingual menu label', () => {
  const id = 'file:reopenClosed'
  assert.equal(commands.displayShortcutFor(id), 'Ctrl+Shift+T')
  commands.shortcutOverrides[id] = 'Alt+T'
  assert.equal(commands.displayShortcutFor(id), 'Alt+T')
  delete commands.shortcutOverrides[id]
  const { translate } = require('../src/shared/i18n.ts')
  for (const locale of ['en', 'zh-CN']) {
    const key = commands.commandLabelKey(id)
    assert.notEqual(translate(locale, key), key)
  }
})

test('native File menu displays the effective shortcut and sends just one renderer command on click', () => {
  const vm = require('node:vm')
  const source = fs.readFileSync(require.resolve('../src/main/menu.ts'), 'utf8')
  const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS } }).outputText
  const sent = []
  let menu
  const api = {}
  const deps = {
    electron: { Menu: { buildFromTemplate: template => template, setApplicationMenu: template => { menu = template } } },
    './window': { getMainWindow: () => ({ webContents: { send: (...args) => sent.push(args) } }) },
    './locale': { t: key => key }
  }
  vm.runInNewContext(js, { exports: api, require: name => deps[name] ?? require(name) })
  const item = () => menu.find(group => group.label === 'menu.file').submenu.find(row => row.label === 'menu.file.reopenClosed')
  api.buildAppMenu()
  assert.equal(item().accelerator, 'Ctrl+Shift+T')
  assert.equal(item().registerAccelerator, false)
  api.setShortcutOverrides({ 'file:reopenClosed': 'Alt+T' })
  assert.equal(item().accelerator, 'Alt+T')
  item().click()
  assert.deepEqual(sent, [['menu:command', 'file:reopenClosed']])
})

test('tab shortcuts follow the visible order, wrap and never edit documents', async () => {
  const a = named('a.md'), b = named('b.md'), c = named('c.md')
  moveTab(c.id, b.id, true)
  state.activeId = b.id
  const ids = state.tabs.map(tab => tab.id)
  assert.deepEqual(ids, [a.id, c.id, b.id])
  assert.equal(commands.shortcutFor('file:nextTab'), 'Ctrl+Tab')
  assert.equal(commands.shortcutFor('file:previousTab'), 'Ctrl+Shift+Tab')
  for (const mode of ['wysiwyg', 'source', 'split']) {
    state.viewMode = mode
    await commands.executeCommand('file:nextTab')
    assert.equal(state.activeId, a.id)
    await commands.executeCommand('file:previousTab')
    assert.equal(state.activeId, b.id)
    assert.deepEqual(state.tabs.map(tab => tab.id), ids)
    assert.ok(state.tabs.every(tab => tab.content === tab.savedContent))
  }
})

test('a saved custom Ctrl+Tab takes priority over the new tab shortcut', () => {
  commands.shortcutOverrides['edit:find'] = 'Ctrl+Tab'
  try {
    assert.equal(commands.shortcutFor('file:nextTab'), '')
    assert.equal(commands.shortcutFor('edit:find'), 'Ctrl+Tab')
    assert.equal(commands.shortcutFor('file:previousTab'), 'Ctrl+Shift+Tab')
  } finally {
    delete commands.shortcutOverrides['edit:find']
  }
})
