import { reactive, ref } from 'vue'
import { translate } from '../../../shared/i18n'
import { currentLocale } from '../composables/useI18n'

import type { ReadingPosition } from '../editor/reading'

export type ViewMode = 'wysiwyg' | 'source' | 'split'

/** 源码模式坐标：行号与列号（与 muya 的 setCursorByOffset 一致）。 */
export interface SourcePos {
  line: number
  ch: number
}

/** 编辑器光标：两端都可能为空（例如无选区时）。 */
export interface EditorCursor {
  anchor: SourcePos | null
  focus: SourcePos | null
}

export type UpdatePhase =
  | 'idle'
  | 'checking'
  | 'available'
  | 'downloading'
  | 'ready'
  | 'up-to-date'
  | 'error'
  | 'dev'

export interface UpdateStatus {
  phase: UpdatePhase
  current: string
  version: string
  percent: number
  message: string
  autoCheck: boolean
}

export interface Tab {
  id: string
  filePath: string | null
  title: string
  content: string
  savedContent: string
  mtimeMs: number
  /** 光标位置（源码模式行列坐标），切标签时用于恢复 */
  cursor: EditorCursor | null
  scrollTop: number
  readingMode: boolean
  readingHistory: ReadingPosition[]
  readingFuture: ReadingPosition[]
}

let tabSeq = 0
function nextId(): string {
  tabSeq += 1
  return `tab-${tabSeq}`
}

export interface OutlineItem {
  /** 标题层级 1-6 */
  level: number
  /** 标题纯文本 */
  text: string
  /** 标题 HTML（含行内标记），用于大纲中显示富文本 */
  html: string
  /** muya 生成的稳定锚点 id，用于点击跳转 */
  slug: string
  /** GitHub 风格锚点，与 HTML 导出一致 */
  githubSlug: string
  /**
   * 该标题在 Markdown 源码中的行号（0 起）。
   * 用于按滚动位置算「当前所在章节」，三种视图模式共用。
   * 解析失败时缺省，此时该标题不参与当前位置计算。
   */
  line?: number
}

/** 全局响应式状态：标签页、侧边栏、视图选项、设置。 */
export const state = reactive({
  tabs: [] as Tab[],
  activeId: '' as string,
  deferredSessionFiles: [] as string[],
  sidebarVisible: true,
  sidebarTab: 'files' as 'files' | 'outline',
  outline: [] as OutlineItem[],
  /**
   * 大纲中「当前所在章节」的下标；-1 表示未定位。
   * 与 readingHeadingIndex 分开：那个只在阅读态更新，
   * 这个由滚动位置驱动，三种视图模式都可用。
   */
  outlineActiveIndex: -1,
  readingHeadingIndex: -1,
  get readingCanGoBack(): boolean {
    return !!this.tabs.find(tab => tab.id === this.activeId)?.readingHistory.length
  },
  get readingCanGoForward(): boolean {
    return !!this.tabs.find(tab => tab.id === this.activeId)?.readingFuture?.length
  },
  workspace: null as { path: string; name: string; children: any[] } | null,
  viewMode: 'wysiwyg' as ViewMode,
  wysiwygColumns: false,
  /**
   * 所见即所得下是否处于「阅读（只读）」状态。
   *
   * 默认 false —— 打开就能编辑。切成 true 后正文变为可选中、可复制、
   * 不响应输入；再切回即可继续编辑。与 viewMode 相互独立：
   * viewMode 决定用哪种视图，readingMode 决定当前视图能否编辑。
   */
  get readingMode(): boolean {
    return this.viewMode === 'wysiwyg' && !!this.tabs.find(tab => tab.id === this.activeId)?.readingMode
  },
  set readingMode(enabled: boolean) {
    const tab = this.tabs.find(tab => tab.id === this.activeId)
    if (tab) tab.readingMode = enabled
  },
  focusMode: false,
  typewriterMode: false,
  theme: 'light' as 'light' | 'dark' | 'github' | 'newsprint' | 'night',
  zoom: 1,
  wordCount: 0,
  selectionWordCount: null as number | null,
  charCount: 0,
  findVisible: false,
  findMode: 'find' as 'find' | 'replace',
  /**
   * 当前查找关键词与选项。
   * 放在 store 里是为了切标签后能重新执行搜索：
   * 内核在 setContent（切标签会触发）时会 reset 搜索状态，匹配会丢失。
   */
  findKeyword: '',
  findOptions: { isRegexp: false, isCaseSensitive: false, isWholeWord: false },
  preferencesVisible: false,
  aboutVisible: false,
  shortcutsVisible: false,
  /** 全库搜索面板是否可见。 */
  folderSearchVisible: false,
  /** 命令面板是否可见。 */
  paletteVisible: false,
  statusMessage: '',
  /** 非阻塞提示条：用于外部改动等需要告知但不打断写作的情况 */
  notice: null as { text: string; action?: string; filePath?: string } | null,
  sourceContent: '',
  quitConfirmed: false,
  updateStatus: {
    phase: 'idle',
    current: '',
    version: '',
    percent: 0,
    message: '',
    autoCheck: true
  } as UpdateStatus
})

