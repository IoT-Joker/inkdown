// Verify the file watcher, preload bridge and comparison dialog against a disposable file.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { spawn } = require('node:child_process')
const root = process.env.INKDOWN_DIFF_ROOT || path.resolve(__dirname, '..')
const delay = ms => new Promise(resolve => setTimeout(resolve, ms))

function launch() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-file-diff-'))
  const fixture = path.join(dir, '适配记录.md')
  const common = Array.from({length: 60}, (_, i) => '相同参数 ' + i)
  fs.writeFileSync(fixture, ['# 参数记录', ...common, '原始参数'].join('\n'))
  const runner = path.join(dir, 'runner.cjs')
  fs.copyFileSync(__filename, runner)
  const env = { ...process.env, INKDOWN_DIFF_ROOT: root, INKDOWN_DIFF_FILE: fixture,
    INKDOWN_NO_SESSION_PERSIST: '1', INKDOWN_NO_SESSION_RESTORE: '1' }
  delete env.ELECTRON_RUN_AS_NODE
  const child = spawn(require('electron'), [runner, fixture, '--user-data-dir=' + path.join(dir, 'profile')],
    {cwd: root, env, stdio: 'inherit', windowsHide: true})
  const timeout = setTimeout(() => child.kill(), 60000)
  child.on('error', error => { clearTimeout(timeout); console.error(error); process.exitCode = 1 })
  child.on('exit', code => { clearTimeout(timeout); process.exitCode = code ?? 1 })
}

async function verify() {
  const { app, BrowserWindow, dialog, session } = require('electron')
  app.on('browser-window-created', (_, win) => { win.show = () => {}; win.webContents.setBackgroundThrottling(false) })
  app.whenReady().then(() => session.defaultSession.webRequest.onBeforeRequest(
    {urls: ['https://*/*', 'http://*/*']}, (_, done) => done({cancel: true})))
  require(path.join(root, 'out/main/index.js'))
  await app.whenReady()
  const file = process.env.INKDOWN_DIFF_FILE
  const initial = fs.readFileSync(file, 'utf8')
  const draft = initial.replace('原始参数', '未保存的参数')
  const disk = initial.replace('原始参数', '磁盘新参数')
  let win
  const evaluate = (fn, ...args) => win.webContents.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')')
  const until = async (fn, description) => {
    for (let i = 0; i < 160; i++) {
      win = BrowserWindow.getAllWindows()[0]
      if (win && await evaluate(fn).catch(() => false)) return
      await delay(40)
    }
    const state = win ? await evaluate(() => ({ ready: document.readyState, title: document.title, active: window.__inkdownApp?.activeTab()?.title, notice: document.querySelector('.notice-text')?.textContent })).catch(() => null) : null
    throw Error(description + ' ' + JSON.stringify(state))
  }
  await until(() => !!window.__inkdownApp?.activeTab()?.filePath && !!window.__inkdownMuya, 'file did not open')
  await evaluate(async (text, file) => {
    window.__inkdownApp.settings().autoSave = false
    await window.inkdown.watch(file)
    document.querySelector('.view-source').click()
    await new Promise(resolve => requestAnimationFrame(resolve))
    const source = document.querySelector('.source-editor')
    source.value = text
    source.dispatchEvent(new Event('input', {bubbles: true}))
  }, draft, file)
  fs.writeFileSync(file, disk)
  await until(() => !!document.querySelector('.compare-file'), 'external change notification missing')
  await evaluate(() => {
    const button = document.querySelector('.compare-file')
    button.focus()
    button.click()
  })
  await until(() => {
    const modal = document.querySelector('dialog[open], [role=dialog]')
    return modal?.textContent.includes('未保存的参数') && modal.textContent.includes('磁盘新参数')
  }, 'dialog did not compare the draft to the changed file')
  assert.equal(await evaluate(() => window.__inkdownApp.activeTab().content), draft)
  assert.equal(await evaluate(() => window.__inkdownApp.activeTab().savedContent), initial)
  assert.equal(fs.readFileSync(file, 'utf8'), disk)
  console.log('PASS external change opens a read-only comparison with the current unsaved draft')
  await until(() => !!document.querySelector('.file-diff-fold[aria-expanded="false"]'), 'unchanged context is not folded')
  await evaluate(() => document.querySelector('.file-diff-fold').click())
  await until(() => [...document.querySelectorAll('.file-diff-row code')].some(el => el.textContent === '相同参数 25'), 'expanded block did not reveal its middle line')
  await evaluate(() => document.querySelector('.file-diff-fold').click())
  await until(() => ![...document.querySelectorAll('.file-diff-row code')].some(el => el.textContent === '相同参数 25'), 'collapse did not hide the unchanged context')
  if (process.env.INKDOWN_DIFF_IMAGE) {
    // A minimized/hidden Chromium surface can still hold the startup frame.
    win.setOpacity(0)
    win.showInactive()
    win.webContents.invalidate()
    await delay(250)
    fs.writeFileSync(process.env.INKDOWN_DIFF_IMAGE, (await win.webContents.capturePage()).toPNG())
  }
  fs.writeFileSync(file, disk.replace('磁盘新参数', '第二次写入'))
  await until(() => !!document.querySelector('.file-diff-refresh'), 'changed snapshot has no refresh action')
  await evaluate(() => document.querySelector('.file-diff-refresh').click())
  await until(() => document.querySelector('dialog[open], [role=dialog]')?.textContent.includes('第二次写入'), 'snapshot did not refresh')
  await evaluate(() => {
    const modal = document.querySelector('dialog[open], [role=dialog]')
    modal.querySelector('button').focus()
  })
  win.webContents.sendInputEvent({type: 'keyDown', keyCode: 'Escape'})
  win.webContents.sendInputEvent({type: 'keyUp', keyCode: 'Escape'})
  await until(() => !document.querySelector('dialog[open], [role=dialog]'), 'Escape did not dismiss comparison')
  assert.equal(await evaluate(() => window.__inkdownApp.activeTab().content), draft)
  assert.ok(await evaluate(() => document.activeElement === document.querySelector('.compare-file')))
  console.log('PASS refresh picks up a second change; Escape keeps the draft and notice')
  const copy = path.join(path.dirname(file), '本地副本.md')
  dialog.showSaveDialog = async () => ({canceled: false, filePath: copy})
  await evaluate(() => [...document.querySelectorAll('.notice-bar button')].find(b => b.textContent.includes('副本')).click())
  await until(() => document.querySelector('.notice-text')?.textContent.includes('本地副本.md'), 'save copy did not finish')
  assert.equal(fs.readFileSync(copy, 'utf8').replace(/\r\n/g, '\n'), draft)
  dialog.showMessageBox = async () => ({response: 0})
  await evaluate(() => [...document.querySelectorAll('.notice-bar button')].find(b => /重新加载|重新载入/.test(b.textContent)).click())
  await until(() => window.__inkdownApp.activeTab().content.includes('第二次写入') && !document.querySelector('.compare-file'), 'explicit reload failed')
  console.log('PASS Save a Copy preserves the draft; explicit Reload reads the latest disk version')
  app.exit(0)
}

if (process.versions.electron) verify().catch(error => { console.error(error); require('electron').app.exit(1) })
else launch()
