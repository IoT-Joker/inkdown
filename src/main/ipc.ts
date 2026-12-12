import { app, dialog, ipcMain, shell, clipboard, BrowserWindow, type WebContents } from 'electron'
import { promises as fsp, constants } from 'node:fs'
import { realpathSync, statSync, watch, type BigIntStats, type FSWatcher } from 'node:fs'
import { basename, dirname, extname, join, resolve } from 'node:path'
import { tableClipboardFormats, type ClipboardCell, type TableCopyScope } from '../shared/tableClipboard'
import { localLinkFileKind } from '../shared/localLink'
import { getMainWindow } from './window'
import { buildAppMenu, setShortcutOverrides } from './menu'
import { getLocale, setLocale } from './locale'
import { translate, type LocaleCode } from '../shared/i18n'
import { takePendingFile } from './fileAssociation'
import {
  checkForUpdatesManually,
  downloadUpdate,
  getUpdateStatus,
  restartToUpdate,
  setAutoCheckEnabled
} from './updater'
import { registerExportPreviewIpc } from './exportPreviewIpc'
import {
  writeHtmlPdf,
  printHtml
} from './exportWindow'
import type { ExportFileOptions } from '../shared/exportOptions'
import { searchInFolder, type SearchOptions } from './folderSearch'
import { randomUUID } from 'node:crypto'
import { registerRecoveryIpc } from './recoveryIpc'

const IMAGE_EXT = new Set(['.png', '.jpg', '.jpeg', '.gif', '.webp', '.bmp', '.svg', '.avif'])
/**
 * 超大文件阈值：超过这个大小，打开前先询问用户。
 * 20 MB 的 Markdown 大约相当于 20 万行，全量渲染会长时间卡住界面。
 */
const LARGE_FILE_BYTES = 20 * 1024 * 1024
interface DocumentWatch {
  watcher: FSWatcher
  // Completed and overlapping saves whose rename events may still be queued.
  ownVersions: Map<string, 'pending' | 'installed'>
}

// Track each renderer independently. Saving suppresses only the writer's
// notification and closing one window cannot unsubscribe another editor.
const windowWatches = new Map<WebContents, Map<string, DocumentWatch>>()

// File identity and data timestamp survive moving the flushed temporary file.
function dataVersion(stat: BigIntStats): string {
  return `${stat.dev}:${stat.ino}:${stat.size}:${stat.mtimeNs}`
}

async function installDocument(temporary: string, target: string, filePath: string, owner: WebContents): Promise<void> {
  const versions = windowWatches.get(owner)?.get(filePath)?.ownVersions
  if (!versions) return fsp.rename(temporary, target)

  const version = dataVersion(await fsp.stat(temporary, { bigint: true }))
  const superseded = [...versions].filter(([, state]) => state === 'installed')
  versions.set(version, 'pending')
  try {
    await fsp.rename(temporary, target)
  } catch (error) {
    versions.delete(version)
    throw error
  }
  versions.set(version, 'installed')
  for (const [older] of superseded) versions.delete(older)
}

interface DirEntry {
  name: string
  path: string
  isDirectory: boolean
  children?: DirEntry[]
}

/** Markdown 文档扩展名。文件树只列出这些文件，避免混入图片、脚本等无关内容。 */
const MARKDOWN_EXT = new Set(['.md', '.markdown', '.mdown', '.mkd', '.mkdn', '.mdx', '.txt'])

/** 判断是否为 Markdown 文档。 */
export function isMarkdownFile(name: string): boolean {
  return MARKDOWN_EXT.has(extname(name).toLowerCase())
}

/** 递归读取目录树。目录始终保留用于导航，文件只保留 Markdown。 */
async function readDirTree(dir: string, depth: number): Promise<DirEntry[]> {
  const entries = await fsp.readdir(dir, { withFileTypes: true })
  const result: DirEntry[] = []
  for (const entry of entries) {
    // 跳过隐藏文件与依赖目录
    if (entry.name.startsWith('.') || entry.name === 'node_modules') continue
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      result.push({
        name: entry.name,
        path: full,
        isDirectory: true,
        children: depth > 0 ? await readDirTree(full, depth - 1) : undefined
      })
    } else if (isMarkdownFile(entry.name)) {
      result.push({ name: entry.name, path: full, isDirectory: false })
    }
  }
  result.sort((a, b) => {
    if (a.isDirectory !== b.isDirectory) return a.isDirectory ? -1 : 1
    return a.name.localeCompare(b.name)
  })
  return result
}

