/**
 * 本批新增功能的文案。
 *
 * 主词典 src/shared/i18n.ts 由另一条并行工作流在修改，
 * 为避免冲突，这里把新功能的词条单独存放，并在导入时**自动合并**进主词典，
 * 因此无需改动 i18n.ts 本体。
 *
 * 只要在渲染层（useI18n.ts）与主进程（locale.ts）各导入一次本模块，
 * 合并就会生效。
 */

import { DICTS, type Dict, type LocaleCode } from './i18n'

/* ------------------------------ 全库搜索 ------------------------------ */

const folderSearch: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'sidebar.currentFile': '当前文件',
    'search.folder': '在文件夹中查找',
    'search.folderPlaceholder': '在打开的文件夹中搜索…',
    'search.folderScope': '搜索范围：{path}',
    'search.folderNoFolder': '请先打开一个文件夹',
    'search.folderSearching': '搜索中…',
    'search.folderSummary': '{files} 个文件中有 {hits} 处命中',
    'search.folderEmpty': '没有找到匹配内容',
    'search.folderTruncated': '结果过多，仅显示前 {max} 条',
    'search.folderOpen': '打开',
    'search.folderReveal': '在文件树中定位',
    'search.folderCaseSensitive': '区分大小写',
    'search.folderRegexp': '正则'
  },
  en: {
    'sidebar.currentFile': 'Current file',
    'search.folder': 'Find in Folder',
    'search.folderPlaceholder': 'Search in the opened folder…',
    'search.folderScope': 'Scope: {path}',
    'search.folderNoFolder': 'Open a folder first',
    'search.folderSearching': 'Searching…',
    'search.folderSummary': '{hits} matches in {files} files',
    'search.folderEmpty': 'No matches found',
    'search.folderTruncated': 'Too many results, showing the first {max}',
    'search.folderOpen': 'Open',
    'search.folderReveal': 'Reveal in tree',
    'search.folderCaseSensitive': 'Match case',
    'search.folderRegexp': 'Regex'
  }
}

/* ------------------------------ 源码预览 ------------------------------ */

const splitView: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'view.splitPreview': '源码预览',
    'view.splitHint': '左侧编辑 Markdown 源码，右侧实时预览',
    'view.splitPreviewHead': '实时预览',
    'view.splitSourceHead': 'Markdown 源码',
    'view.splitSourceMeta': 'UTF-8 · {eol}',
    'view.splitSourcePosition': '第 {line} / {lines} 行 · {chars} 字符',
    'view.splitSyncScroll': '跟随光标',
    'view.splitSyncScrollHint': '左侧光标移动时，右侧预览滚动到对应位置并居中',
    'view.splitHighlightBlock': '标出位置',
    'view.splitHighlightBlockHint': '在右侧预览中突出显示光标所在的块'
  },
  en: {
    'view.splitPreview': 'Source Preview',
    'view.splitHint': 'Edit Markdown on the left, preview live on the right',
    'view.splitPreviewHead': 'Live Preview',
    'view.splitSourceHead': 'Markdown Source',
    'view.splitSourceMeta': 'UTF-8 · {eol}',
    'view.splitSourcePosition': 'Ln {line} / {lines} · {chars} chars',
    'view.splitSyncScroll': 'Follow cursor',
    'view.splitSyncScrollHint': 'Scroll the preview on the right to keep the cursor block centered',
    'view.splitHighlightBlock': 'Mark block',
    'view.splitHighlightBlockHint': 'Highlight the cursor block in the preview on the right'
  }
}

/* ------------------------------ 正文右键菜单 ------------------------------ */

const contextMenu: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'tableCopy.cell': '复制单元格值',
    'tableCopy.excel': '复制整表到 Excel',
    'tableCopy.copiedCell': '已复制单元格值',
    'tableCopy.copiedTable': '已复制整表，可粘贴到 Excel',
    'tableCopy.failed': '复制失败，请重试。',
    'ctx.copyMarkdown': '复制为 Markdown',
    'ctx.copyHtml': '复制为 HTML',
    'ctx.pastePlain': '粘贴为纯文本',
    'ctx.insertImage': '插入图片…',
    'ctx.insertTable': '插入表格',
    'ctx.insertMath': '插入公式块',
    'ctx.insertCode': '插入代码块',
    'ctx.duplicate': '复制当前段落',
    'ctx.deleteParagraph': '删除当前段落',
    'ctx.find': '查找…'
  },
  en: {
    'tableCopy.cell': 'Copy cell value',
    'tableCopy.excel': 'Copy entire table to Excel',
    'tableCopy.copiedCell': 'Cell value copied',
    'tableCopy.copiedTable': 'Table copied. Ready to paste into Excel.',
    'tableCopy.failed': 'Could not copy. Please try again.',
    'ctx.copyMarkdown': 'Copy as Markdown',
    'ctx.copyHtml': 'Copy as HTML',
    'ctx.pastePlain': 'Paste as Plain Text',
    'ctx.insertImage': 'Insert Image…',
    'ctx.insertTable': 'Insert Table',
    'ctx.insertMath': 'Insert Math Block',
    'ctx.insertCode': 'Insert Code Block',
    'ctx.duplicate': 'Duplicate Paragraph',
    'ctx.deleteParagraph': 'Delete Paragraph',
    'ctx.find': 'Find…'
  }
}

