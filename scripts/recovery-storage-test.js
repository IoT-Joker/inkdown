const assert = require('node:assert/strict')
const { test } = require('node:test')
const fs = require('node:fs')
const fsp = require('node:fs/promises')
const os = require('node:os')
const path = require('node:path')
const { randomUUID } = require('node:crypto')
const ts = require('typescript')
const vm = require('node:vm')

function load(file, dependencies = {}, globals = {}) {
  const source = fs.readFileSync(path.join(__dirname, '..', file), 'utf8')
  const code = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const exports = {}
  vm.runInNewContext('(function(require,exports){' + code + '\n})', globals)(name => {
    if (Object.hasOwn(dependencies, name)) return dependencies[name]
    if (name.startsWith('node:')) return require(name)
    throw new Error('Unexpected dependency: ' + name)
  }, exports)
  return exports
}

const files = load('src/main/recoveryFiles.ts')
const vue = { reactive: value => value, ref: value => ({ value }) }
const i18n = { translate: (_locale, key) => key }
const locale = { currentLocale: { value: 'en' } }
function draft(filePath, content, savedContent = '', title = 'note') {
  return { filePath, title, content, savedContent }
}

async function setup(t) {
  const directory = await fsp.mkdtemp(path.join(os.tmpdir(), 'inkdown-recovery-'))
  t.after(() => fsp.rm(directory, { recursive: true, force: true }))
  const data = new Map()
  const storage = {
    getItem: key => data.get(key) ?? null, setItem: (key, value) => data.set(key, value),
    removeItem: key => data.delete(key)
  }
  function start(overrides = {}) {
    const api = {
      readRecovery: legacy => files.listDrafts(directory, legacy),
      writeRecovery: updates => files.applyDrafts(directory, updates),
      watch: async () => true,
      ...overrides
    }
    const globals = { crypto: { randomUUID }, window: { inkdown: api }, localStorage: storage }
    const store = load('src/renderer/src/store/index.ts', {
      vue, '../../../shared/i18n': i18n, '../composables/useI18n': locale
    }, globals)
    const file = load('src/renderer/src/composables/useFile.ts', {
      vue: require('vue'),
      '../store': store, '../../../shared/i18n': i18n, './useI18n': locale
    }, globals)
    const recovery = load('src/renderer/src/store/recovery.ts', { vue, './index': store }, globals)
    const restore = () => recovery.restoreRecovery(file.useFile().openPath, file.pathKey, name => name + ' (Recovered)', () => {})
    return { store, api, recovery, restore }
  }
  return { directory, start, storage }
}

test('large named and same-title untitled drafts survive restart; saving or discarding removes only owned records', async t => {
  const { start, directory } = await setup(t)
  const first = start()
  const large = '文'.repeat(3 * 1024 * 1024)
  first.store.createTab(draft('C:\\Docs\\B.md', large, 'disk'))
  first.store.createTab(draft(null, 'one'))
  first.store.createTab(draft(null, 'two'))
  assert.equal(await first.recovery.persistRecovery(), true)
  const before = await files.listDrafts(directory, null)
  assert.equal(before.records.length, 3)

  const second = start()
  const named = second.store.createTab(draft('c:/docs/b.MD', 'disk', 'disk'))
  assert.equal(await second.restore(), 3)
  assert.equal(named.content, large)
  assert.equal(second.store.state.tabs.length, 3)
  assert.equal(await second.recovery.persistRecovery(), true)
  const untitled = second.store.state.tabs.filter(tab => !tab.filePath)
  named.savedContent = named.content
  second.store.closeTab(untitled[0].id)
  const unknown = { id: randomUUID(), draft: draft(null, 'unclaimed') }
  await files.applyDrafts(directory, [unknown])
  assert.equal(await second.recovery.persistRecovery(), true)
  const left = await files.listDrafts(directory, null)
  assert.deepEqual(Array.from(left.records, item => item.draft.content).sort(), [untitled[1].content, 'unclaimed'].sort())
})

