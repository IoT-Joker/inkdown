import { BrowserWindow, shell, screen, ipcMain, type WebContents, type IpcMainInvokeEvent, type Rectangle } from 'electron'
import { join } from 'node:path'
import { existsSync } from 'node:fs'
import { observeWindow } from './diagnostics'

const editors = new Set<BrowserWindow>()

/**
 * 窗口图标路径。
 * 开发时用 build/icon.png，打包后由 electron-builder 从同一目录取用。
 */
function resolveIcon(): string | undefined {
  const candidates = [
    join(process.cwd(), 'build', 'icon.png'),
    join(__dirname, '../../build/icon.png'),
    join(__dirname, '../../resources/icon.png')
  ]
  return candidates.find((p) => existsSync(p))
}

export function getMainWindow(sender?: WebContents): BrowserWindow | null {
  if (sender) {
    const owner = BrowserWindow.fromWebContents(sender)
    return owner && editors.has(owner) ? owner : null
  }
  const focused = BrowserWindow.getFocusedWindow()
  return focused && editors.has(focused) ? focused : editors.values().next().value ?? null
}

/**
 * 创建主窗口。渲染进程通过 preload 暴露的 window.inkdown API 与主进程通信。
 */
export function createWindow(detached?: Rectangle): BrowserWindow {
  const win = new BrowserWindow({
    width: 1280,
    height: 840,
    ...detached,
    minWidth: 640,
    minHeight: 420,
    show: false,
    backgroundColor: '#ffffff',
    icon: resolveIcon(),
    // 应用内自绘菜单栏（MenuBar.vue），隐藏原生菜单栏避免重复
    autoHideMenuBar: true,
    webPreferences: {
      preload: join(__dirname, '../preload/index.js'),
      additionalArguments: detached ? ['--inkdown-detached'] : [],
      sandbox: false,
      contextIsolation: true,
      nodeIntegration: false,
      spellcheck: false
    }
  })

  editors.add(win)
  observeWindow(win)
  win.webContents.on('will-prevent-unload', () => {
    // The renderer vetoes the first close while dirty. Run the same save /
    // discard / cancel flow used by File > Quit, then close after confirmation.
    void win.webContents.executeJavaScript('window.__inkdownQuit?.()').catch(() => {})
  })

  if (!detached) win.once('ready-to-show', () => win.show())
  win.on('closed', () => {
    editors.delete(win)
  })

  // 外部链接交给系统浏览器，避免在应用内打开
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//.test(url)) shell.openExternal(url)
    return { action: 'deny' }
  })

  const devServerUrl = process.env['ELECTRON_RENDERER_URL']
  const load = devServerUrl ? win.loadURL(devServerUrl) : win.loadFile(join(__dirname, '../renderer/index.html'))
  void load.catch(error => {
    if (!win.isDestroyed()) console.error('Renderer load failed', error)
  })

  return win
}

function detachedBounds(source: BrowserWindow, drag: boolean): Rectangle | null {
  const point = screen.getCursorScreenPoint()
  const bounds = source.getBounds()
  if (drag && point.x >= bounds.x && point.x < bounds.x + bounds.width &&
      point.y >= bounds.y && point.y < bounds.y + bounds.height) return null
  const area = (drag ? screen.getDisplayNearestPoint(point) : screen.getDisplayMatching(bounds)).workArea
  const width = Math.min(1280, bounds.width, area.width)
  const height = Math.min(840, bounds.height, area.height)
  const x = drag ? point.x - Math.round(width / 2) : bounds.x + 32
  const y = drag ? point.y - 40 : bounds.y + 32
  return {
    x: Math.max(area.x, Math.min(x, area.x + area.width - width)),
    y: Math.max(area.y, Math.min(y, area.y + area.height - height)), width, height
  }
}

interface PendingTab {
  owner: WebContents
  snapshot: unknown
  ready: () => Promise<boolean>
  finish: (commit: boolean) => boolean
}

// The destination stays hidden and cannot autosave until the source has
// rechecked the snapshot. A failed load or a lost renderer cancels the move.
export function registerTabWindowIpc(): void {
  const pending = new Map<number, PendingTab>()
  function editor(event: IpcMainInvokeEvent): BrowserWindow {
    const win = getMainWindow(event.sender)
    if (!win || event.senderFrame !== event.sender.mainFrame) throw new Error('Invalid editor window')
    return win
  }

  ipcMain.handle('window:prepareTab', (event, snapshot: unknown, drag: boolean) => {
    const source = editor(event)
    const owner = source.webContents
    const bounds = detachedBounds(source, drag)
    if (!bounds) return 0 // cancelled drag or a drop inside the original window
    if ([...pending.values()].some(entry => entry.owner === owner)) return -1
    const target = createWindow(bounds)
    const child = target.webContents
    const id = child.id
    return new Promise<number>(resolve => {
      let accept: ((show: boolean) => void) | undefined
      const abort = () => finish(false)
      const timeout = setTimeout(abort, 30000)
      function finish(commit: boolean): boolean {
        if (!pending.delete(id)) return false
        clearTimeout(timeout)
        owner.removeListener('destroyed', abort)
        owner.removeListener('render-process-gone', abort)
        child.removeListener('destroyed', abort)
        child.removeListener('render-process-gone', abort)
        child.removeListener('did-fail-load', failed)
        const show = commit && !!accept && !target.isDestroyed() && !child.isDestroyed()
        if (accept) accept(show)
        else resolve(-1)
        if (show) target.show()
        else if (!target.isDestroyed()) target.destroy()
        return show
      }
      function failed(_event: Electron.Event, _code: number, _reason: string, _url: string, main: boolean): void {
        if (main) abort()
      }
      pending.set(id, {
        owner, snapshot, finish,
        ready: () => new Promise<boolean>(done => {
          if (accept) return done(false)
          accept = done
          resolve(id)
        })
      })
      owner.once('destroyed', abort)
      owner.once('render-process-gone', abort)
      child.once('destroyed', abort)
      child.once('render-process-gone', abort)
      child.on('did-fail-load', failed)
    })
  })
  ipcMain.handle('window:takeTab', event => pending.get(editor(event).webContents.id)?.snapshot)
  ipcMain.handle('window:tabReady', event => pending.get(editor(event).webContents.id)?.ready() ?? false)
  ipcMain.handle('window:finishTab', (event, id: number, commit: boolean) => {
    const entry = pending.get(id)
    return entry && entry.owner === editor(event).webContents ? entry.finish(commit) : false
  })
}