/* ------------------------------ 拖拽 ------------------------------ */

const drag: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'tab.dragHint': '拖动可调整标签顺序',
    'tree.dragHint': '拖动可移动文件，或拖到文件夹上移入',
    'tree.errMove': '移动失败：{msg}',
    'tree.errExists': '目标位置已存在「{name}」'
  },
  en: {
    'tab.dragHint': 'Drag to reorder tabs',
    'tree.dragHint': 'Drag to move a file, or drop onto a folder',
    'tree.errMove': 'Move failed: {msg}',
    'tree.errExists': '"{name}" already exists at the destination'
  }
}

/* ------------------------------ 命令面板 ------------------------------ */

const palette: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'palette.title': '命令面板',
    'palette.placeholder': '输入命令名称…',
    'palette.empty': '没有匹配的命令',
    'palette.hint': '↑↓ 选择 · Enter 执行 · Esc 关闭'
  },
  en: {
    'palette.title': 'Command Palette',
    'palette.placeholder': 'Type a command name…',
    'palette.empty': 'No matching commands',
    'palette.hint': '↑↓ to select · Enter to run · Esc to close'
  }
}

/* ------------------------------ 合并 ------------------------------ */

/* ------------------------------ 悬浮球环形菜单 ------------------------------ */

const orbDict: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'orb.title': '快速插入',
    'orb.hint': '悬停展开，拖动可移动，右键关闭',
    'orb.dragging': '拖动中 · 松开后移动位置',
    'orb.heading': '标题',
    'orb.text': '文字',
    'orb.structure': '结构',
    'orb.media': '媒体',
    'orb.h1': '一级标题',
    'orb.h2': '二级标题',
    'orb.h3': '三级标题',
    'orb.h4': '四级标题',
    'orb.h5': '五级标题',
    'orb.h6': '六级标题',
    'orb.list': '列表',
    'orb.ul': '无序列表',
    'orb.ol': '有序列表',
    'orb.task': '任务列表',
    'orb.nestedList': '嵌套列表',
    'orb.code': '代码',
    'orb.codeJs': 'JS 代码',
    'orb.codePy': 'Python',
    'orb.mermaid': 'Mermaid',
    'orb.plantuml': 'PlantUML',
    'orb.inlineDiffAdd': '新增标记',
    'orb.inlineDiffDel': '删除标记',
    'orb.math': '公式块',
    'orb.table': '表格',
    'orb.quote': '引用',
    'orb.hr': '分隔线',
    'orb.image': '图片',
    'orb.link': '链接',
    'orb.strong': '加粗',
    'orb.emphasis': '斜体',
    'orb.strike': '删除线',
    'orb.inlineCode': '行内代码',
    'orb.highlight': '高亮',
    'orb.inlineMath': '行内公式',
    'orb.superscript': '上标',
    'orb.subscript': '下标',
    'orb.underline': '下划线',
    'orb.kbd': '按键',
    'orb.frontmatter': 'Front Matter',
    'orb.frontmatterExists': '文档开头已经有 Front Matter',
    'orb.callout': '提示块',
    'orb.details': '折叠块',
    'orb.footnote': '脚注',
    'orb.toc': '目录',
    'orb.tocEmpty': '暂无标题',
    'orb.refLink': '引用式链接',
    'orb.htmlBlock': 'HTML 块',
    'orb.video': '视频',
    'orb.audio': '音频',
    'orb.timeGroup': '日期',
    'orb.time': '当前时间',
    'orb.date': '当前日期',
    'orb.weekday': '星期',
    'orb.advanced': '快捷操作',
    'orb.save': '保存文档',
    'orb.exportPdf': '导出 PDF',
    'orb.exportDocx': '导出 Word',
    'orb.find': '查找替换',
    'orb.theme': '切换主题',
    'orb.sidebar': '侧边栏'
  },
  en: {
    'orb.title': 'Quick insert',
    'orb.hint': 'Hover to open, drag to move, right-click to hide',
    'orb.dragging': 'Dragging · release to move',
    'orb.heading': 'Heading',
    'orb.text': 'Text',
    'orb.structure': 'Structure',
    'orb.media': 'Media',
    'orb.h1': 'Heading 1',
    'orb.h2': 'Heading 2',
    'orb.h3': 'Heading 3',
    'orb.h4': 'Heading 4',
    'orb.h5': 'Heading 5',
    'orb.h6': 'Heading 6',
    'orb.list': 'List',
    'orb.ul': 'Bullet List',
    'orb.ol': 'Numbered List',
    'orb.task': 'Task List',
    'orb.nestedList': 'Nested List',
    'orb.code': 'Code',
    'orb.codeJs': 'JavaScript',
    'orb.codePy': 'Python',
    'orb.mermaid': 'Mermaid',
    'orb.plantuml': 'PlantUML',
    'orb.inlineDiffAdd': 'Addition Mark',
    'orb.inlineDiffDel': 'Deletion Mark',
    'orb.math': 'Math Block',
    'orb.table': 'Table',
    'orb.quote': 'Quote',
    'orb.hr': 'Divider',
    'orb.image': 'Image',
    'orb.link': 'Link',
    'orb.strong': 'Bold',
    'orb.emphasis': 'Italic',
    'orb.strike': 'Strike',
    'orb.inlineCode': 'Inline Code',
    'orb.highlight': 'Highlight',
    'orb.inlineMath': 'Inline Math',
    'orb.superscript': 'Superscript',
    'orb.subscript': 'Subscript',
    'orb.underline': 'Underline',
    'orb.kbd': 'Keyboard Key',
    'orb.frontmatter': 'Front Matter',
    'orb.frontmatterExists': 'Front matter already exists at the top',
    'orb.callout': 'Callout',
    'orb.details': 'Details',
    'orb.footnote': 'Footnote',
    'orb.toc': 'Table of Contents',
    'orb.tocEmpty': 'No headings',
    'orb.refLink': 'Reference Link',
    'orb.htmlBlock': 'HTML Block',
    'orb.video': 'Video',
    'orb.audio': 'Audio',
    'orb.timeGroup': 'Date & Time',
    'orb.time': 'Current Time',
    'orb.date': 'Current Date',
    'orb.weekday': 'Weekday',
    'orb.advanced': 'Actions',
    'orb.save': 'Save Document',
    'orb.exportPdf': 'Export PDF',
    'orb.exportDocx': 'Export Word',
    'orb.find': 'Find & Replace',
    'orb.theme': 'Switch Theme',
    'orb.sidebar': 'Sidebar'
  }
}

