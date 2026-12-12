const assert = require('node:assert/strict')
const { EventEmitter, once } = require('node:events')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const test = require('node:test')
const { setTimeout: delay } = require('node:timers/promises')
const ts = require('typescript')

// Only replace Electron's IPC/window and unrelated main-process services.
// Both the save handler and the OS watcher operate on real disposable files.
const source = fs.readFileSync(path.join(__dirname, '../src/main/ipc.ts'), 'utf8')
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
})

async function fixture(t, fileOperations = fs.promises) {
  const dir = await fs.promises.mkdtemp(path.join(os.tmpdir(), 'inkdown-watch-'))
  const file = path.join(dir, '文档.md')
  const events = new EventEmitter()
  const received = []
  const sender = Object.assign(new EventEmitter(), { send(...args) {
    received.push(args)
    events.emit(...args)
  } })
  const handlers = new Map()
  const watchTargets = []
  const deps = {
    'node:fs': { ...fs, promises: fileOperations, watch(target, ...args) {
      watchTargets.push(target)
      return fs.watch(target, ...args)
    } },
    electron: { ipcMain: { handle: (name, handler) => handlers.set(name, handler) } },
    './window': { getMainWindow: () => ({ webContents: sender }) },
    './locale': { getLocale: () => 'en' },
    '../shared/i18n': { translate: (_locale, key) => key },
    './recoveryIpc': { registerRecoveryIpc() {} },
    './exportPreviewIpc': { registerExportPreviewIpc() {} }
  }
  const main = {}
  new Function('require', 'exports', outputText)(
    name => deps[name] ?? (name.startsWith('node:') ? require(name) : {}), main)
  main.registerIpc()
  t.after(async () => {
    main.closeAllWatchers()
    await fs.promises.rm(dir, { recursive: true, force: true })
  })
  const invoke = (name, ...args) => handlers.get(name)({ sender }, file, ...args)
  await fs.promises.writeFile(file, 'initial')
  assert.equal(await invoke('fs:watch'), true)

  async function expectChange(action) {
    const controller = new AbortController()
    const timeout = setTimeout(() => controller.abort(), 1500)
    try {
      const [[changed, mtime]] = await Promise.all([
        once(events, 'fs:fileChanged', { signal: controller.signal }), action()
      ])
      assert.equal(changed, file)
      assert.ok(Number.isFinite(mtime))
    } finally {
      clearTimeout(timeout)
      controller.abort()
    }
  }
  return { dir, file, invoke, expectChange, received, watchTargets, handlers }
}

test('two app saves and changes to siblings stay silent', async t => {
  const { dir, invoke, received, watchTargets } = await fixture(t)
  await invoke('fs:writeFile', 'first save')
  await invoke('fs:writeFile', 'second save')
  await fs.promises.writeFile(path.join(dir, 'other.md'), 'sibling')
  await delay(200)
  assert.deepEqual(received, [])
  assert.deepEqual(watchTargets, [fs.realpathSync.native(dir)])
})

test('same-length external rewrite immediately after app save is reported', async t => {
  const { file, invoke, expectChange } = await fixture(t)
  await invoke('fs:writeFile', 'inside')
  await expectChange(() => fs.promises.writeFile(file, 'beyond'))
})

test('a failed app rename leaves the original document watched', async t => {
  const denied = Object.assign(new Error('replacement denied'), { code: 'EPERM' })
  const { file, invoke, expectChange } = await fixture(t, {
    ...fs.promises, rename: async () => { throw denied }
  })
  await assert.rejects(invoke('fs:writeFile', 'not saved'), err => err === denied)
  assert.equal(await fs.promises.readFile(file, 'utf8'), 'initial')
  await expectChange(() => fs.promises.writeFile(file, 'external'))
})

test('external atomic replacement immediately after app save reaches IPC', async t => {
  const { dir, file, invoke, expectChange } = await fixture(t)
  const temp = path.join(dir, 'outside.tmp')
  await fs.promises.writeFile(temp, 'beyond')
  await invoke('fs:writeFile', 'inside')
  await expectChange(() => fs.promises.rename(temp, file))
})

test('external atomic replacement and a later in-place edit both reach IPC', async t => {
  const { dir, file, expectChange, received, invoke } = await fixture(t)
  const temp = path.join(dir, 'outside.tmp')
  await fs.promises.writeFile(temp, 'external replacement')
  await expectChange(() => fs.promises.rename(temp, file))
  await delay(150) // Drain duplicate native events from the replace.
  await expectChange(() => fs.promises.writeFile(file, 'next edit'))
  await invoke('fs:unwatch')
  received.length = 0
  await fs.promises.writeFile(file, 'after close')
  await delay(150)
  assert.deepEqual(received, [])
})

test('closing a second editor leaves the first watcher subscribed and only skips the writer', async t => {
  const { file, invoke, expectChange, received, handlers } = await fixture(t)
  const other = Object.assign(new EventEmitter(), { send: (...args) => other.emit(...args) })
  await handlers.get('fs:watch')({ sender: other }, file)
  const changed = once(other, 'fs:fileChanged', { signal: AbortSignal.timeout(2500) })
  await invoke('fs:writeFile', 'from first window')
  assert.equal((await changed)[0], file)
  assert.deepEqual(received, [])
  other.emit('destroyed')
  await expectChange(() => fs.promises.writeFile(file, 'external'))
})

test('concurrent saves from two windows cannot both replace the same version', async t => {
  const { file, invoke, handlers } = await fixture(t)
  const writes = await Promise.allSettled([
    invoke('fs:writeFile', 'one', 'initial'),
    handlers.get('fs:writeFile')({ sender: new EventEmitter() }, file, 'two', 'initial')
  ])
  assert.equal(writes.filter(r => r.status === 'fulfilled').length, 1)
  assert.match(writes.find(r => r.status === 'rejected').reason.message, /saveConflict/)
  const saved = await fs.promises.readFile(file, 'utf8')
  assert.equal(saved, writes[0].status === 'fulfilled' ? 'one' : 'two')
  await invoke('fs:writeFile', 'next', saved)
})
