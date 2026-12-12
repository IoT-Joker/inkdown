import { shallowReactive } from 'vue'
import { closeTab, closedTabEditor, createTab, type TabTransfer, getActiveTab, isDirty, pathKey, pushRecent, updateRecentPath, settings, state, type Tab } from '../store'
import { translate } from '../../../shared/i18n'
import { currentLocale } from './useI18n'

export { pathKey }

/** 取当前语言的文案（useFile 是普通函数，不经过组件上下文）。 */
function t(key: string, params?: Record<string, string | number>): string {
  return translate(currentLocale.value, key, params)
}

const pendingSaves = new Map<Tab, Promise<boolean>>()
const pendingMoves = new Map<Tab, Promise<void>>()
const writingPaths = new Map<string, { tab: Tab; done: Promise<boolean> }>()
const openingFiles = new Map<string, Promise<void>>()

/**
 * 启动时最多自动恢复多少个标签。
 * 会话可能记录了几十个标签，全部打开会同时读入大量文件、拖慢启动；
 * 超出部分保留在记录里，用户可手动打开。
 */
const MAX_RESTORE_TABS = 20

function belongsTo(path: string | null, parent: string): boolean {
  return !!path && (pathKey(path) === pathKey(parent) || pathKey(path).startsWith(pathKey(parent) + '/'))
}

export interface FileNotice {
  order: number
  tabId: string
  filePath: string
  text: string
}

export interface FileComparison {
  notice: FileNotice
  currentText: string
  diskText: string
}

// Order by the originating event, even when an earlier save fails late.
let noticeOrder = 0
const fileNotices = shallowReactive(new Map<string, FileNotice>())
const busyNotices = shallowReactive(new Set<FileNotice>())

function tabAtPath(key: string): Tab | undefined {
  return state.tabs.find(tab => tab.filePath && pathKey(tab.filePath) === key)
}

function latestFileNotice(): FileNotice | undefined {
  if (state.notice) return
  let latest: FileNotice | undefined
  for (const notice of fileNotices.values()) {
    if (!latest || notice.order > latest.order) latest = notice
  }
  return latest
}

function notifyFile(tab: Tab, text: string, order = ++noticeOrder): void {
  if (!tab.filePath) return
  fileNotices.set(tab.id, { order, tabId: tab.id, filePath: tab.filePath, text })
}

function noticeOwner(notice: FileNotice): Tab | undefined {
  if (fileNotices.get(notice.tabId) !== notice) return
  const tab = tabAtPath(pathKey(notice.filePath))
  return tab?.id === notice.tabId ? tab : undefined
}

function dismissFileNotice(notice: FileNotice): void {
  if (fileNotices.get(notice.tabId) === notice) fileNotices.delete(notice.tabId)
}

function pruneFileNotices(): void {
  for (const notice of fileNotices.values()) if (!noticeOwner(notice)) dismissFileNotice(notice)
}

function externalChange(filePath: string): void {
  const tab = tabAtPath(pathKey(filePath))
  if (!tab) return
  state.notice = null
  notifyFile(tab, t('notice.externalChange', { name: tab.title }))
}

async function withTabIO(tab: Tab, operation: () => Promise<boolean>): Promise<boolean> {
  const pending = Promise.all([pendingSaves.get(tab), pendingMoves.get(tab)])
    .catch(() => false)
    .then(() => state.tabs.includes(tab) && operation())
  pendingSaves.set(tab, pending)
  try { return await pending } finally {
    if (pendingSaves.get(tab) === pending) pendingSaves.delete(tab)
  }
}

// Muya batches input until the next frame. Flush before taking a snapshot
// and before committing a disk read, including edits made while I/O ran.
function flushActiveEdits(tab: Tab): void {
  if (state.activeId === tab.id && state.viewMode === 'wysiwyg' && !tab.readingMode) {
    const editor = (window as unknown as { __inkdownMuya?: { flush(): void } }).__inkdownMuya
    editor?.flush()
  }
}