export function registerIpc(): void {
  registerRecoveryIpc()
  ipcMain.handle('app:markdownShellNew', async (_event, enable?: unknown) => {
    if (enable !== undefined && typeof enable !== 'boolean') throw new TypeError('Expected a boolean')
    const { manageMarkdownShellNew } = await import('./markdownShellNew')
    return manageMarkdownShellNew(enable)
  })
  // 语言：渲染层启动时读取，切换时写回并重建菜单
  ipcMain.handle('i18n:getLocale', () => getLocale())
  ipcMain.handle('i18n:setLocale', async (_e, locale: LocaleCode) => {
    await setLocale(locale)
    buildAppMenu()
    return true
  })
  /** 快捷键修改后立即重建原生菜单，让菜单显示与键盘加速器同步。 */
  ipcMain.handle('shortcuts:setOverrides', (_e, overrides: Record<string, string>) => {
    const clean: Record<string, string> = {}
    for (const [id, value] of Object.entries(overrides ?? {})) {
      if (typeof value === 'string' && value.length > 0 && value.length <= 80) clean[id] = value
    }
    setShortcutOverrides(clean)
    return true
  })
  /** 渲染层批量取词：避免逐条 IPC 往返。 */
  ipcMain.handle('i18n:translate', (_e, keys: string[]) => {
    const locale = getLocale()
    const out: Record<string, string> = {}
    for (const k of keys) out[k] = translate(locale, k)
    return out
  })

  /**
   * 读取文档。
   *
   * 超大文件先询问用户：一次性读入会把整个文件塞进内存，
   * 再交给编辑器全量渲染，可能让界面长时间无响应甚至崩溃。
   * 用户取消时返回 null，由调用方按「未打开」处理。
   */
  ipcMain.handle('fs:readFile', async (_e, filePath: string) => {
    const stat = await fsp.stat(filePath)
    if (stat.size > LARGE_FILE_BYTES) {
      const win = getMainWindow(_e.sender)
      const mb = Math.round((stat.size / 1024 / 1024) * 10) / 10
      const { response } = await dialog.showMessageBox(win!, {
        type: 'warning',
        buttons: [
          translate(getLocale(), 'file.largeContinue'),
          translate(getLocale(), 'file.largeCancel')
        ],
        // 默认落在「取消」上：大文件是危险操作，不该默认确认
        defaultId: 1,
        cancelId: 1,
        noLink: true,
        message: translate(getLocale(), 'file.largeTitle'),
        detail: translate(getLocale(), 'file.largeDetail', {
          size: mb,
          limit: Math.round(LARGE_FILE_BYTES / 1024 / 1024)
        })
      })
      if (response !== 0) return null
    }
    const content = await fsp.readFile(filePath, 'utf8')
    return { filePath, content, mtimeMs: stat.mtimeMs }
  })

  const saving = new Set<string>()
  ipcMain.handle('fs:writeFile', async (_e, filePath: string, content: string, expectedContent?: string) => {
    // Replace only a completely written, flushed sibling file. An interrupted
    // write must not truncate the user's current document.
    const target = await fsp.realpath(filePath).catch((error: NodeJS.ErrnoException) => {
      if (error.code !== 'ENOENT') throw error
      return resolve(filePath)
    })
    // Two editors can have the same file open. The disk comparison and
    // replacement must run together, even if both windows autosave at once.
    const key = process.platform === 'win32' ? target.toLowerCase() : target
    if (saving.has(key)) throw new Error(translate(getLocale(), 'notice.saveConflict'))
    saving.add(key)
    try {
      if (expectedContent !== undefined) {
        const disk = await fsp.readFile(filePath, 'utf8')
        if (disk.replace(/\r\n/g, '\n') !== expectedContent.replace(/\r\n/g, '\n')) {
          throw new Error(translate(getLocale(), 'notice.saveConflict'))
        }
      }
      const temporary = join(dirname(target), `.${basename(target)}.${randomUUID()}.tmp`)
      const mode = await fsp.stat(target).then((stat) => stat.mode, () => undefined)
      const handle = await fsp.open(temporary, 'wx', mode)
      try {
        try { await handle.writeFile(content, 'utf8'); await handle.sync() } finally { await handle.close() }
        await installDocument(temporary, target, filePath, _e.sender)
      } finally {
        await fsp.unlink(temporary).catch(() => {})
      }
      const stat = await fsp.stat(filePath)
      return { filePath, mtimeMs: stat.mtimeMs }
    } finally {
      saving.delete(key)
    }
  })

  ipcMain.handle('fs:readDir', async (_e, dir: string, depth = 1) => {
    const root = resolve(dir)
    return { path: root, name: basename(root), children: await readDirTree(root, depth) }
  })

  /**
   * 全库搜索：在指定目录下递归搜索所有 Markdown 文件。
   * 纯 Node 实现（见 folderSearch.ts），不引入 ripgrep 等原生依赖。
   */
  ipcMain.handle('fs:searchInFolder', async (_e, rootDir: string, opts: SearchOptions) => {
    return searchInFolder(resolve(rootDir), opts)
  })

  ipcMain.handle('fs:createFile', async (_e, filePath: string) => {
    await fsp.writeFile(filePath, '', { flag: 'wx' })
    return filePath
  })

  ipcMain.handle('fs:createFolder', async (_e, dirPath: string) => {
    await fsp.mkdir(dirPath, { recursive: true })
    return dirPath
  })

  ipcMain.handle('fs:rename', async (_e, oldPath: string, newPath: string) => {
    await fsp.rename(oldPath, newPath)
    return newPath
  })

  ipcMain.handle('fs:delete', async (_e, targetPath: string) => {
    await shell.trashItem(targetPath)
    return true
  })

  ipcMain.handle('fs:exists', async (_e, targetPath: string) => {
    try {
      await fsp.access(targetPath)
      return true
    } catch {
      return false
    }
  })

  ipcMain.handle('fs:pathInfo', async (_e, targetPath: string) => {
    const stat = await fsp.stat(targetPath)
    return { isDirectory: stat.isDirectory(), mtimeMs: stat.mtimeMs, size: stat.size }
  })

  /** 把剪贴板/拖入的图片复制到文档同级 assets 目录，返回相对路径。 */
  ipcMain.handle(
    'fs:saveImage',
    async (_e, docPath: string | null, fileName: string, dataUrl: string) => {
      const buffer = Buffer.from(dataUrl.split(',')[1] ?? '', 'base64')
      const baseDir = docPath ? dirname(docPath) : app.getPath('pictures')
      const assetsDir = docPath ? join(baseDir, 'assets') : baseDir
      await fsp.mkdir(assetsDir, { recursive: true })
      const ext = extname(fileName) || '.png'
      const stem = basename(fileName, ext) || 'image'
      const target = await writeUniqueImage(assetsDir, stem, ext, (target) =>
        fsp.writeFile(target, buffer, { flag: 'wx' }))
      if (!docPath) return target
      return `assets/${basename(target)}`.split('\\').join('/')
    }
  )

  ipcMain.handle('fs:copyImage', async (_e, docPath: string | null, src: string) => {
    if (!docPath || !IMAGE_EXT.has(extname(src).toLowerCase())) return src
    const assetsDir = join(dirname(docPath), 'assets')
    await fsp.mkdir(assetsDir, { recursive: true })
    if (resolve(dirname(src)) === resolve(assetsDir)) return `assets/${basename(src)}`
    const ext = extname(src)
    const target = await writeUniqueImage(assetsDir, basename(src, ext), ext, (target) =>
      fsp.copyFile(src, target, constants.COPYFILE_EXCL))
    return `assets/${basename(target)}`.split('\\').join('/')
  })

  ipcMain.handle('fs:watch', async (_e, filePath: string) => watchDocument(filePath, _e.sender))

  ipcMain.handle('fs:unwatch', async (_e, filePath: string) => {
    const watches = windowWatches.get(_e.sender)
    watches?.get(filePath)?.watcher.close()
    watches?.delete(filePath)
    return true
  })

  ipcMain.handle('dialog:openFile', async (_e) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showOpenDialog(win!, {
      properties: ['openFile', 'multiSelections'],
      filters: [
        { name: 'Markdown', extensions: ['md', 'markdown', 'mdown', 'mkd', 'mkdn', 'mdx', 'txt'] },
        { name: translate(getLocale(), 'dialog.allFiles'), extensions: ['*'] }
      ]
    })
    return result.canceled ? [] : result.filePaths
  })

  ipcMain.handle('dialog:openImage', async (_e) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showOpenDialog(win!, {
      properties: ['openFile'],
      filters: [
        {
          name: 'Images',
          extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'svg', 'avif']
        }
      ]
    })
    return result.canceled ? null : (result.filePaths[0] ?? null)
  })

  ipcMain.handle('dialog:openFolder', async (_e) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showOpenDialog(win!, { properties: ['openDirectory'] })
    if (result.canceled || !result.filePaths.length) return null
    const dir = result.filePaths[0]
    return { path: dir, name: basename(dir), children: await readDirTree(dir, 1) }
  })

  ipcMain.handle('dialog:saveAs', async (_e, defaultName: string) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showSaveDialog(win!, {
      defaultPath: defaultName,
      filters: [{ name: 'Markdown', extensions: ['md'] }]
    })
    return result.canceled ? null : result.filePath
  })

  ipcMain.handle('dialog:saveFile', async (_e, defaultName: string, content: string) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showSaveDialog(win!, { defaultPath: defaultName })
    if (result.canceled || !result.filePath) return null
    await fsp.writeFile(result.filePath, content, 'utf8')
    return result.filePath
  })

  /**
   * 导出 Word (.docx)。
   * markdown 为文档内容，defaultName 用于建议文件名，title 用作文档标题。
   */
  ipcMain.handle(
    'app:exportDocx',
    async (_e, markdown: string, defaultName: string, title: string, html?: string, options?: ExportFileOptions) => {
      const win = getMainWindow(_e.sender)
      const result = await dialog.showSaveDialog(win!, {
        defaultPath: defaultName,
        filters: [{ name: 'Word 文档', extensions: ['docx'] }]
      })
      if (result.canceled || !result.filePath) return null
      try {
        let buffer: Buffer
        if (html) {
          const { htmlToVisualDocx } = await import('./exportVisualDocx')
          buffer = await htmlToVisualDocx(html, title, options)
        } else {
          const { markdownToDocx } = await import('./exportDocx')
          buffer = await markdownToDocx(markdown, title)
        }
        await fsp.writeFile(result.filePath, buffer)
        return result.filePath
      } catch (err) {
        console.error('[exportDocx] 失败:', err)
        throw err
      }
    }
  )

  ipcMain.handle('dialog:message', async (_e, message: string, detail: string, buttons: string[]) => {
    const win = getMainWindow(_e.sender)
    const result = await dialog.showMessageBox(win!, {
      type: 'question',
      message,
      detail,
      buttons,
      defaultId: 0,
      cancelId: buttons.length - 1
    })
    return result.response
  })

  ipcMain.handle('shell:openLocalLink', async (event, path: unknown) => {
    if (event.sender !== getMainWindow(event.sender)?.webContents || event.senderFrame !== event.sender.mainFrame) {
      throw new Error('Local links require the editor window')
    }
    const kind = localLinkFileKind(path)
    if (!kind || typeof path !== 'string' || (process.platform === 'win32' && !/^[a-z]:[\\/]/i.test(path))) {
      throw new Error('Unsupported local link')
    }
    const real = await fsp.realpath(path)
    if (localLinkFileKind(real) !== kind) throw new Error('Unsupported local link target')
    const stat = await fsp.lstat(real)
    if (!stat.isFile()) throw new Error('Local link target is not a regular file')
    if (kind === 'document') return real
    if (process.platform !== 'win32' && (stat.mode & 0o111)) throw new Error('Executable link target')
    const error = await shell.openPath(real)
    if (error) throw new Error(error)
    return null
  })
  ipcMain.handle('shell:openExternal', async (_e, url: string) => {
    if (typeof url === 'string' && /^(https?:\/\/|mailto:)/i.test(url)) await shell.openExternal(url)
  })

  ipcMain.handle('shell:showItemInFolder', async (_e, targetPath: string) => {
    shell.showItemInFolder(targetPath)
  })

  ipcMain.handle('clipboard:readText', () => clipboard.readText())
  ipcMain.handle('clipboard:writeText', (_e, text: string) => {
    clipboard.writeText(text)
    // The Windows backend can silently decline a write when the clipboard is busy.
    return clipboard.readText() === text
  })
  ipcMain.handle('clipboard:writeTable', (_e, rows: ClipboardCell[][], scope: TableCopyScope) => {
    if ((scope !== 'cell' && scope !== 'table') || !Array.isArray(rows) || !rows.length ||
      !rows.every(row => Array.isArray(row) && row.every(cell => typeof cell?.text === 'string' && typeof cell.header === 'boolean')) ||
      (scope === 'cell' && (rows.length !== 1 || rows[0].length !== 1))) return false
    const formats = tableClipboardFormats(rows, scope)
    clipboard.write(formats)
    // Windows may decline a busy clipboard without throwing. The HTML also
    // distinguishes a successful empty-cell copy from an empty clipboard.
    return clipboard.readHTML().includes(formats.html) &&
      clipboard.readText().replace(/\r\n/g, '\n') === formats.text.replace(/\r\n/g, '\n')
  })
  ipcMain.handle('clipboard:readImage', () => {
    const image = clipboard.readImage()
    return image.isEmpty() ? '' : image.toDataURL()
  })

  ipcMain.handle('window:setTitle', (_e, title: string) => {
    getMainWindow(_e.sender)?.setTitle(title)
  })

  ipcMain.handle('window:setFullScreen', (_e, flag: boolean) => {
    getMainWindow(_e.sender)?.setFullScreen(flag)
    return getMainWindow(_e.sender)?.isFullScreen() ?? false
  })

  ipcMain.handle('window:isFullScreen', (_e) => getMainWindow(_e.sender)?.isFullScreen() ?? false)

  ipcMain.handle('window:toggleDevTools', (_e) => {
    getMainWindow(_e.sender)?.webContents.toggleDevTools()
  })

  /**
   * 导出 PDF：把文档 HTML 放进一个隐藏窗口渲染，再 printToPDF。
   * 必须用独立窗口，否则会把侧边栏、标签栏、状态栏一起打进 PDF。
   */
  ipcMain.handle(
    'app:exportPdf',
    async (_e, filePath: string, html: string, options?: ExportFileOptions) => {
      try {
        await writeHtmlPdf(filePath, html, options)
        return true
      } catch (err) {
        console.error('[exportPdf] 失败:', err)
        return false
      }
    }
  )

  /**
   * 打印：弹系统打印对话框，由用户选择打印机。
   * 与 PDF 导出共用 exportWindow，保证打印效果与导出结果一致。
   * 用户取消时不视为失败，返回 printed=false 并由渲染层静默处理。
   */
  ipcMain.handle(
    'app:print',
    async (_e, html: string, options?: ExportFileOptions) => {
      try {
        const result = await printHtml(html, options)
        // 取消打印不算异常，只记录原因便于排查
        if (!result.printed && result.reason && result.reason !== 'cancelled') {
          console.error('[print] 失败:', result.reason)
        }
        return result
      } catch (err) {
        console.error('[print] 异常:', err)
        return { printed: false, reason: (err as Error).message }
      }
    }
  )

  registerExportPreviewIpc(getMainWindow)

  ipcMain.handle('app:getPath', (_e, name: 'home' | 'documents' | 'pictures' | 'userData') =>
    app.getPath(name)
  )

  /** 关于对话框用：应用与运行时版本。 */
  ipcMain.handle('app:getVersions', () => ({
    app: app.getVersion(),
    electron: process.versions.electron ?? '',
    chromium: process.versions.chrome ?? '',
    node: process.versions.node ?? ''
  }))

  /**
   * 启动时由文件关联传入的待打开文件。
   * 渲染层就绪后取一次；取走即清空，避免重复打开。
   */
  ipcMain.handle('app:takePendingFile', () => takePendingFile())

  /** 手动检查更新（帮助菜单）。 */
  ipcMain.handle('app:checkForUpdates', () => checkForUpdatesManually())

  /** 读取当前更新状态（阶段 / 当前版本 / 下载进度）。 */
  ipcMain.handle('app:getUpdateStatus', () => getUpdateStatus())

  /** 下载已发现的更新。 */
  ipcMain.handle('app:downloadUpdate', () => downloadUpdate())

  /** 退出并安装已下载的更新。 */
  ipcMain.handle('app:restartToUpdate', () => restartToUpdate())

  /**
   * 渲染层同步「启动时自动检查更新」开关。
   * 设置存在渲染层 localStorage，主进程启动时读不到，
   * 因此由渲染层就绪后推过来。
   */
  ipcMain.handle('app:setAutoCheckUpdate', (_e, enabled: boolean) => {
    setAutoCheckEnabled(!!enabled)
  })

  ipcMain.handle('app:quit', event => getMainWindow(event.sender)?.close())
}