const fileSafety: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'file.saveCopy': '另存副本…',
    'file.destinationInUse': '目标文件已由标签打开或正在写入',
    'file.switchToTab': '切到该标签',
    'file.chooseName': '换个文件名',
    'file.copyWritten': '已将「{name}」的副本保存至 {path}。可继续从磁盘重新载入原文档。',
    'file.compare': '查看差异',
    'file.comparing': '正在读取…',
    'file.compareFailed': '无法比较「{name}」。{error}',
    'file.reloadFailed': '无法重新载入「{name}」。{error}',
    'file.removeRecent': '从最近记录移除 {path}',
    'notice.saveFailed': '未能保存「{name}」：{error}',
    'notice.saveConflict': '文件已被其他程序修改，请先重新加载或另存为，避免覆盖外部改动。',
    'notice.recoveredDrafts': '已恢复 {count} 份未保存草稿，请确认后保存。',
    'notice.reloadDirty': '重新加载将放弃当前未保存的修改，是否继续？',
    'recovery.title': '{name}（恢复草稿）',
    'recovery.readError': '部分恢复草稿未能读取。请保留应用数据目录，重启后可再次尝试恢复。',
    'recovery.writeError': '未能更新恢复草稿。请保存文档，或检查磁盘空间后重试。',
    'recovery.retry': '重试',
    'recovery.finishError': '退出时未能清理部分恢复草稿，下次启动时可能会再次显示。',
    'pref.orbEnabled': '显示工具圆盘',
    'orb.disabled': '工具圆盘已关闭，可在「偏好设置 → 外观」重新开启。',
    'pref.orbOpacity': '圆盘不透明度',
    'pref.orbFontSize': '圆盘字号',
    'pref.orbAnimations': '圆盘展开动画'
  },
  en: {
    'file.saveCopy': 'Save a Copy…',
    'file.destinationInUse': 'A tab already has this destination open or is writing to it',
    'file.switchToTab': 'Switch to Tab',
    'file.chooseName': 'Choose Another Name',
    'file.copyWritten': 'Saved a copy of “{name}” to {path}. You can now reload the original from disk.',
    'file.compare': 'View changes',
    'file.comparing': 'Reading…',
    'file.compareFailed': 'Could not compare “{name}”. {error}',
    'file.reloadFailed': 'Could not reload “{name}”. {error}',
    'file.removeRecent': 'Remove {path} from Recent Files',
    'notice.saveFailed': 'Could not save "{name}": {error}',
    'notice.saveConflict': 'The file changed outside Inkdown. Reload it or save a copy before overwriting external changes.',
    'notice.recoveredDrafts': 'Recovered {count} unsaved drafts. Review and save them.',
    'notice.reloadDirty': 'Reloading will discard unsaved changes. Continue?',
    'recovery.title': '{name} (Recovered)',
    'recovery.readError': 'Some recovery drafts could not be read. Keep the app data folder and restart Inkdown to try again.',
    'recovery.writeError': 'Could not update recovery drafts. Save your documents, or check disk space and retry.',
    'recovery.retry': 'Retry',
    'recovery.finishError': 'Some recovery drafts could not be cleared on exit. They may reappear next time.',
    'pref.orbEnabled': 'Show tool palette',
    'orb.disabled': 'Tool palette hidden. Enable it in Preferences → Appearance.',
    'pref.orbOpacity': 'Palette opacity',
    'pref.orbFontSize': 'Palette font size',
    'pref.orbAnimations': 'Palette animation'
  }
}