// Recheck after the destination loads: typing, auto-save and closing the
// original tab must never replace newer work with a stale snapshot.
export async function moveToWindow(tab: Tab, drag: boolean): Promise<void> {
  let prepared = 0
  try {
    await Promise.all([pendingSaves.get(tab), pendingMoves.get(tab)])
    if (!state.tabs.includes(tab)) return
    flushActiveEdits(tab)
    const { filePath, title, content, savedContent, mtimeMs, readingMode } = tab
    const view = closedTabEditor.capture?.(tab) ?? { mode: state.viewMode, columns: state.wysiwygColumns }
    const snapshot: TabTransfer = {
      document: { filePath, title, content, savedContent, mtimeMs, readingMode },
      view: JSON.parse(JSON.stringify(view))
    }
    prepared = await window.inkdown.prepareTab(snapshot, drag)
    if (prepared === 0) return
    const unchanged = () => {
      flushActiveEdits(tab)
      return state.tabs.includes(tab) && !pendingSaves.has(tab) && !pendingMoves.has(tab) &&
        tab.content === content && tab.filePath === filePath && tab.savedContent === savedContent &&
        tab.title === title && tab.mtimeMs === mtimeMs && tab.readingMode === readingMode
    }
    if (prepared > 0 && await window.inkdown.finishTab(prepared, unchanged()) && unchanged()) {
      if (state.tabs.length === 1) createTab()
      closeTab(tab.id, true)
      return
    }
  } catch {
    if (prepared > 0) await window.inkdown.finishTab(prepared, false).catch(() => {})
  }
  if (state.tabs.includes(tab)) state.notice = { text: t('tab.transferFailed') }
}

