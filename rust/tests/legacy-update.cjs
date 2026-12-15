'use strict'

// node rust/tests/legacy-update.cjs [--live]
// Local input: release/Inkdown-2.0.0/{latest.yml,Inkdown-Setup-2.0.0.exe}.
// Only --live contacts GitHub. Both modes download into a disposable E: cache.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const http = require('node:http')
const https = require('node:https')
const { once } = require('node:events')
const { join } = require('node:path')
const { NsisUpdater } = require('electron-updater')
const { ElectronHttpExecutor } = require('electron-updater/out/electronHttpExecutor')
const { GitHubProvider } = require('electron-updater/out/providers/GitHubProvider')

const live = process.argv[2] === '--live'
// Only the optional live test may use an explicitly supplied proxy (Node 24+).
const releaseAgent = live && process.env.INKDOWN_QA_HTTPS_PROXY
  ? new https.Agent({ proxyEnv: { HTTPS_PROXY: process.env.INKDOWN_QA_HTTPS_PROXY }, keepAlive: false })
  : false
const version = '2.0.0'
const tag = `v${version}`
const setup = `Inkdown-Setup-${version}.exe`
const release = join(__dirname, '../../release', `Inkdown-${version}`)
const feed = { provider: 'github', owner: 'IoT-Joker', repo: 'inkdown', updaterCacheDirName: 'inkdown-updater' }
const base = `/${feed.owner}/${feed.repo}/releases`
const atom = `${base}.atom`
const latest = `${base}/latest`
const manifest = `${base}/download/${tag}/latest.yml`
const asset = `${base}/download/${tag}/${setup}`
const loopback = '127.0.0.1'

// Serve the exact release bytes. Never resolve an incoming URL as a filesystem path.
const server = http.createServer((req, res) => {
  switch (req.url) {
    case atom:
      return res.end(`<feed><entry><title>Inkdown ${tag}</title><link href="https://github.com${base}/tag/${tag}"/><content/></entry></feed>`)
    case latest:
      return res.end(JSON.stringify({ tag_name: tag, draft: false, prerelease: false }))
    case manifest:
    case asset:
      return fs.createReadStream(join(release, req.url === manifest ? 'latest.yml' : setup))
        .on('error', () => res.headersSent ? res.destroy() : res.writeHead(404).end()).pipe(res)
    default:
      res.writeHead(404).end()
  }
})

// Keep the updater's own request, download and SHA-512 pipeline. Replace only
// Electron net, with no cookies, credentials or app session.
class NodeExecutor extends ElectronHttpExecutor {
  createRequest({ protocol, hostname, port, path, headers }, receive) {
    assert(protocol === 'https:' && !port, 'Unexpected update protocol or port')
    if (hostname === 'github.com') {
      assert([atom, latest, manifest, asset].includes(path), `Expected GitHub stable ${tag}, got ${path}`)
    } else {
      assert(live && ['release-assets.githubusercontent.com', 'objects.githubusercontent.com'].includes(hostname),
        'Unexpected update origin')
    }
    const options = { path, headers, agent: releaseAgent }
    if (!live) return http.request({ ...options, hostname: loopback, port: server.address().port }, receive)
    const request = https.request({ ...options, hostname, rejectUnauthorized: true }, response => {
      const location = response.headers.location
      if (location) {
        response.resume()
        // Permit one signed asset redirect. The updater follows it using createRequest again.
        if (hostname !== 'github.com' || ![manifest, asset].includes(path) ||
            !/^https:\/\/(release-assets|objects)\.githubusercontent\.com\//.test(location)) {
          return request.destroy(new Error('Unexpected GitHub redirect'))
        }
      }
      receive(response)
    })
    return request
  }

  async request(options, token) {
    const raw = await super.request(options, token)
    if (options.path === manifest) JSON.parse(raw) // Must also be valid for the Rust JSON reader.
    return raw
  }
}

async function verify(dir) {
  const appUpdateConfigPath = join(dir, 'app-update.yml')
  fs.writeFileSync(appUpdateConfigPath, JSON.stringify(feed))
  const forbidden = () => assert.fail('Installation and quit handlers are forbidden')
  const updater = new NsisUpdater(null, {
    version: '1.6.0', name: 'Inkdown', isPackaged: true, whenReady: async () => {},
    appUpdateConfigPath, userDataPath: dir, baseCachePath: dir, onQuit: forbidden, quit: forbidden
  })
  updater.httpExecutor = new NodeExecutor()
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
    if (!live) {
      server.listen(0, loopback)
      await once(server, 'listening')
    }
    return await verify(dir)
  } finally {
    if (server.listening) server.close()
    if (!fs.realpathSync(dir).startsWith(join(fs.realpathSync(parent),'inkdown-legacy-'))) throw new Error('Unexpected cleanup path')
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}

main().then(summary => console.log(`PASS [${live ? 'live' : 'local'}] ${summary}`)).catch(error => {
  console.error(`FAIL [${live ? 'live' : 'local'}]`, error.code || '', error.message.split('\n')[0].split('?')[0])
  process.exitCode = 1
})
