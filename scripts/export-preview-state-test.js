const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const { EventEmitter } = require('node:events')
const ts = require('typescript')
const root = path.resolve(__dirname, '..')
const testDir = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'inkdown-preview-state-'))
require('node:test').after(() => fs.rmSync(testDir, { recursive: true, force: true }))
const compiled = new Map()

function load(file, requireModule, globals = {}) {
  if (!compiled.has(file)) {
    compiled.set(file, ts.transpileModule(fs.readFileSync(path.join(root, file), 'utf8'), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
    }).outputText)
  }
  const exports = {}
  vm.runInNewContext(compiled.get(file), { exports, require: requireModule, console, ...globals })
  return exports
}
const tick = () => new Promise(resolve => setImmediate(resolve))
function deferred() {
  let resolve, reject
  const promise = new Promise((yes, no) => { resolve = yes; reject = no })
  return { promise, resolve, reject }
}

function setup() {
  const options = load('src/shared/exportOptions.ts', require)
  const handlers = new Map(), timers = new Map(), stored = {}
  const pending = [], paints = [], writes = [], dialogs = [], pageRequests = []
  const sender = Object.assign(new EventEmitter(), { isDestroyed: () => false, mainFrame: {} })
  const event = { sender, senderFrame: sender.mainFrame }
  let tab = { id: 'a', title: 'A', filePath: 'A.md', content: '# A' }
  let failRender = false, failSave = false, failPage = false, dialogGate, paintGate, serial = 0
  const target = path.join(testDir, require('node:crypto').randomUUID() + '.pdf')
  let bridge
  const electron = {
    ipcMain: { handle: (name, fn) => handlers.set(name, fn) },
    ipcRenderer: { invoke: async (name, ...args) => {
      if (name === 'app:previewExportPage') pageRequests.push(args)
      return handlers.get(name)(event, ...args)
    } },
    contextBridge: { exposeInMainWorld: (_name, api) => { bridge = api } },
    dialog: { showSaveDialog: async (_win, input) => {
      dialogs.push(input)
      return dialogGate ? dialogGate.promise : { filePath: target }
    } }
  }
  const printer = {
    previewHtmlPdf(html, options) {
      const job = deferred()
      pending.push({ html, options, ...job })
      return job.promise
    },
    async previewPdfPage(pdf, page) {
      paints.push({ pdf, page })
      if (failPage) { failPage = false; throw Error('temporary page failure') }
      if (paintGate) await paintGate.promise
      return { image: 'data:image/png;base64,' + pdf.at(-1) + '-' + page, pageCount: 3, page }
    },
    async releasePdfPreview() {}
  }
  const mainRequire = name => {
    if (name === 'electron') return electron
    if (name === './exportWindow') return printer
    if (name.endsWith('/exportOptions')) return options
    if (name === 'node:fs/promises') return {
      ...fs.promises,
      async open(file, flags) {
        const handle = await fs.promises.open(file, flags)
        return {
          async writeFile(bytes) {
            if (failSave) { failSave = false; await handle.writeFile('partial'); throw Error('write failed') }
            await handle.writeFile(bytes)
            writes.push({ file, bytes })
          },
          close: () => handle.close()
        }
      }
    }
    return require(name)
  }
  load('src/main/exportPreviewIpc.ts', mainRequire).registerExportPreviewIpc(() => ({ webContents: sender }))
  load('src/preload/index.ts', mainRequire, { process })
  const rendererRequire = name => {
    if (name === 'vue') return { reactive: x => x }
    if (name.endsWith('/exportOptions')) return options
    if (name.endsWith('/i18n')) return { translate: (_lang, key) => key }
    if (name.endsWith('/i18nExport')) return {}
    if (name === './useI18n') return { currentLocale: { value: 'en' } }
    if (name === './useFile') return { baseName: path.basename }
    if (name === '../store') return { getActiveTab: () => tab, settings: {} }
    if (name === '@muyajs/core') return {
      MarkdownToHtml: class {
        constructor(md) { this.md = md }
        async generate() { if (failRender) throw Error('renderer offline'); return '<article>' + this.md + '</article>' }
      },
      renderToStaticHTML: md => md
    }
    throw Error(name)
  }
  const api = load('src/renderer/src/composables/useExport.ts', rendererRequire, {
    window: { __inkdownMuya: {}, inkdown: bridge },
    localStorage: { getItem: key => stored[key], setItem: (key, value) => { stored[key] = value } },
    setTimeout(fn) { timers.set(++serial, fn); return serial }, clearTimeout: id => timers.delete(id)
  })
  return {
    api, bridge, sender, handlers, event, target, pending, paints, writes, dialogs, pageRequests,
    defaults: options.DEFAULT_EXPORT_OPTIONS, setTab: value => { tab = value },
    setFail: () => { failRender = true }, setSaveFail: () => { failSave = true },
    failPage: () => { failPage = true }, saves: () => writes.length, pageCalls: () => paints.length,
    holdDialog: () => (dialogGate = deferred()), holdPage: () => (paintGate = deferred()),
    async flush() { for (const [id, fn] of timers) { timers.delete(id); fn() } await tick() },
    async finish(index = 0, issues = []) {
      const pdf = Buffer.from('%PDF-1.7\nlayout-' + index)
      pending[index].resolve({ pdf, issues })
      await tick()
      return pdf
    }
  }
}