const inlineUpdate: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'update.inlineReady': '重启安装',
    'update.installFailed': '安装失败，请重试',
    'update.inlineCheckFailed': '检查失败，点击重试',
    'update.inlineActionFailed': '操作失败，请重试。',
    'update.devDownloadOnly': '开发版仅检查发布信息；请安装打包版后下载和安装更新。',
    'update.feedMissing': '未配置 GitHub 更新源。'
  },
  en: {
    'update.inlineReady': 'Restart to install',
    'update.installFailed': 'Installation failed; please retry',
    'update.inlineCheckFailed': 'Check failed, retry',
    'update.inlineActionFailed': 'Action failed. Please retry.',
    'update.devDownloadOnly': 'Development builds only check releases. Install a packaged build to download and install updates.',
    'update.feedMissing': 'No GitHub update feed is configured.'
  }
}

const reading: Record<LocaleCode, Dict> = {
  'zh-CN': { 'reading.linkUnavailable': '无法打开此文档链接。', 'reading.back': '返回', 'reading.copy': '复制选中文字', 'reading.copyCode': '复制代码', 'reading.codeCopied': '代码已复制', 'reading.copyCodeFailed': '复制代码失败', 'reading.selectAll': '全选正文', 'reading.notice': '当前为只读。点状态栏的「编辑」即可修改正文。' },
  en: { 'reading.linkUnavailable': 'This document link could not be opened.', 'reading.back': 'Back', 'reading.copy': 'Copy selected text', 'reading.copyCode': 'Copy code', 'reading.codeCopied': 'Code copied', 'reading.copyCodeFailed': 'Could not copy code', 'reading.selectAll': 'Select all text', 'reading.notice': 'This document is read only. Select Edit in the status bar to make changes.' }
}