test('cancelled, unreadable and externally changed documents recover detached without modifying the active document', async t => {
  const { directory, start } = await setup(t)
  const external = path.join(directory, 'conflict.md')
  await fsp.writeFile(external, 'new on disk')
  const original = 'same disk text'
  const changes = ['cancel', 'error', 'conflict', 'fresh'].map(name =>
    ({ id: randomUUID(), draft: draft(name === 'conflict' ? external : 'E:/docs/' + name + '.md', name + ' edits', original) }))
  await files.applyDrafts(directory, changes)
  const { store, restore, recovery } = start({ readFile: async p => {
    if (p.includes('error')) throw new Error('unavailable')
    return p.includes('cancel') ? null : { content: await fsp.readFile(p, 'utf8'), mtimeMs: 42 }
  } })
  const active = store.createTab(draft('E:/docs/A.md', original, original))
  const fresh = store.createTab(draft('E:/Docs/Fresh.md', 'newer editor text', original))
  store.state.activeId = active.id
  assert.equal(await restore(), 4)
  assert.equal(active.content, original)
  assert.equal(fresh.content, 'newer editor text')
  assert.equal(store.state.tabs.find(tab => tab.filePath?.endsWith('conflict.md')).content, 'new on disk')
  const detached = store.state.tabs.filter(tab => tab.filePath === null)
  assert.deepEqual(Array.from(detached, tab => tab.content).sort(), changes.map(change => change.draft.content).sort())
  assert.equal(await recovery.persistRecovery(), true)
  assert.equal(await fsp.readFile(external, 'utf8'), 'new on disk')
  const next = start()
  assert.equal(await next.restore(), 5)
  for (const tab of next.store.state.tabs) assert.ok(!tab.title.includes('(Recovered) (Recovered)'))
})

test('legacy migration is atomic and idempotent; a retry cannot resurrect a discarded or overwrite a fresh draft', async t => {
  const { directory, start, storage } = await setup(t)
  const first = start()
  const raw = JSON.stringify([draft(null, 'legacy one'), draft(null, 'legacy two'), { broken: true }])
  storage.setItem(first.store.legacyRecoveryKey, raw)
  assert.equal(await first.restore(), 2)
  assert.equal(storage.getItem(first.store.legacyRecoveryKey), null)
  assert.equal(first.recovery.recoveryReadError.value, true)
  const [one, two] = first.store.state.tabs
  first.store.closeTab(one.id)
  two.content = 'new edit'
  assert.equal(await first.recovery.persistRecovery(), true)
  // Simulate a crash before the old localStorage key could be removed.
  storage.setItem(first.store.legacyRecoveryKey, raw)
  const next = start()
  assert.equal(await next.restore(), 1)
  assert.equal(next.store.state.tabs[0].content, 'new edit')
  const result = await files.listDrafts(directory, null)
  assert.equal(result.unreadable, true)
  assert.equal(result.records.length, 1)
  const malformed = '{'
  storage.setItem(next.store.legacyRecoveryKey, malformed)
  const bad = start()
  assert.equal(await bad.restore(), 1)
  assert.equal(bad.recovery.recoveryReadError.value, true)
  assert.equal(storage.getItem(next.store.legacyRecoveryKey), malformed)
})

test('failed atomic replacement retains the last snapshot and independent drafts still commit; retry clears the error', async t => {
  const { directory, start } = await setup(t)
  let blocked
  const unstable = load('src/main/recoveryFiles.ts', { 'node:fs/promises': { ...fsp, rename: async (from, to) => {
    if (to === blocked) throw new Error('disk full')
    await fsp.rename(from, to)
  } } })
  const app = start({ writeRecovery: updates => unstable.applyDrafts(directory, updates) })
  const doc = app.store.createTab(draft(null, 'first'))
  assert.equal(await app.recovery.persistRecovery(), true)
  const id = (await files.listDrafts(directory, null)).records[0].id
  blocked = path.join(directory, id + '.json')
  doc.content = 'latest'
  app.store.createTab(draft(null, 'independent'))
  assert.equal(await app.recovery.persistRecovery(), false)
  assert.equal(app.recovery.recoveryWriteError.value, true)
  assert.deepEqual(Array.from((await files.listDrafts(directory, null)).records, r => r.draft.content).sort(), ['first', 'independent'])
  assert.ok(!(await fsp.readdir(directory)).some(name => name.endsWith('.tmp')))
  blocked = undefined
  assert.equal(await app.recovery.persistRecovery(), true)
  assert.equal(app.recovery.recoveryWriteError.value, false)
  assert.deepEqual(Array.from(await files.applyDrafts(directory, [{ id: '../outside', draft: null }])), ['../outside'])
})