export function getActiveTab(): Tab | undefined {
  return state.tabs.find((t) => t.id === state.activeId)
}

/** 未命名标签的显示名（随界面语言）。 */
export function untitledLabel(): string {
  return translate(currentLocale.value, 'tab.untitled')
}

export function createTab(partial: Partial<Tab> = {}): Tab {
  const tab: Tab = {
    id: nextId(),
    filePath: null,
    title: untitledLabel(),
    content: '',
    savedContent: '',
    mtimeMs: 0,
    cursor: null,
    scrollTop: 0,
    readingHistory: [],
    readingFuture: [],
    readingMode: false,
    ...partial
  }
  state.tabs.push(tab)
  state.activeId = tab.id
  return tab
}

export interface ClosedTabView {
  mode: ViewMode
  columns: boolean
  position?: ReadingPosition
  cursor?: Pick<import('@muyajs/core').IPublicCursorInput, 'anchorPath' | 'anchor' | 'focusPath' | 'focus'> | null
  selection?: { start: number; end: number; direction: 'forward' | 'backward' | 'none' }
}

export interface TabTransfer {
  document: Pick<Tab, 'filePath' | 'title' | 'content' | 'savedContent' | 'mtimeMs' | 'readingMode'>
  view: ClosedTabView
}

// EditorHost owns the live viewport. Closed entries keep only paths and coordinates.
export const closedTabEditor: {
  capture?(tab: Tab): ClosedTabView | undefined
  restore?(tab: Tab, view: ClosedTabView): Promise<void>
} = {}
export const closedTabs: { path: string; index: number; reading: boolean; view: ClosedTabView }[] = []

export function closeTab(id: string, moved = false): void {
  const index = state.tabs.findIndex((t) => t.id === id)
  if (index === -1) return
  const tab = state.tabs[index]
  if (!moved && tab.filePath) {
    const key = pathKey(tab.filePath)
    const previous = closedTabs.findIndex(entry => pathKey(entry.path) === key)
    if (previous !== -1) closedTabs.splice(previous, 1)
    closedTabs.push({
      path: tab.filePath, index, reading: tab.readingMode,
      view: closedTabEditor.capture?.(tab) ?? { mode: state.viewMode, columns: state.wysiwygColumns }
    })
    if (closedTabs.length > 20) closedTabs.shift()
  }
  state.tabs.splice(index, 1)
  if (state.activeId === id) {
    const next = state.tabs[index] ?? state.tabs[index - 1]
    state.activeId = next ? next.id : ''
  }
}

export function isDirty(tab: Tab | undefined): boolean {
  return !!tab && tab.content !== tab.savedContent
}