const printDict: Record<LocaleCode, Dict> = {
  'zh-CN': {
    'menu.file.print': '打印…',
    'file.largeTitle': '文件较大',
    'file.largeDetail': '该文件 {size} MB，超过 {limit} MB。打开后可能需要较长时间渲染，界面会暂时无响应。是否继续？',
    'file.largeContinue': '仍然打开',
    'file.largeCancel': '取消',
    'tab.documents': '打开的文档',
    'tab.pathMenu': '文档标签菜单',
    'tab.newWindow': '在新窗口打开',
    'tab.transferFailed': '未能移到新窗口，原标签已保留。',
    'tab.copyPath': '复制文件路径',
    'tab.pathCopied': '路径已复制',
    'tab.copyPathFailed': '无法复制文件路径，请重试。',
    'tab.revealFailed': '无法在资源管理器中显示该文件。',
    'tab.pathMissing': '文件已移动或删除。原路径为 {path}',
    'tab.saveFirst': '先保存文档…',
    'session.restoreMore': '继续恢复（剩余 {count}）',
    'file.openFailed': '无法打开 {name}。{error}',
    'pref.openInReadingMode': '打开文档时进入阅读模式',
    'pref.openInReadingModeHint': '新建的空文档仍为编辑状态',
    'pref.shellNew.title': '右键新建 Markdown 文档',
    'pref.shellNew.enabled': '可在桌面或文件夹空白处右键 → 新建 → Markdown 文档。',
    'pref.shellNew.disabled': '添加后可从 Windows 的「新建」菜单创建空白 .md 文件。',
    'pref.shellNew.external': 'Windows 已有 Markdown 新建菜单，由其他程序或系统设置管理。',
    'pref.shellNew.unassociated': '请先在 Windows 默认应用中为 .md 选择打开方式，再重新打开偏好设置。',
    'pref.shellNew.unsupported': '此功能适用于 Windows。',
    'pref.shellNew.working': '正在读取或更新 Windows 菜单…',
    'pref.shellNew.error': '无法读取或更新 Windows 菜单，请重试。',
    'pref.shellNew.add': '添加到菜单',
    'pref.shellNew.remove': '从菜单移除'
  },
  en: {
    'menu.file.print': 'Print…',
    'file.largeTitle': 'Large file',
    'file.largeDetail':
      'This file is {size} MB, over the {limit} MB limit. It may take a long time to render and the window may stop responding. Continue?',
    'file.largeContinue': 'Open anyway',
    'file.largeCancel': 'Cancel',
    'tab.documents': 'Open documents',
    'tab.pathMenu': 'Document tab menu',
    'tab.newWindow': 'Open in New Window',
    'tab.transferFailed': 'Could not move the tab. The original tab was kept.',
    'tab.copyPath': 'Copy file path',
    'tab.pathCopied': 'Path copied',
    'tab.copyPathFailed': 'Could not copy the file path. Try again.',
    'tab.revealFailed': 'Could not reveal the file in File Explorer.',
    'tab.pathMissing': 'The file was moved or deleted from {path}.',
    'tab.saveFirst': 'Save document first…',
    'session.restoreMore': 'Restore more ({count} left)',
    'file.openFailed': 'Could not open {name}. {error}',
    'pref.openInReadingMode': 'Open documents in reading mode',
    'pref.openInReadingModeHint': 'New empty documents stay editable',
    'pref.shellNew.title': 'New Markdown document in Windows',
    'pref.shellNew.enabled': 'Right-click the desktop or a folder background and choose New → Markdown Document.',
    'pref.shellNew.disabled': 'Add an item to the Windows New menu to create blank .md files.',
    'pref.shellNew.external': 'The Markdown entry is already managed by Windows or another app.',
    'pref.shellNew.unassociated': 'Choose a default app for .md in Windows Settings, then reopen Preferences.',
    'pref.shellNew.unsupported': 'Available on Windows.',
    'pref.shellNew.working': 'Reading or updating the Windows menu…',
    'pref.shellNew.error': 'Could not read or update the Windows menu. Try again.',
    'pref.shellNew.add': 'Add to menu',
    'pref.shellNew.remove': 'Remove from menu'
  }
}

const EXTRA: Record<LocaleCode, Dict[]> = {
  'zh-CN': [
    reading['zh-CN'],
    inlineUpdate['zh-CN'],
    folderSearch['zh-CN'],
    splitView['zh-CN'],
    drag['zh-CN'],
    palette['zh-CN'],
    contextMenu['zh-CN'],
    orbDict['zh-CN'], fileSafety['zh-CN'], printDict['zh-CN']
  ],
  en: [reading.en, inlineUpdate.en, folderSearch.en, splitView.en, drag.en, palette.en, contextMenu.en, orbDict.en, fileSafety.en, printDict.en]
}

let merged = false

/**
 * 把本模块的词条合并进主词典。
 * 幂等：重复调用只合并一次；已存在的 key 不覆盖（主词典优先）。
 */
export function mergeExtraDicts(): void {
  if (merged) return
  merged = true
  for (const locale of Object.keys(EXTRA) as LocaleCode[]) {
    const target = DICTS[locale]
    if (!target) continue
    for (const part of EXTRA[locale]) {
      for (const [k, v] of Object.entries(part)) {
        if (target[k] === undefined) target[k] = v
      }
    }
  }
}

// 导入即合并，调用方无需显式调用
mergeExtraDicts()