async function opened() {
  const h = setup()
  const done = h.api.exportPdf()
  await tick()
  const pdf = await h.finish()
  return { h, done, pdf, state: h.api.exportPreview }
}

test('opening freezes the Markdown and cancelling writes nothing', async () => {
  const h = setup(), done = h.api.exportPdf()
  h.setTab({ id: 'b', title: 'B', content: '# B' })
  await tick()
  assert.match(h.pending[0].html, /# A/)
  assert.equal(h.api.exportPreview.title, 'A')
  await h.finish()
  h.api.closeExportPreview()
  assert.equal(await done, false)
  assert.equal(h.saves(), 0)
})

test('only the latest pending layout prints and becomes visible', async () => {
  const h = setup()
  void h.api.exportPdf()
  await tick()
  for (const pageSize of ['A5', 'Letter']) {
    h.api.updateExportOptions({ ...h.defaults, pageSize })
    await h.flush()
  }
  assert.equal(h.pending.length, 1)
  await h.finish(0)
  assert.equal(h.pending.length, 2)
  assert.equal(h.pending[1].options.pageSize, 'Letter')
  await h.finish(1)
  assert.equal(h.api.exportPreview.imageReady, true)
  assert.equal(h.pageCalls(), 1)
})

test('an old print cannot repaint a reopened dialog', async () => {
  const h = setup(), old = h.api.exportPdf()
  await tick()
  h.api.closeExportPreview()
  assert.equal(await old, false)
  h.setTab({ id: 'b', title: 'B', filePath: 'B.md', content: '# B' })
  void h.api.exportPdf()
  await tick()
  await h.finish(0)
  assert.equal(h.api.exportPreview.pageImage, '')
  await h.finish(1)
  assert.equal(h.api.exportPreview.title, 'B')
  assert.equal(h.api.exportPreview.imageReady, true)
})

test('PDF dialog writes exactly the preview bytes after one print with resource issues', async () => {
  const h = setup(), done = h.api.exportPdf()
  await tick()
  const pdf = await h.finish(0, [{ kind: 'image', source: 'absent.png', message: 'Missing' }])
  await h.api.saveExportPreview()
  assert.equal(await done, true)
  assert.equal(h.pending.length, 1)
  assert.equal(h.dialogs[0].defaultPath, 'A.pdf')
  assert.deepEqual(Array.from(h.dialogs[0].filters[0].extensions), ['pdf'])
  assert.equal(h.writes[0].bytes, pdf)
  assert.deepEqual(fs.readFileSync(h.target), pdf)
})

test('cancelling Save As leaves the preview ready and an existing file untouched', async () => {
  const { h, state } = await opened()
  fs.writeFileSync(h.target, 'previous export')
  const gate = h.holdDialog(), save = h.api.saveExportPreview()
  gate.resolve({ canceled: true })
  await save
  assert.equal(state.imageReady && state.visible, true)
  assert.equal(state.error, '')
  assert.equal(fs.readFileSync(h.target, 'utf8'), 'previous export')
  assert.equal(h.saves(), 0)
})

test('renderer fallback remains visible in the preflight issues', async () => {
  const h = setup()
  h.setFail()
  void h.api.exportPdf()
  await tick()
  await h.finish()
  assert(h.api.exportPreview.issues.some(x => x.kind === 'fallback'))
})

test('Retry after a write error saves the same preview', async () => {
  const { h, done, pdf, state } = await opened()
  fs.writeFileSync(h.target, 'previous export')
  h.setSaveFail()
  await h.api.saveExportPreview()
  assert.equal(fs.readFileSync(h.target, 'utf8'), 'previous export')
  assert(state.visible && state.error)
  await h.api.retryExportPreview()
  assert.equal(await done, true)
  assert.equal(h.writes[0].bytes, pdf)
  assert.equal(h.pending.length, 1)
})

test('Retry requests the failed page and never sends PDF bytes to the renderer', async () => {
  const { h, state } = await opened()
  h.failPage()
  await h.api.showExportPage(2)
  assert(state.error)
  assert.equal(state.page, 1)
  await h.api.retryExportPreview()
  assert.equal(state.error, '')
  assert.equal(state.page, 2)
  assert.deepEqual(h.pageRequests.map(([session, layout, page]) => [typeof session, typeof layout, page]), [
    ['string', 'string', 1], ['string', 'string', 2], ['string', 'string', 2]
  ])
  assert.equal(h.pending.length, 1)
})

test('unchanged settings and cached pages reuse the original render', async () => {
  const { h, state } = await opened()
  h.api.updateExportOptions({ ...h.defaults })
  await h.flush()
  for (const page of [2, 1, 2]) await h.api.showExportPage(page)
  assert.equal(h.pending.length, 1)
  assert.equal(h.pageCalls(), 2)
  assert.equal(state.pageBusy, false)
})

test('returning to a cached layout bypasses an obsolete print and restores its savable bytes', async () => {
  const { h, state, pdf } = await opened()
  const image = state.pageImage
  h.api.updateExportOptions({ ...h.defaults, fontSize: 14 })
  await h.flush()
  assert.equal(state.pageImage, image)
  assert.equal(state.phase, 'previewing')
  assert.equal(h.pending.length, 2)
  h.api.updateExportOptions(h.defaults)
  await h.flush()
  assert.equal(state.imageReady, true)
  assert.equal(h.pageCalls(), 1)
  await h.finish(1)
  await h.api.saveExportPreview()
  assert.equal(h.writes[0].bytes, pdf)
  assert.equal(h.pending.length, 2)
})

test('a previous image cannot authorize saving a failed layout', async () => {
  const { h, state } = await opened()
  const old = state.pageImage
  h.api.updateExportOptions({ ...h.defaults, fontSize: 14 })
  await h.flush()
  h.failPage()
  await h.finish(1)
  assert.equal(state.pageImage, old)
  assert.equal(state.imageReady, false)
  await h.api.saveExportPreview()
  assert.equal(h.saves(), 0)
  await h.api.retryExportPreview()
  assert.equal(state.imageReady, true)
  assert.notEqual(state.pageImage, old)
})

test('release is scoped to the session and foreign frames cannot render, save or release', async () => {
  const { h } = await opened()
  const [session, layout] = h.pageRequests[0]
  for (const event of [{ ...h.event, senderFrame: {} }, { sender: {}, senderFrame: {} }]) {
    for (const name of ['previewExportPage', 'saveExportPreview', 'releaseExportPreview']) {
      await assert.rejects(async () => h.handlers.get('app:' + name)(event, session, layout, 1), /active editor/)
    }
  }
  await assert.rejects(h.bridge.saveExportPreview(session, Buffer.from('%PDF-fake'), 'fake.pdf'), /layout changed/)
  assert.equal(h.dialogs.length, 0)
  await h.bridge.releaseExportPreview('older session')
  assert.equal((await h.bridge.previewExportPage(session, layout, 1)).page, 1)
  const gate = h.holdDialog(), saving = h.bridge.saveExportPreview(session, layout, 'original.pdf')
  h.sender.emit('destroyed')
  gate.resolve({ filePath: 'stale.pdf' })
  await assert.rejects(saving, /released|cancelled/)
  await assert.rejects(h.bridge.previewExportPage(session, layout, 1), /released|cancelled/)
  assert.equal(h.writes.length, 0)
})

test('layout changes invalidate pending page and Save As results even when the same layout is restored', async () => {
  const { h } = await opened()
  const [session, layout] = h.pageRequests[0]
  const dialog = h.holdDialog(), paint = h.holdPage()
  const page = h.bridge.previewExportPage(session, layout, 3)
  const saving = h.bridge.saveExportPreview(session, layout, 'old.pdf')
  const other = h.bridge.previewExport(session, { ...h.defaults, fontSize: 15 })
  await tick()
  await h.finish(1)
  await other
  await h.bridge.previewExport(session, h.defaults)
  dialog.resolve({ filePath: 'stale.pdf' })
  paint.resolve()
  await Promise.all([assert.rejects(page, /layout changed/), assert.rejects(saving, /layout changed/)])
  assert.equal(h.writes.length, 0)
})