/**
 * 把标签 fromId 移动到 toId 之前或之后（拖拽排序）。
 * 只调整顺序，保持用户当前编辑的文档。
 */
export function moveTab(fromId: string, toId: string, before: boolean): void {
  const from = state.tabs.findIndex((t) => t.id === fromId)
  const to = state.tabs.findIndex((t) => t.id === toId)
  if (from === -1 || to === -1 || from === to) return

  const ordered = state.tabs.slice()
  const [moved] = ordered.splice(from, 1)
  const target = to - (from < to ? 1 : 0)
  ordered.splice(before ? target : target + 1, 0, moved)
  state.tabs = ordered
}

/**
 * 标签显示名：有未保存改动时在文件名后加 `*`（编辑器惯例）。
 * 未命名文档同样适用。
 */
export function tabLabel(tab: Tab | undefined): string {
  if (!tab) return ''
  return isDirty(tab) ? `${tab.title} *` : tab.title
}

export function hasUnsavedTabs(): boolean {
  return state.tabs.some((t) => isDirty(t))
}

/** 设置持久化到 localStorage，跨会话保留主题/视图偏好。 */
export const settings = reactive({
  fontSize: 16,
  lineHeight: 1.7,
  editorFontFamily: '',
  codeFontSize: 14,
  codeFontFamily: '',
  autoSave: true,
  /** 自动保存防抖延迟（毫秒） */
  autoSaveDelay: 1500,
  /**
   * 打开已有文档时默认进入阅读模式。
   * 只影响「打开文件」，新建的空文档仍保持编辑态（否则没法直接写）。
   */
  openInReadingMode: true,
  orbEnabled: false,
  orbMenuOpacity: 0.96,
  orbFontSize: 12,
  orbAnimations: true,
  /** 存盘时使用的行尾符 */
  lineEnding: 'lf' as 'lf' | 'crlf',
  /** 源码预览：右侧预览跟随左侧源码光标滚动，把对应位置移到预览窗口中心 */
  splitSyncScroll: true,
  /** 源码预览：在右侧预览中标出光标所在的块 */
  splitHighlightBlock: true,
  autoPairBracket: true,
  autoPairMarkdownSyntax: true,
  autoPairQuote: true,
  tabSize: 4,
  listIndentation: 1,
  preferLooseListItem: true,
  bulletListMarker: '-',
  orderListDelimiter: '.',
  frontMatter: true,
  superSubScript: false,
  footnote: true,
  texMathDollars: true,
  texMathGfm: true,
  texMathSingleBackslash: false,
  texMathDoubleBackslash: false,
  highlightSyntax: true,
  codeBlockLineNumbers: false,
  wrapCodeBlocks: true,
  hideQuickInsertHint: false,
  hideLinkPopup: false,
  autoCheck: true,
  /** 启动时自动检查应用更新（与上面内核的 autoCheck 无关）。 */
  autoCheckUpdate: true,
  spellcheckEnabled: false,
  spellcheckHideMarks: true,
  multilineBlockquote: true,
  githubAlerts: true,
  softNewlineAsSpace: false,
  autoMoveCheckedToEnd: false,
  disableHtml: false,
  mermaidTheme: 'default',
  vegaTheme: 'latimes',
  plantumlServer: 'https://www.plantuml.com/plantuml',
  sequenceTheme: 'hand' as 'hand' | 'simple'
})

export const STORAGE_KEY = 'inkdown-settings'

export function loadSettings(): void {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (raw) Object.assign(settings, JSON.parse(raw))
  } catch {
    /* 忽略损坏的设置 */
  }
  const t = localStorage.getItem('inkdown-theme')
  if (t) state.theme = t as typeof state.theme
  const z = localStorage.getItem('inkdown-zoom')
  if (z) state.zoom = Number(z) || 1
}

export function persistSettings(): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings))
  } catch {
    /* 存储不可用时忽略 */
  }
}

