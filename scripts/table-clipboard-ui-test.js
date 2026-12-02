// Run with the project's Electron executable against the current out/ renderer.
// The hidden window uses a private profile and an in-memory IPC clipboard.
const { app, BrowserWindow, ipcMain } = require('electron')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const root = path.resolve(__dirname, '..')
app.setPath('userData', process.env.INKDOWN_TABLE_PROFILE || fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-table-')))
process.env.INKDOWN_NO_SESSION_RESTORE = '1'
process.env.INKDOWN_NO_SESSION_PERSIST = '1'

let copied, decline = false
ipcMain.handle('clipboard:writeTable', (_event, rows, scope) => {
  copied = { rows, scope }
  return !decline
})
for (const channel of ['window:setTitle', 'i18n:setLocale', 'shortcuts:setOverrides', 'app:setAutoCheckUpdate',
  'app:takePendingFile', 'app:getUpdateStatus']) ipcMain.handle(channel, () => null)
ipcMain.handle('i18n:getLocale', () => 'zh-CN')

async function check() {
  const win = new BrowserWindow({ width: 1440, height: 900, show: false,
    webPreferences: { preload: path.join(root, 'out/preload/index.js'), backgroundThrottling: false } })
  await win.loadFile(path.join(root, 'out/renderer/index.html'))
  const run = (code) => win.webContents.executeJavaScript(code)
  async function until(code) {
    for (let i = 0; i < 100; i++) {
      if (await run('Boolean(' + code + ')')) return
      await new Promise(resolve => setTimeout(resolve, 35))
    }
    throw Error('Timed out: ' + code)
  }
  const editor = '.editor-scroll .mu-table-inner'
  const preview = '.split-preview-body table'
  const command = id => run('window.__inkdownCommands.execute(' + JSON.stringify(id) + ')')
  const rightClick = selector => run('document.querySelector(' + JSON.stringify(selector) +
    ').dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true,clientX:500,clientY:300}))')
  const button = id => '.editor-ctx [data-command="table:' + id + '"]'
  async function click(id, feedback) {
    await run('document.querySelector(' + JSON.stringify(button(id)) + ').click()')
    await until('document.querySelector(' + JSON.stringify('[data-feedback="tableCopy.' + feedback + '"]') + ')')
  }
  const markdown = '# Text\n\n| 名称 | 值 | 备注 |\n| --- | --- | --- |\n| **A** [B](#text) | =1+1 | left<br>right |\n| 001 | -12.5 | |'
  await until('window.__inkdownApp?.activeTab() && window.__inkdownMuya && window.__inkdownLoad')
  assert.equal(await run('window.__inkdownLoad(' + JSON.stringify(markdown) + ')'), true)
  async function exercise(view, table, header) {
    // Preview has a separate thead and tbody, so address the formatted cell by content.
    const formatted = table + ' strong'
    await until('document.querySelector(' + JSON.stringify(formatted) + ')')
    await run('getSelection().selectAllChildren(document.querySelector(' + JSON.stringify(formatted) + '))')
    const selection = await run('getSelection().toString()')
    assert.equal(await rightClick(formatted), false)
    assert.equal(await run('document.querySelector(' + JSON.stringify(button('copyCell')) + ').textContent.trim()'), header)
    await click('copyCell', 'copiedCell')
    assert.equal(copied.scope, 'cell')
    assert.equal(copied.rows[0][0].text, 'A B')
    assert.equal(await run('getSelection().toString()'), selection)
    await rightClick(formatted)
    await click('copyExcel', 'copiedTable')
    assert.equal(copied.scope, 'table')
    assert.deepEqual(copied.rows.map(row => row.map(cell => cell.text)),
      [['名称', '值', '备注'], ['A B', '=1+1', 'left\nright'], ['001', '-12.5', '']])
    assert.ok(copied.rows[0].every(cell => cell.header))
    assert.ok(copied.rows[1].every(cell => !cell.header))
    assert.equal(await run('window.__inkdownApp.activeTab().content'), markdown)
    console.log('PASS', view)
  }
  await exercise('WYSIWYG', editor, '复制单元格值')
  await rightClick('.editor-scroll h1')
  assert.equal(await run('!!document.querySelector(".editor-ctx") && !document.querySelector("[data-command^=\\"table:\\"]")'), true)
  await run('window.__inkdownCtxMenu.close()')
  await command('view:toggleReading')
  await exercise('Reading, single page', editor, '复制单元格值')
  await command('view:toggleColumns')
  await until('document.querySelector(".editor-scroll.is-columns")')
  await exercise('Reading, two pages', editor, '复制单元格值')
  await run('window.__inkdownI18n.setAppLocale("en")')
  await command('view:toggleSplit')
  await exercise('Source preview', preview, 'Copy cell value')
  decline = true
  await rightClick(preview + ' th')
  await click('copyExcel', 'failed')
  assert.equal(await run('document.querySelector("[data-feedback]").textContent.trim()'), 'Could not copy. Please try again.')
  assert.equal(await rightClick('.split-preview-body h1'), true)
  assert.equal(await rightClick('textarea.source-editor'), true)
  await command('view:toggleSource')
  assert.equal(await rightClick('textarea.source-editor'), true)
  assert.equal(await run('!!document.querySelector(".editor-ctx")'), false)
  console.log('PASS plain prose, source textarea, selected text and clipboard failure')
}
const timer = setTimeout(() => { console.error('Table UI test timed out'); app.exit(1) }, 45000)
app.whenReady().then(check).then(() => { clearTimeout(timer); app.exit(0) }, error => {
  clearTimeout(timer)
  console.error(error)
  app.exit(1)
})