test('canceling a window close keeps the latest draft; closing a saved document retires its snapshot', async t => {
  const { directory, start } = await setup(t)
  let checkpoint
  let cleanup
  const app = start({ finishRecovery: changes => {
    cleanup = files.applyDrafts(directory, changes)
    return []
  } })
  const source = fs.readFileSync(path.join(__dirname, '../src/renderer/src/App.vue'), 'utf8')
  const script = source.match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1]
  const ast = ts.createSourceFile('App.ts', script, ts.ScriptTarget.Latest, true)
  const fn = ast.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'onBeforeUnload')
  const code = ts.transpileModule(fn.getText(ast), { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText
  const unload = vm.runInNewContext(code + '\nonBeforeUnload', {
    window: { inkdown: app.api }, state: app.store.state, hasUnsavedTabs: app.store.hasUnsavedTabs,
    persistRecovery: () => (checkpoint = app.recovery.persistRecovery()), finishRecovery: app.recovery.finishRecovery
  })
  const tab = app.store.createTab(draft(null, 'just typed'))
  let prevented = 0
  const event = { preventDefault() { prevented++ } }
  unload(event)
  assert.equal(prevented, 1)
  assert.equal(event.returnValue, '')
  await checkpoint
  assert.equal((await files.listDrafts(directory, null)).records[0].draft.content, 'just typed')
  tab.savedContent = tab.content
  unload(event)
  assert.equal(prevented, 1)
  await cleanup
  assert.equal((await files.listDrafts(directory, null)).records.length, 0)
})

test('shutdown barrier runs behind in-flight writes; explicit discard removes only claimed drafts', async t => {
  const { directory, start } = await setup(t)
  const unknown = { id: randomUUID(), draft: draft(null, 'older unread draft') }
  const profile = path.join(directory, 'recovery')
  await files.applyDrafts(profile, [unknown])
  const handlers = new Map()
  const frame = {}
  const sender = { mainFrame: frame }
  const { registerRecoveryIpc } = load('src/main/recoveryIpc.ts', {
    electron: { app: { getPath: () => directory }, dialog: { showErrorBox: assert.fail },
      ipcMain: { on: (k, f) => handlers.set(k, f), handle: (k, f) => handlers.set(k, f) } },
    '../shared/i18n': i18n, './locale': { getLocale: () => 'en' },
    './window': { getMainWindow: () => ({ webContents: sender }) }, './recoveryFiles': files
  })
  registerRecoveryIpc()
  const event = { sender, senderFrame: frame }
  let barrier
  const app = start({
    writeRecovery: changes => handlers.get('recovery:write')(event, changes),
    finishRecovery(changes) {
      barrier = new Promise(resolve => handlers.get('recovery:finish')({
        ...event, set returnValue(value) { resolve(value) }
      }, changes))
      return [] // Electron's sendSync waits for returnValue in production.
    }
  })
  app.store.createTab(draft(null, 'pending'))
  const writing = app.recovery.persistRecovery()
  app.recovery.finishRecovery(true)
  assert.deepEqual(Array.from(await barrier), [])
  await writing
  const result = await files.listDrafts(profile, null)
  assert.deepEqual(Array.from(result.records, record => record.id), [unknown.id])
  await assert.rejects(handlers.get('recovery:list')({ sender, senderFrame: {} }, null), /restricted/)
})
