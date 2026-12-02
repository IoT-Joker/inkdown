const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')

const root = path.resolve(__dirname, '..')
function load(file, imports = {}) {
  const source = fs.readFileSync(path.join(root, file), 'utf8')
  const js = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText
  const exports = {}
  vm.runInThisContext('(function(require, exports){' + js + '\n})')(
    id => id.startsWith('node:') ? require(id) : imports[id], exports)
  return exports
}

const shared = load('src/shared/tableClipboard.ts')
const formats = (matrix, scope = 'table') => shared.tableClipboardFormats(
  matrix.map((row, i) => row.map(text => ({ text, header: i === 0 }))), scope)

test('copy cell value preserves the exact plain text even for formula-like or multiline values', () => {
  for (const value of ['=1+1', '+ABC', '  "a"\t \n"b"  ', '', '00123', ' @x', "'001"]) {
    assert.equal(formats([[value]], 'cell').text, value)
  }
})

test('TSV keeps empty cells, padding, multiline fields, tabs and embedded quotes', () => {
  const result = formats([[' 姓名 ', '', '备注'], ['', 'a\tb\n"c"', ''], ['', '', '']])
  assert.equal(result.text, ' 姓名 \t\t备注\r\n\t"a\tb\n""c"""\t\r\n\t\t')
})

test('formula guards are per TSV field and rich text retains the original value', () => {
  for (const value of ['=1+1', '+ABC', '-1+2', '@X', '  =1', '\u200b+ABC', '＝1+1', '＠A']) {
    const { text, html } = formats([[value]])
    assert.equal(text, "'" + value)
    assert.ok(html.includes('x:str="\'' + value + '"'))
    assert.ok(html.includes(value.trimStart() + '</th>'))
  }
  assert.equal(formats([['\t=1']]).text, '"\'\t=1"')
  assert.equal(formats([['x"\t=1']]).text, '"x""\t=1"')
})

test('Excel HTML fragments protect significant spaces even without an outer Office document', () => {
  const { html } = formats([['  a   b  ', 'x y', ' z\n q ']])
  const run = length => '<span style="mso-spacerun:yes">' + '&nbsp;'.repeat(length) + '</span>'
  assert.ok(html.includes(run(2) + 'a' + run(3) + 'b' + run(2)))
  assert.ok(html.includes('>x y</th>'))
  assert.ok(html.includes(run(1) + 'z<br style="mso-data-placement:same-cell">' + run(1) + 'q' + run(1)))
})

test('only unpadded plain decimals within Excel precision are numeric', () => {
  for (const number of ['0', '12', '-12', '0.25', '-0.75', '12.50', '123456789012345']) {
    const result = formats([[number]])
    assert.match(result.html, /<th x:num="/)
    assert.equal(result.text, number)
  }
  for (const literal of ['00123', '-002', '1234567890123456', '5/6', '1e5', ' 12 ', '+12']) {
    assert.match(formats([[literal]]).html, /<th x:str="/)
  }
})

test('HTML carries typed, escaped values and same-cell breaks without source elements', () => {
  const { html } = formats([['header', ''], [' \t "a" <br>\n', '<a href="x">&data</a>']])
  assert.equal((html.match(/<tr>/g) || []).length, 2)
  assert.equal((html.match(/<th\b/g) || []).length, 2)
  assert.equal((html.match(/<td\b/g) || []).length, 2)
  assert.ok(html.includes('x:str="\' &#9; &quot;a&quot; &lt;br&gt;&#10;"'))
  assert.ok(html.includes('<br style="mso-data-placement:same-cell">'))
  assert.ok(!html.includes('<a '))
  assert.ok(html.includes('&lt;a href=&quot;x&quot;&gt;&amp;data&lt;/a&gt;'))
})

test('preload and IPC write both formats together and detect a dropped or invalid write', async () => {
  const handlers = new Map()
  let api, payload
  const clipboard = {
    write: value => { payload = value },
    readText: () => payload.text,
    readHTML: () => '<meta charset="utf-8">' + payload.html
  }
  const electron = {
    ipcMain: { handle: (name, fn) => handlers.set(name, fn) },
    clipboard,
    ipcRenderer: { invoke: (name, ...args) => handlers.get(name)({}, ...args) },
    contextBridge: { exposeInMainWorld: (_, value) => { api = value } }
  }
  load('src/main/ipc.ts', {
    electron, '../shared/tableClipboard': shared,
    './window': { getMainWindow() {} },
    './recoveryIpc': { registerRecoveryIpc() {} },
    './exportPreviewIpc': { registerExportPreviewIpc() {} }
  }).registerIpc()
  load('src/preload/index.ts', { electron })
  const rows = [[{ text: '=1+1', header: false }]]
  assert.equal(await api.writeClipboardTable(rows, 'cell'), true)
  assert.equal(payload.text, '=1+1')
  assert.match(payload.html, /x:str=/)
  assert.equal(await api.writeClipboardTable([[{ text: '', header: false }]], 'cell'), true)
  assert.equal(payload.text, '')
  clipboard.write = () => {}
  assert.equal(await api.writeClipboardTable(rows, 'table'), false)
  assert.equal(await api.writeClipboardTable([], 'cell'), false)
})
