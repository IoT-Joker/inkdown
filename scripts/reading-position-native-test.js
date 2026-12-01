// Run after the coordinated local build. Both launches use one new disposable profile.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { spawn } = require('node:child_process')
const root = process.env.INKDOWN_POSITION_ROOT || path.resolve(__dirname, '..')
const delay = ms => new Promise(resolve => setTimeout(resolve, ms))

async function run() {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'inkdown-resume-'))
  const file = path.join(directory, 'chapters.md')
  const link = path.join(directory, 'link.md')
  const section = name => '# ' + name + '\n\n' + Array.from({ length: 36 }, (_, i) => 'Paragraph ' + i + ' of ' + name + '.').join('\n\n') + '\n\n'
  fs.writeFileSync(file, ['Intro','Middle','Destination','Appendix'].map(section).join(''))
  fs.writeFileSync(link, '# Link\n\n[Go](chapters.md#destination)\n')
  const runner = path.join(directory, 'runner.cjs')
  fs.copyFileSync(__filename, runner)
  for (const phase of ['first','restart']) {
    if (phase === 'restart') fs.writeFileSync(file, section('Inserted') + fs.readFileSync(file,'utf8'))
    const env = { ...process.env }
    for (const key of Object.keys(env)) if (key.startsWith('INKDOWN_') || key === 'ELECTRON_RUN_AS_NODE') delete env[key]
    Object.assign(env, { INKDOWN_POSITION_ROOT: root, INKDOWN_POSITION_PHASE: phase,
      INKDOWN_POSITION_DIR: directory, INKDOWN_NO_SESSION_RESTORE: '1', INKDOWN_NO_SESSION_PERSIST: '1' })
    await new Promise((resolve, reject) => {
      const child = spawn(path.join(root,'node_modules/electron/dist/electron.exe'),
        [runner, file, '--user-data-dir=' + path.join(directory, 'profile')], { cwd: root, env, stdio: 'inherit', windowsHide: true })
      const timeout = setTimeout(() => { child.kill(); reject(Error('Timed out: ' + phase)) },60000)
      child.on('error', e => { clearTimeout(timeout); reject(e) })
      child.on('exit', code => { clearTimeout(timeout); code === 0 ? resolve() : reject(Error(phase + ' exited ' + code)) })
    })
    assert.ok(fs.existsSync(path.join(directory, phase + '.passed')), 'Native process did not finish its assertions')
  }
  console.log('PASS: reopen, anchor, independent file, unnamed draft, restart and two-page resume')
}

async function checkWindow() {
  const { app, BrowserWindow, session } = require('electron')
  app.on('browser-window-created', (_event, win) => { win.show = () => {}; win.webContents.setBackgroundThrottling(false) })
  app.whenReady().then(() => {
    session.defaultSession.webRequest.onBeforeRequest({ urls: ['http://*/*','https://*/*'] }, (_req, cb) => cb({cancel:true}))
  })
  require(path.join(root, 'out/main/index.js'))
  await app.whenReady()
  let win
  for (let i = 0; i < 150; i++) {
    win = BrowserWindow.getAllWindows()[0]
    if (win && await win.webContents.executeJavaScript('!!window.__inkdownMuya && !!window.__inkdownApp?.activeTab()?.filePath').catch(() => false)) break
    await delay(60)
  }
  assert.ok(win)
  win.setSize(1400,850)
  const evaluate = (fn, ...args) => win.webContents.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')')
  const until = async (fn, label) => {
    for (let i = 0; i < 100; i++) { if (await evaluate(fn)) return; await delay(40) }
    throw Error('Expected ' + label)
  }
  await evaluate(() => {
    const scroller = document.querySelector('.editor-scroll')
    window.placeTest = {
      scroller,
      heading(name) { return [...document.querySelectorAll('.mu-container > .mu-atx-heading')].find(el => el.textContent.trim().includes(name)) },
      offset(name) { return this.heading(name).getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop - 30 },
      resume() { return document.querySelector('.reading-resume') },
      go(name, extra = 0) { scroller.scrollTop = this.offset(name) + extra }
    }
  })
  const dir = process.env.INKDOWN_POSITION_DIR
  if (process.env.INKDOWN_POSITION_PHASE === 'first') {
    await evaluate(() => window.placeTest.go('Middle', 100))
    // Switch before the four-second periodic checkpoint, then reopen via a fragment.
    await evaluate(p => window.__inkdownApp.openPath(p), path.join(dir,'link.md'))
    assert.equal(await evaluate(() => !!window.placeTest.resume()),false)
    await evaluate(() => {
      const doc = window.__inkdownApp.tabs().find(t => t.filePath.endsWith('chapters.md'))
      window.__inkdownApp.setActive(doc.id)
    })
    await evaluate(() => window.__inkdownCommands.execute('file:closeTab'))
    await evaluate(() => [...window.__inkdownMuya.domNode.querySelectorAll('.mu-link,a')].find(el => el.getAttribute('href')?.includes('#destination')).click())
    await until(() => window.placeTest.resume() && Math.abs(window.placeTest.scroller.scrollTop - window.placeTest.offset('Destination')) < 10, 'fragment has priority')
    await evaluate(() => window.placeTest.resume().click())
    await until(() => Math.abs(window.placeTest.scroller.scrollTop - window.placeTest.offset('Middle') - 100) < 10,'explicit saved position')
    await evaluate(() => window.__inkdownCommands.execute('file:new'))
    assert.equal(await evaluate(() => !!window.placeTest.resume()),false)
    await evaluate(() => window.__inkdownApp.setActive(window.__inkdownApp.tabs().find(t => t.filePath?.endsWith('chapters.md')).id))
    await delay(100)
    await evaluate(() => window.placeTest.go('Middle', 100))
    // Exercise the actual Electron window-close/beforeunload path.
    const closed = new Promise(resolve => win.once('closed', resolve))
    win.close()
    await closed
  } else {
    await until(() => !!window.placeTest.resume(), 'resume after a new Electron launch')
    assert.ok(await evaluate(() => window.placeTest.scroller.scrollTop < 48))
    await evaluate(() => window.__inkdownCommands.execute('view:toggleColumns'))
    await until(() => window.placeTest.scroller.classList.contains('is-columns') && document.querySelectorAll('.columns-snap').length > 3,'real two-page layout')
    await evaluate(() => window.placeTest.resume().click())
    await until(() => {
      const scroller = window.placeTest.scroller
      const view = scroller.getBoundingClientRect()
      const heading = window.placeTest.heading('Middle').getBoundingClientRect()
      return scroller.scrollLeft > 0 && heading.left >= view.left - 5 && heading.left < view.right
    }, 'matching chapter in the two-page viewport after insertion')
  }
  fs.writeFileSync(path.join(dir, process.env.INKDOWN_POSITION_PHASE + '.passed'), 'passed')
  app.exit(0)
}

if (process.versions.electron) {
  checkWindow().catch(error => { console.error(error); require('electron').app.exit(1) })
} else {
  run().catch(error => { console.error(error); process.exitCode = 1 })
}
