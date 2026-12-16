'use strict'

// node rust/tests/legacy-update.cjs [--live]
// Local input is the stable release directory for the version in Cargo.toml.
// Only --live contacts GitHub. Both modes download into a disposable E: cache.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const http = require('node:http')
const { spawnSync } = require('node:child_process')
const { once } = require('node:events')
const { join } = require('node:path')
const { NsisUpdater } = require('electron-updater')
const { ElectronHttpExecutor, getNetSession } = require('electron-updater/out/electronHttpExecutor')
const { GitHubProvider } = require('electron-updater/out/providers/GitHubProvider')

const electron = process.versions.electron ? require('electron').app : null
const live = process.argv.includes('--live')
const cargo = fs.readFileSync(join(__dirname, '../Cargo.toml'), 'utf8')
const version = /^version = "(\d+\.\d+\.\d+)"$/m.exec(cargo)?.[1]
assert(version, 'Expected a stable release version in Cargo.toml')
const tag = `v${version}`
const setup = `Inkdown-Setup-${version}.exe`
const release = join(__dirname, '../../release', `Inkdown-${version}`)
const feed = { provider: 'github', owner: 'IoT-Joker', repo: 'inkdown', updaterCacheDirName: 'inkdown-updater' }
const base = `/${feed.owner}/${feed.repo}/releases`
const atom = `${base}.atom`
const latest = `${base}/latest`
const releaseTag = `${base}/tag/${tag}`
const manifest = `${base}/download/${tag}/latest.yml`
const asset = `${base}/download/${tag}/${setup}`
const loopback = '127.0.0.1'

// Serve the exact release bytes. Never resolve an incoming URL as a filesystem path.
const server = http.createServer((req, res) => {
  switch (req.url) {
    case atom:
      return res.end(`<feed><entry><title>Inkdown ${tag}</title><link href="https://github.com${base}/tag/${tag}"/><content/></entry></feed>`)
    case latest:
      return res.writeHead(302, { Location: `https://github.com${releaseTag}` }).end()
    case releaseTag:
      return res.end(JSON.stringify({ tag_name: tag, draft: false, prerelease: false }))
    case manifest:
    case asset:
      return fs.createReadStream(join(release, req.url === manifest ? 'latest.yml' : setup))
        .on('error', () => res.headersSent ? res.destroy() : res.writeHead(404).end()).pipe(res)
    default:
      res.writeHead(404).end()
  }
})

// Local test only. Keep the updater's GitHub parsing, redirects and hash checks.
class LocalExecutor extends ElectronHttpExecutor {
  createRequest({ protocol, hostname, port, path, headers }, receive) {
    assert(protocol === 'https:' && !port && hostname === 'github.com')
    assert([atom, latest, releaseTag, manifest, asset].includes(path))
    return http.request({ path, headers, agent: false, hostname: loopback, port: server.address().port }, receive)
  }
}

// Use Electron's real transport and system network configuration in live tests.
async function runLive() {
  await electron.whenReady()
  const dir = electron.getPath('userData')
  assert.equal(dir, process.env.INKDOWN_QA_DIR)
  getNetSession().webRequest.onBeforeRequest(({ url }, next) => {
    const { protocol, hostname, port, pathname } = new URL(url)
    const allowed = hostname === 'github.com'
      ? [atom, latest, releaseTag, manifest, asset].includes(pathname)
      : ['release-assets.githubusercontent.com', 'objects.githubusercontent.com'].includes(hostname)
    next({ cancel: protocol !== 'https:' || !!port || !allowed })
  })
  const result = await verify(dir)
  fs.writeFileSync(join(dir, 'verified.txt'), result)
}

