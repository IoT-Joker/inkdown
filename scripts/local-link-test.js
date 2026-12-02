const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { test } = require('node:test')
const ts = require('typescript')
const root = path.resolve(__dirname, '..')

function load(file, dependencies = {}) {
  const code = ts.transpileModule(fs.readFileSync(path.join(root, file), 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const exports = {}
  new Function('require', 'exports', code)(name => {
    if (Object.hasOwn(dependencies, name)) return dependencies[name]
    if (name.startsWith('node:')) return require(name)
    throw Error('Unexpected dependency: ' + name)
  }, exports)
  return exports
}

const policy = load('src/shared/localLink.ts')
const { readingLinkTarget } = load('src/renderer/src/editor/reading.ts', { '../../../shared/localLink': policy })
const base = 'E:/docs #1/guide/start.md'

test('relative links resolve against their owning document with one URL decode', () => {
  assert.deepEqual(readingLinkTarget('../src/motor%20%231.H', base),
    { kind: 'source', path: 'E:/docs #1/src/motor #1.H', fragment: '' })
  assert.deepEqual(readingLinkTarget('../guide.md#part-2', base),
    { kind: 'document', path: 'E:/docs #1/guide.md', fragment: '#part-2' })
  assert.equal(readingLinkTarget('..%5Csrc%5Cmotor.h', base).path, 'E:/docs #1/src/motor.h')
  assert.equal(readingLinkTarget('%5c%5c.%5cpipe%5cdevice.h', base), null)
  assert.equal(readingLinkTarget('literal%2520.c', '/docs/a.md').path, '/docs/literal%20.c')
  assert.equal(readingLinkTarget('src/a.h', null), null)
})

test('absolute paths work without a saved document; web, mail and fragments keep their routes', () => {
  for (const href of ['D:/src/motor.c', 'D:\\src\\motor.c', 'file:///D:/src/motor.c', '/D:/src/motor.c'])
    assert.deepEqual(readingLinkTarget(href, null), { kind: 'source', path: 'D:/src/motor.c', fragment: '' })
  for (const href of ['http://example.test', 'https://example.test/x.md', 'mailto:me@example.test'])
    assert.deepEqual(readingLinkTarget(href, base), { kind: 'external', href })
  assert.deepEqual(readingLinkTarget('#%E7%AB%A0', null), { kind: 'fragment', href: '#%E7%AB%A0' })
})

test('rejects programs, script protocols, shortcuts, remote shares, devices and streams', () => {
  for (const href of ['tool.exe', 'tool.c.cmd', 'script.ps1', 'runner.js', 'x.desktop', 'x.url', 'x.lnk',
    'javascript:alert(1)', 'data:text/plain,x.c', 'shell:appsFolder', 'file://server/share/a.c',
    '//server/a.c', '\\\\?\\C:\\a.c', '\\\\.\\pipe\\a.c', 'NUL.c', 'COM1.h', 'com%C2%B2.h',
    'conin$.h', 'docs/aux .h', 'a.exe%3Astream.c', 'a%00.h', 'a%2Fdir.h', 'a.h.',
    'dir%20/a.h', '%2f%2fserver/share/a.h', '/dev/fd/1.c', '../a%c0.h'])
    assert.equal(readingLinkTarget(href, href.startsWith('/dev/') ? '/docs/a.md' : base), null, href)
})

function mainLinkHandler(openPath, files = fs.promises) {
  const sender = { mainFrame: {} }, event = { sender, senderFrame: sender.mainFrame }
  const handlers = new Map()
  const { registerIpc } = load('src/main/ipc.ts', {
    electron: { shell: { openPath }, ipcMain: { handle: (key, fn) => handlers.set(key, fn) } },
    'node:fs': { ...fs, promises: files }, '../shared/localLink': policy,
    '../shared/tableClipboard': load('src/shared/tableClipboard.ts'),
    './window': { getMainWindow: () => ({ webContents: sender }) },
    './exportPreviewIpc': { registerExportPreviewIpc() {} }, './recoveryIpc': { registerRecoveryIpc() {} },
    './locale': {}, './menu': {}, './fileAssociation': {}, './folderSearch': {}, './updater': {},
    './exportWindow': {}, '../shared/i18n': {}
  })
  registerIpc()
  return (file, origin = event) => handlers.get('shell:openLocalLink')(origin, file)
}

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(process.env.INKDOWN_LINK_TEST_TMP || os.tmpdir(), 'local-links-'))
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('main returns canonical Markdown and opens a real source file through its association once', async t => {
  const dir = fixture(t), md = path.join(dir, 'guide.md'), header = path.join(dir, 'motor.h')
  fs.writeFileSync(md, '# Guide')
  fs.writeFileSync(header, 'int motor(void);')
  const opened = []
  const follow = mainLinkHandler(async file => { opened.push(file); return '' })
  assert.equal(await follow(md), await fs.promises.realpath(md))
  assert.equal(await follow(header), null)
  assert.deepEqual(opened, [await fs.promises.realpath(header)])
})

test('main rejects missing files, directories, unsupported types and foreign frames before dispatch', async t => {
  const dir = fixture(t), folder = path.join(dir, 'folder.c'), shortcut = path.join(dir, 'fake.lnk')
  fs.mkdirSync(folder)
  fs.writeFileSync(shortcut, 'fixture')
  let opened = 0
  const follow = mainLinkHandler(async () => { opened++; return '' })
  for (const file of [folder, shortcut, path.join(dir, 'missing.h'), 'relative.c', '//host/share/motor.h',
    '\\\\?\\GLOBALROOT\\Device\\drive\\motor.h', 'C:\\NUL.c', 'C:\\bad.exe:stream.c', 'javascript:a.h', 5])
    await assert.rejects(follow(file))
  await assert.rejects(follow(folder, { sender: {}, senderFrame: {} }), /editor window/)
  assert.equal(opened, 0)
})

test('main rechecks the resolved type and regular-file status, and propagates OS association failures', async t => {
  const dir = fixture(t), header = path.join(dir, 'driver.h')
  fs.writeFileSync(header, 'int driver(void);')
  let opened = 0
  const dispatch = async () => { opened++; return 'No associated editor' }
  for (const real of ['C:/helper.exe', '//host/share/driver.h', 'C:/guide.md']) {
    const redirected = mainLinkHandler(dispatch, { realpath: async () => real })
    await assert.rejects(redirected(header), /Unsupported/)
  }
  const special = mainLinkHandler(dispatch, { realpath: async () => header, lstat: async () => ({ isFile: () => false }) })
  await assert.rejects(special(header), /regular file/)
  assert.equal(opened, 0)
  await assert.rejects(mainLinkHandler(dispatch)(header), /No associated editor/)
  assert.equal(opened, 1)
})

function hostHarness(split = false) {
  const file = 'src/renderer/src/components/EditorHost.vue'
  const vue = fs.readFileSync(path.join(root, file), 'utf8').split('<script setup lang="ts">')[1].split('</script>')[0]
  const ast = ts.createSourceFile(file, vue, ts.ScriptTarget.Latest, true)
  const fn = ast.statements.find(s => ts.isFunctionDeclaration(s) && s.name?.text === 'openReadingLink').getText(ast)
  const state = {}, calls = [], session = { id: 'owner' }, activeTab = { value: { id: session.id, filePath: base } }
  const inkdown = {
    openExternal: async url => { calls.push(['external', url]) },
    openLocalLink: async file => {
      calls.push(['local', file])
      if (file.endsWith('missing.h')) throw Error('missing')
      return file.endsWith('.md') ? file : null
    }
  }
  const bindings = {
    activeTab, currentSession: session, isSplit: { value: split }, isReading: { value: false }, readingLinkTarget,
    state, window: { inkdown }, t: key => key,
    navigateDocumentLink: async (...args) => { calls.push(['navigate', ...args]) }
  }
  const js = ts.transpileModule(fn, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText
  const follow = new Function(...Object.keys(bindings), js + '\nreturn openReadingLink')(...Object.values(bindings))
  return { follow, session, state, calls, activeTab }
}

test('editable and split links delegate checked Markdown with the correct session; sources never create tabs', async () => {
  for (const split of [false, true]) {
    const { follow, session, calls } = hostHarness(split)
    const owner = split ? null : session
    await follow(owner, 'chapter.md#here')
    await follow(owner, 'motor.c')
    await follow(owner, 'https://example.test')
    assert.deepEqual(calls, [
      ['local', 'E:/docs #1/guide/chapter.md'], ['navigate', owner, 'E:/docs #1/guide/chapter.md', '#here'],
      ['local', 'E:/docs #1/guide/motor.c'], ['external', 'https://example.test']
    ])
  }
})

test('missing feedback contains the resolved path; a suspended or stale session cannot navigate', async () => {
  const { follow, session, state, calls, activeTab } = hostHarness()
  await follow(session, 'missing.h')
  assert.ok(state.notice.text.includes('E:/docs #1/guide/missing.h'))
  calls.length = 0
  await follow({ id: 'other' }, 'other.md')
  const pending = follow(session, 'chapter.md')
  activeTab.value = { id: 'other', filePath: base }
  await pending
  assert.deepEqual(calls, [['local', 'E:/docs #1/guide/chapter.md']])
})