async function writeUniqueImage(dir: string, stem: string, ext: string, write: (path: string) => Promise<void>): Promise<string> {
  for (let i = 0; ; i++) {
    const target = join(dir, `${stem}${i ? `-${i}` : ''}${ext}`)
    try {
      await write(target)
      return target
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'EEXIST') throw error
    }
  }
}

function watchDocument(filePath: string, owner: WebContents): boolean {
  let watches = windowWatches.get(owner)
  if (!watches) {
    watches = new Map()
    windowWatches.set(owner, watches)
    owner.once('destroyed', () => closeWindowWatchers(owner))
  }
  const watchers = watches
  if (watchers.has(filePath)) return true
  try {
    const target = realpathSync.native(filePath)
    const fileName = basename(target)
    const ownVersions: DocumentWatch['ownVersions'] = new Map()
    const initial = statSync(target, { bigint: true })
    let observed = dataVersion(initial) + ':' + initial.ctimeNs
    const watcher = watch(dirname(target), { persistent: false }, async (event, name) => {
      if (name && name !== fileName &&
          (process.platform !== 'win32' || name.toLowerCase() !== fileName.toLowerCase())) return
      try {
        const stat = await fsp.stat(target, { bigint: true })
        if (watchers.get(filePath)?.watcher !== watcher) return
        const version = dataVersion(stat)
        const stamp = version + ':' + stat.ctimeNs
        if (!name && stamp === observed) return
        observed = stamp
        // Our writer only renames into this name. A named in-place change is
        // external even if the editor preserved the size and modification time.
        if ((!name || event === 'rename') && ownVersions.has(version)) return
        owner.send('fs:fileChanged', filePath, Number(stat.mtimeNs) / 1e6)
      } catch { /* File may have been deleted or moved. */ }
    })
    watcher.on('error', () => {
      watcher.close()
      if (watchers.get(filePath)?.watcher === watcher) watchers.delete(filePath)
    })
    watchers.set(filePath, { watcher, ownVersions })
    return true
  } catch { return false }
}

function closeWindowWatchers(owner: WebContents): void {
  windowWatches.get(owner)?.forEach(({ watcher }) => watcher.close())
  windowWatches.delete(owner)
}

export function closeAllWatchers(): void {
  for (const owner of windowWatches.keys()) closeWindowWatchers(owner)
}

export function broadcast(channel: string, ...args: unknown[]): void {
  BrowserWindow.getAllWindows().forEach((w) => w.webContents.send(channel, ...args))
}