async function verify(dir) {
  const appUpdateConfigPath = join(dir, 'app-update.yml')
  fs.writeFileSync(appUpdateConfigPath, JSON.stringify(feed))
  const forbidden = () => assert.fail('Installation and quit handlers are forbidden')
  const updater = new NsisUpdater(null, {
    version: '1.6.0', name: 'Inkdown', isPackaged: true, whenReady: async () => {},
    appUpdateConfigPath, userDataPath: dir, baseCachePath: dir, onQuit: forbidden, quit: forbidden
  })
  updater.httpExecutor = live ? new ElectronHttpExecutor() : new LocalExecutor()
  updater.logger = null
  updater.allowPrerelease = false
  updater.autoDownload = false
  updater.autoInstallOnAppQuit = false
  updater.autoRunAppAfterInstall = false
  updater.doInstall = forbidden
  updater.disableDifferentialDownload = true
  updater.disableWebInstaller = true
  updater.requestHeaders = { 'Cache-Control': 'no-cache, no-store, must-revalidate', Pragma: 'no-cache' }

  const events = []
  updater.on('update-available', info => events.push(info.version))
  updater.on('update-downloaded', info => events.push(info.downloadedFile))
  const result = await updater.checkForUpdates()
  assert(result?.isUpdateAvailable, 'No stable update available from 1.6.0')
  assert(updater.updateInfoAndProvider.provider instanceof GitHubProvider)
  assert.equal(result.downloadPromise, null)
  const info = result.updateInfo
  assert.equal(info.tag, tag, `Expected release tag ${tag}`)
  assert.equal(info.version, version, `Expected latest.yml version ${version}`)
  assert.equal(info.path, setup, `Expected latest.yml path ${setup}`)
  assert(Array.isArray(info.files) && info.files.length === 1, 'Expected one installer')
  const [file] = info.files
  assert.equal(file.url, setup, `Expected files[0].url ${setup}`)
  assert(Number.isSafeInteger(file.size) && file.size > 0, 'Invalid installer size')
  assert.match(file.sha512, /^[A-Za-z0-9+/]{86}==$/, 'Invalid files[0].sha512')
  assert.equal(info.sha512, file.sha512, 'Top-level sha512 differs from files[0].sha512')
  assert(typeof info.releaseDate === 'string' && Number.isFinite(Date.parse(info.releaseDate)), 'Invalid releaseDate')
  assert.deepEqual(events, [version])

  // downloadUpdate rejects on SHA-512 mismatch. Only stat the verified file.
  const files = await updater.downloadUpdate()
  const expected = join(dir, feed.updaterCacheDirName, 'pending', setup)
  assert.deepEqual(files, [expected])
  assert.deepEqual(events, [version, expected])
  assert.equal(fs.statSync(expected).size, file.size, 'Downloaded size mismatch')
  return `1.6.0 -> ${info.version} | ${file.url} | ${file.size} bytes | SHA-512 ${file.sha512}`
}

async function main() {
  assert(process.argv.length === (live ? 3 : 2), 'Usage: node rust/tests/legacy-update.cjs [--live]')
  assert.equal(require('electron-updater/package.json').version, '6.8.9', 'Expected Inkdown 1.6.0 dependency')
  const parent = join(__dirname, '../target/tmp')
  fs.mkdirSync(parent, { recursive: true })
  const dir = fs.mkdtempSync(join(parent, 'inkdown-legacy-'))
  try {
    if (live) {
      const env = { ...process.env, INKDOWN_QA_DIR: dir, APPDATA: dir, LOCALAPPDATA: dir, TEMP: dir, TMP: dir }
      delete env.ELECTRON_RUN_AS_NODE
      const child = spawnSync(require('electron'), [__filename, '--live', `--user-data-dir=${dir}`], {
        env, timeout: 120000, windowsHide: true, encoding: 'utf8'
      })
      if (child.error) throw child.error
      if (child.status !== 0) {
        const message = child.stderr.split('\n').find(line => line.startsWith('FAIL'))
        throw new Error(message || `Electron update probe exited with ${child.status}`)
      }
      return fs.readFileSync(join(dir, 'verified.txt'), 'utf8')
    }
    server.listen(0, loopback)
    await once(server, 'listening')
    return await verify(dir)
  } finally {
    if (server.listening) server.close()
    if (!fs.realpathSync(dir).startsWith(join(fs.realpathSync(parent),'inkdown-legacy-'))) throw new Error('Unexpected cleanup path')
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}

function fail(error) {
  console.error(`FAIL [${live ? 'live' : 'local'}]`, error.code || '', error.message.split('\n')[0].split('?')[0])
  if (electron) electron.exit(1)
  process.exitCode = 1
}

if (electron) {
  assert(live && process.env.INKDOWN_QA_DIR)
  runLive().then(() => electron.exit(0)).catch(fail)
} else {
  main().then(summary => console.log(`PASS [${live ? 'live' : 'local'}] ${summary}`)).catch(fail)
}