/** 文件读写与标签页管理。所有磁盘操作都经由 preload 桥接。 */
export function useFile() {
  async function openPath(filePath: string, options: { activate?: boolean } = {}): Promise<void> {
    const activate = options.activate !== false
    const key = pathKey(filePath)
    while (writingPaths.has(key)) await writingPaths.get(key)!.done.catch(() => false)
    const existing = tabAtPath(key)
    if (existing) {
      if (activate) {
        state.activeId = existing.id
        pushRecent(existing.filePath!)
      }
      return
    }
    if (openingFiles.has(key)) {
      await openingFiles.get(key)
      const opened = state.tabs.find(tab => tab.filePath && pathKey(tab.filePath) === key)
      if (activate && opened) {
        state.activeId = opened.id
        pushRecent(opened.filePath!)
      }
      return
    }
    const opening = (async () => {
      const file = await window.inkdown.readFile(filePath)
      // 超大文件由主进程先询问；用户选择不打开时返回 null，
      // 这里直接放弃，不创建标签、不记入最近打开。
      if (!file) return
      const { content, mtimeMs } = file
      const tab = createTabFromFile(filePath, content, mtimeMs)
      state.tabs.push(tab)
      if (activate) state.activeId = tab.id
      if (state.deferredSessionFiles.length) {
        state.deferredSessionFiles = state.deferredSessionFiles.filter(path => pathKey(path) !== key)
      }
      void window.inkdown.watch(filePath)
      if (activate) pushRecent(filePath)
    })()
    openingFiles.set(key, opening)
    try { await opening } finally { openingFiles.delete(key) }
  }

  /**
   * Restore tab data first; build only the editor that will actually be shown.
   *
   * 恢复数量有上限：会话记录里可能有几十个标签，一次性全开会把启动拖慢。
   * 超出部分仍保留在记录里（下次手动打开即可），但不自动打开，
   * 并给用户一条提示说明还有多少没恢复。
   */
  async function restoreSessionFiles(session: { files: string[]; activeFile?: string | null }): Promise<void> {
    const activeBefore = state.activeId
    let lastOpened: Tab | undefined
    const activeFile = session.activeFile
    const requestedKey = activeFile ? pathKey(activeFile) : null
    const unique = new Map(session.files.map(path => [pathKey(path), path]))
    const ordered = [...unique.values()]
    if (requestedKey && unique.has(requestedKey)) {
      ordered.splice(ordered.findIndex(path => pathKey(path) === requestedKey), 1)
      ordered.unshift(unique.get(requestedKey)!)
    }
    const files = ordered.slice(0, MAX_RESTORE_TABS)
    state.deferredSessionFiles = ordered.slice(MAX_RESTORE_TABS)
    for (const filePath of files) {
      try {
        if (!(await window.inkdown.exists(filePath))) continue
        await openPath(filePath, { activate: false })
        lastOpened = state.tabs.find(tab => tab.filePath && pathKey(tab.filePath) === pathKey(filePath))
        if (lastOpened && !activeBefore && !state.activeId && requestedKey === pathKey(filePath)) {
          state.activeId = lastOpened.id
        }
      } catch { /* Missing or unavailable files must not prevent restoring others. */ }
    }
    const requested = activeFile ? state.tabs.find(tab => tab.filePath && pathKey(tab.filePath) === pathKey(activeFile)) : undefined
    const target = requested ?? (lastOpened && state.tabs.includes(lastOpened) ? lastOpened : state.tabs.at(-1))
    // Do not steal focus if the user has already selected another tab while I/O ran.
    if (target && state.activeId === activeBefore) state.activeId = target.id
    // Retain the user's tab order even though the visible document loaded first.
    const rank = new Map(session.files.map((path, i) => [pathKey(path), i]))
    const restored = state.tabs.filter(tab => tab.filePath && rank.has(pathKey(tab.filePath)))
      .sort((a, b) => rank.get(pathKey(a.filePath!))! - rank.get(pathKey(b.filePath!))!)
    let index = 0
    state.tabs = state.tabs.map(tab => tab.filePath && rank.has(pathKey(tab.filePath)) ? restored[index++] : tab)
  }

  async function restoreMoreTabs(): Promise<void> {
    for (const path of state.deferredSessionFiles.slice(0, MAX_RESTORE_TABS)) {
      try {
        if (await window.inkdown.exists(path)) await openPath(path, { activate: false })
        state.deferredSessionFiles = state.deferredSessionFiles.filter(p => pathKey(p) !== pathKey(path))
      } catch (error) {
        state.notice = { text: t('file.openFailed', { name: baseName(path), error: String(error) }) }
      }
    }
  }

  async function openDialog(): Promise<void> {
    const paths: string[] = await window.inkdown.openFileDialog()
    for (const path of paths) {
      try { await openPath(path) }
      catch (error) { state.notice = { text: t('file.openFailed', { name: baseName(path), error: String(error) }) } }
    }
  }

  async function saveTab(tab: Tab | undefined = getActiveTab(), forceDialog = false): Promise<boolean> {
    if (!tab) return false
    // createTab may return the raw object. Queue I/O on the store's tab.
    const owner = state.tabs.find(item => item.id === tab.id)
    if (!owner) return false
    const previous = fileNotices.get(owner.id)
    const previousMessage = state.notice
    const order = ++noticeOrder
    try {
      return await withTabIO(owner, () => writeTab(owner, forceDialog))
    } catch (error) {
      if (state.tabs.includes(owner) && fileNotices.get(owner.id) === previous) {
        const text = t('notice.saveFailed', { name: owner.title, error: String(error) })
        if (String(error).includes(t('notice.saveConflict')) && owner.filePath) {
          if (state.notice === previousMessage) state.notice = null
          notifyFile(owner, text, order)
        } else if (state.notice === previousMessage && (latestFileNotice()?.order ?? 0) <= order) {
          state.notice = { text }
        }
      }
      return false
    }
  }

  async function writeTab(tab: Tab, forceDialog: boolean, copy?: FileNotice): Promise<boolean> {
    const choosingPath = !tab.filePath || forceDialog
    const valid = () => state.tabs.includes(tab) && (!copy || !!noticeOwner(copy))
    while (valid()) {
      const target = choosingPath
        ? await window.inkdown.saveAsDialog(tab.title.endsWith('.md') ? tab.title : `${tab.title}.md`)
        : tab.filePath
      if (!target || !valid()) return false
      const key = pathKey(target)
      // An Open that started first may still be reading its future tab.
      while (openingFiles.has(key)) await openingFiles.get(key)!.catch(() => {})
      if (!valid()) return false
      const owner = tabAtPath(key) ?? writingPaths.get(key)?.tab
      if (owner && (owner.id !== tab.id || copy)) {
        const choice = await window.inkdown.messageBox(t('file.destinationInUse'), target,
          [t('file.switchToTab'), t('file.chooseName'), t('dialog.cancel')])
        if (!valid()) return false
        if (choice === 1) continue
        if (choice === 0 && state.tabs.includes(owner)) state.activeId = owner.id
        return false
      }

      flushActiveEdits(tab)
      const snapshot = tab.content
      const content = settings.lineEnding === 'crlf'
        ? snapshot.replace(/\r?\n/g, '\r\n') : snapshot.replace(/\r\n/g, '\n')
      const expected = tab.filePath && pathKey(tab.filePath) === key ? tab.savedContent : undefined
      const done = (async () => {
        const { mtimeMs } = await window.inkdown.writeFile(target, content, expected)
        if (!copy && state.tabs.includes(tab)) {
          tab.filePath = target
          tab.title = baseName(target)
          tab.savedContent = snapshot
          tab.mtimeMs = mtimeMs
          void window.inkdown.watch(target)
        }
        if (choosingPath) pushRecent(target)
        if (copy && noticeOwner(copy)) {
          fileNotices.set(tab.id, { ...copy, text: t('file.copyWritten', { name: tab.title, path: target }) })
        }
        return true
      })()
      writingPaths.set(key, { tab, done })
      try { return await done } finally { writingPaths.delete(key) }
    }
    return false
  }

  async function readFileComparison(notice: FileNotice): Promise<FileComparison | null> {
    if (!noticeOwner(notice) || busyNotices.has(notice)) return null
    busyNotices.add(notice)
    try {
      const disk = await window.inkdown.readFile(notice.filePath)
      const tab = noticeOwner(notice)
      if (!disk || !tab) return null
      // Include input received while the file was being read.
      flushActiveEdits(tab)
      return { notice, currentText: tab.content, diskText: disk.content }
    } catch (error) {
      const tab = noticeOwner(notice)
      if (tab) fileNotices.set(tab.id, { ...notice, text: t('file.compareFailed', { name: tab.title, error: String(error) }) })
      return null
    } finally {
      busyNotices.delete(notice)
    }
  }

  async function resolveFileNotice(notice: FileNotice, action: 'reload' | 'copy', refreshEditor: () => void): Promise<void> {
    const tab = noticeOwner(notice)
    if (!tab || busyNotices.has(notice)) return
    busyNotices.add(notice)
    try {
      flushActiveEdits(tab)
      const { content, savedContent, mtimeMs } = tab
      const unchanged = () => {
        flushActiveEdits(tab)
        return !!noticeOwner(notice) && tab.content === content && tab.savedContent === savedContent && tab.mtimeMs === mtimeMs
      }
      await withTabIO(tab, async () => {
        if (!noticeOwner(notice)) return false
        if (action === 'copy') return writeTab(tab, true, notice)
        if (!unchanged()) return false
        if (isDirty(tab)) {
          const answer = await window.inkdown.messageBox(t('notice.reloadDirty'), notice.filePath,
            [t('notice.reload'), t('dialog.cancel')])
          if (answer !== 0 || !unchanged()) return false
        }
        const file = await window.inkdown.readFile(notice.filePath)
        if (!file || !unchanged()) return false
        tab.content = file.content.replace(/\r\n/g, '\n')
        tab.savedContent = tab.content
        tab.mtimeMs = file.mtimeMs
        if (tab.id === state.activeId) refreshEditor()
        dismissFileNotice(notice)
        return true
      })
    } catch (error) {
      if (noticeOwner(notice)) {
        const key = action === 'copy' ? 'notice.saveFailed' : 'file.reloadFailed'
        fileNotices.set(tab.id, { ...notice, text: t(key, { name: tab.title, error: String(error) }) })
      }
    } finally {
      busyNotices.delete(notice)
    }
  }

  async function saveAll(): Promise<boolean> {
    let ok = true
    for (const tab of state.tabs) {
      if (isDirty(tab)) ok = (await saveTab(tab)) && ok
    }
    return ok
  }

  /**
   * 关闭前的保存确认：保存 / 不保存 / 取消。
   * 返回 false 表示用户取消，调用方应中止关闭动作。
   */
  async function confirmClose(tab: Tab): Promise<boolean> {
    if (!isDirty(tab)) return true
    const answer = await window.inkdown.messageBox(
      t('dialog.saveChanges'),
      t('dialog.saveChangesDetail', { name: tab.title }),
      [t('dialog.save'), t('dialog.dontSave'), t('dialog.cancel')]
    )
    if (answer === 0) return (await saveTab(tab)) && !isDirty(tab)
    if (answer === 1) return true
    return false
  }

  /** 打开文件夹作为工作区，供文件树使用。 */
  async function openFolder(): Promise<void> {
    const dir = await window.inkdown.openFolderDialog()
    if (!dir) return
    state.workspace = dir
    state.sidebarVisible = true
    state.sidebarTab = 'files'
  }

  async function refreshWorkspace(): Promise<void> {
    if (!state.workspace) return
    state.workspace = await window.inkdown.readDir(state.workspace.path, 1)
  }

  async function renamePath(oldPath: string, newPath: string): Promise<void> {
    const affected = state.tabs.filter((tab) => belongsTo(tab.filePath, oldPath))
    const previous = affected.flatMap((tab) => [pendingSaves.get(tab), pendingMoves.get(tab)])
    const moving = (async () => {
      await Promise.all(previous)
      await window.inkdown.rename(oldPath, newPath)
      updateRecentPath(oldPath, newPath)
      for (const tab of affected) {
        if (!belongsTo(tab.filePath, oldPath)) continue
        const oldFile = tab.filePath!
        tab.filePath = newPath + oldFile.slice(oldPath.length)
        tab.title = baseName(tab.filePath)
        await window.inkdown.unwatch(oldFile)
        await window.inkdown.watch(tab.filePath)
      }
    })()
    for (const tab of affected) pendingMoves.set(tab, moving)
    try { await moving } finally {
      for (const tab of affected) if (pendingMoves.get(tab) === moving) pendingMoves.delete(tab)
    }
  }

  async function removePath(target: string): Promise<boolean> {
    const affected = state.tabs.filter((tab) => belongsTo(tab.filePath, target))
    for (const tab of affected) if (!(await confirmClose(tab))) return false
    await Promise.all(affected.map((tab) => pendingSaves.get(tab)))
    await window.inkdown.remove(target)
    updateRecentPath(target)
    for (const tab of affected) closeTab(tab.id)
    return true
  }

  return { fileNotices, latestFileNotice, busyNotices, readFileComparison, externalChange, dismissFileNotice, pruneFileNotices, resolveFileNotice,
    openPath, restoreSessionFiles, restoreMoreTabs, openDialog, saveTab, saveAll, confirmClose, openFolder, refreshWorkspace, renamePath, removePath }
}

export function baseName(p: string): string {
  const parts = p.split(/[\\/]/)
  return parts[parts.length - 1] || p
}

function createTabFromFile(filePath: string, content: string, mtimeMs: number): Tab {
  content = content.replace(/\r\n/g, '\n')
  return {
    id: `tab-${Math.random().toString(36).slice(2, 10)}`,
    filePath,
    title: baseName(filePath),
    content,
    savedContent: content,
    mtimeMs,
    cursor: null,
    scrollTop: 0,
    readingMode: settings.openInReadingMode,
    readingHistory: [],
    readingFuture: []
  }
}