export function persistView(): void {
  localStorage.setItem('inkdown-theme', state.theme)
  localStorage.setItem('inkdown-zoom', String(state.zoom))
}

/** 最近打开的文件列表，用于「文件」菜单与欢迎页。 */
export const recentFiles = ref<string[]>([])

export function pathKey(path: string): string {
  const normalized = path.replace(/\\/g, '/').replace(/\/$/, '')
  return /^(?:[a-z]:|\/\/)/i.test(normalized) ? normalized.toLowerCase() : normalized
}

function uniqueRecentPaths(paths: unknown[]): string[] {
  const seen = new Set<string>()
  const recent: string[] = []
  for (const path of paths) {
    if (typeof path !== 'string' || !path) continue
    const key = pathKey(path)
    if (seen.has(key)) continue
    seen.add(key)
    recent.push(path)
    if (recent.length === 12) break
  }
  return recent
}

function writeRecent(paths: string[]): void {
  recentFiles.value = uniqueRecentPaths(paths)
  try {
    localStorage.setItem('inkdown-recent', JSON.stringify(recentFiles.value))
  } catch {
    /* ignore */
  }
}

export function pushRecent(filePath: string): void {
  if (recentFiles.value[0] !== filePath) writeRecent([filePath, ...recentFiles.value])
}

export function removeRecent(filePath: string): void {
  const key = pathKey(filePath)
  writeRecent(recentFiles.value.filter(path => pathKey(path) !== key))
}

/** Update the entire history after a successful tree operation, including closed documents. */
export function updateRecentPath(oldPath: string, newPath?: string): void {
  const oldKey = pathKey(oldPath)
  const prefixLength = oldPath.replace(/[\\/]+$/, '').length
  const separator = newPath?.includes('\\') ? '\\' : '/'
  const paths: string[] = []
  for (const path of recentFiles.value) {
    const key = pathKey(path)
    if (key !== oldKey && !key.startsWith(oldKey + '/')) paths.push(path)
    else if (newPath) paths.push(newPath + path.slice(prefixLength).replace(/[\\/]/g, separator))
  }
  writeRecent(paths)
}

export function loadRecent(): void {
  try {
    const raw = localStorage.getItem('inkdown-recent')
    const paths: unknown = raw ? JSON.parse(raw) : []
    if (Array.isArray(paths)) recentFiles.value = uniqueRecentPaths(paths)
  } catch {
    /* ignore */
  }
}

/** 清除最近打开记录。 */
export function clearRecent(): void {
  recentFiles.value = []
  try {
    localStorage.removeItem('inkdown-recent')
  } catch {
    /* ignore */
  }
}

/* ------------------------------ 会话恢复 ------------------------------ */

const SESSION_KEY = 'inkdown-session'

/** 上次退出时打开的标签页（文件路径），重启后据此恢复。 */
export interface SessionSnapshot {
  files: string[]
  activeFile: string | null
}

/** 记录当前会话：只保存已落盘的标签，未命名文档不参与恢复。 */
export function persistSession(): void {
  try {
    const files = state.tabs.map((t) => t.filePath).filter((p): p is string => !!p)
    const active = getActiveTab()?.filePath ?? null
    localStorage.setItem(SESSION_KEY, JSON.stringify({ files: [...files, ...state.deferredSessionFiles], activeFile: active }))
  } catch {
    /* ignore */
  }
}

export function loadSession(): SessionSnapshot | null {
  try {
    const raw = localStorage.getItem(SESSION_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as SessionSnapshot
    if (!Array.isArray(parsed.files)) return null
    return {
      files: parsed.files.filter((file): file is string => typeof file === 'string' && !!file),
      activeFile: typeof parsed.activeFile === 'string' ? parsed.activeFile : null
    }
  } catch {
    return null
  }
}

export function clearSession(): void {
  try {
    localStorage.removeItem(SESSION_KEY)
  } catch {
    /* ignore */
  }
}

export const legacyRecoveryKey = 'inkdown-recovery-v1'
