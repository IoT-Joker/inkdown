<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { executeCommand, shortcutFor } from '../composables/useCommands'
import { useI18n } from '../composables/useI18n'
import { state, settings, recentFiles, removeRecent } from '../store'

/**
 * 应用内菜单栏。
 *
 * 原生菜单（Electron Menu）在 Windows 上会占用窗口顶部且样式不可控，
 * 这里自绘一条菜单栏，与原生菜单共用同一套命令 id，行为一致。
 * 原生菜单仍保留，供快捷键与系统级集成使用。
 */

const { t } = useI18n()

interface MenuItem {
  labelKey: string
  command?: string
  separator?: boolean
  /** 子菜单：最近打开列表 */
  submenu?: 'recent'
  /** 勾选态（如当前行尾符） */
  checked?: boolean
  /** 直接文本（最近文件的路径，不翻译） */
  rawLabel?: string
  payload?: string
}

interface MenuGroup {
  labelKey: string
  items: MenuItem[]
}

const paletteItem = { labelKey: 'palette.title', command: 'app:commandPalette' }
const menus = computed<MenuGroup[]>(() => [
  {
    labelKey: 'menu.file',
    items: [
      { labelKey: 'menu.file.new', command: 'file:new' },
      { labelKey: 'menu.file.open', command: 'file:open' },
      { labelKey: 'menu.file.openFolder', command: 'file:openFolder' },
      { labelKey: 'menu.file.recent', submenu: 'recent' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.file.save', command: 'file:save' },
      { labelKey: 'menu.file.saveAs', command: 'file:saveAs' },
      { labelKey: 'menu.file.closeTab', command: 'file:closeTab' },
      { labelKey: 'menu.file.reopenClosed', command: 'file:reopenClosed' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.file.exportHtml', command: 'file:exportHtml' },
      { labelKey: 'menu.file.exportPdf', command: 'file:exportPdf' },
      { labelKey: 'menu.file.exportDocx', command: 'file:exportDocx' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.file.print', command: 'file:print', accel: 'Ctrl+P' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.file.preferences', command: 'app:preferences' },
      { labelKey: 'menu.file.quit', command: 'file:quit' }
    ]
  },
  {
    labelKey: 'menu.edit',
    items: [
      { labelKey: 'menu.edit.undo', command: 'edit:undo' },
      { labelKey: 'menu.edit.redo', command: 'edit:redo' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.edit.pastePlain', command: 'edit:pastePlain' },
      { labelKey: 'menu.edit.copyMarkdown', command: 'edit:copyMarkdown' },
      { labelKey: 'menu.edit.copyHtml', command: 'edit:copyHtml' },
      { labelKey: 'menu.edit.insertTime', command: 'edit:insertTime' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.edit.duplicate', command: 'edit:duplicate' },
      { labelKey: 'menu.edit.insertParagraphBefore', command: 'edit:insertParagraph' },
      { labelKey: 'menu.edit.deleteParagraph', command: 'edit:deleteParagraph' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.edit.lineEndingLf', command: 'edit:lineEnding', payload: 'lf', checked: settings.lineEnding === 'lf' },
      { labelKey: 'menu.edit.lineEndingCrlf', command: 'edit:lineEnding', payload: 'crlf', checked: settings.lineEnding === 'crlf' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.edit.find', command: 'edit:find' },
      { labelKey: 'menu.edit.replace', command: 'edit:replace' },
      { labelKey: 'search.folder', command: 'edit:findInFolder' }
    ]
  },
  {
    labelKey: 'menu.paragraph',
    items: [
      { labelKey: 'menu.paragraph.h1', command: 'paragraph:h1' },
      { labelKey: 'menu.paragraph.h2', command: 'paragraph:h2' },
      { labelKey: 'menu.paragraph.h3', command: 'paragraph:h3' },
      { labelKey: 'menu.paragraph.h4', command: 'paragraph:h4' },
      { labelKey: 'menu.paragraph.h5', command: 'paragraph:h5' },
      { labelKey: 'menu.paragraph.h6', command: 'paragraph:h6' },
      { labelKey: 'menu.paragraph.p', command: 'paragraph:p' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.paragraph.ul', command: 'paragraph:ul' },
      { labelKey: 'menu.paragraph.ol', command: 'paragraph:ol' },
      { labelKey: 'menu.paragraph.task', command: 'paragraph:task' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.paragraph.quote', command: 'paragraph:quote' },
      { labelKey: 'menu.paragraph.code', command: 'paragraph:code' },
      { labelKey: 'menu.paragraph.math', command: 'paragraph:math' },
      { labelKey: 'menu.paragraph.table', command: 'paragraph:table' },
      { labelKey: 'menu.paragraph.hr', command: 'paragraph:hr' },
      { labelKey: 'menu.paragraph.frontMatter', command: 'paragraph:frontMatter' }
    ]
  },
  {
    labelKey: 'menu.format',
    items: [
      { labelKey: 'menu.format.strong', command: 'format:strong' },
      { labelKey: 'menu.format.emphasis', command: 'format:emphasis' },
      { labelKey: 'menu.format.underline', command: 'format:underline' },
      { labelKey: 'menu.format.strike', command: 'format:strike' },
      { labelKey: 'menu.format.inlineCode', command: 'format:inlineCode' },
      { labelKey: 'menu.format.highlight', command: 'format:highlight' },
      { labelKey: 'menu.format.inlineMath', command: 'format:inlineMath' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.format.link', command: 'format:link' },
      { labelKey: 'menu.format.image', command: 'format:image' },
      { labelKey: 'menu.format.clear', command: 'format:clear' }
    ]
  },
  {
    labelKey: 'menu.view',
    items: [
      paletteItem,
      { labelKey: '', separator: true },
      { labelKey: 'menu.view.toggleSidebar', command: 'view:toggleSidebar' },
      { labelKey: 'menu.view.toggleOutline', command: 'view:toggleOutline' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.view.toggleSource', command: 'view:toggleSource' },
      { labelKey: 'view.splitPreview', command: 'view:toggleSplit' },
      { labelKey: 'menu.view.toggleReading', command: 'view:toggleReading', accel: 'Ctrl+R' },
      { labelKey: 'menu.view.toggleFocus', command: 'view:toggleFocus' },
      { labelKey: 'menu.view.toggleTypewriter', command: 'view:toggleTypewriter' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.view.toggleTheme', command: 'view:toggleTheme' },
      { labelKey: 'menu.view.zoomIn', command: 'view:zoomIn' },
      { labelKey: 'menu.view.zoomOut', command: 'view:zoomOut' },
      { labelKey: 'menu.view.zoomReset', command: 'view:zoomReset' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.view.fullscreen', command: 'view:fullscreen' },
      { labelKey: 'menu.view.devtools', command: 'view:devtools' }
    ]
  },
  {
    labelKey: 'menu.help',
    items: [
      { labelKey: 'menu.help.shortcuts', command: 'help:shortcuts' },
      { labelKey: 'menu.help.repo', command: 'help:repo' },
      { labelKey: 'menu.help.feedback', command: 'help:feedback' },
      { labelKey: '', separator: true },
      { labelKey: 'menu.help.update', command: 'help:checkUpdate' },
      { labelKey: 'menu.help.about', command: 'help:about' }
    ]
  }
])

const openIndex = ref(-1)
const tabIndex = ref(0)
const recentOpen = ref(false)
const recentStyle = ref({ left: '', top: '', width: '', maxHeight: '' })
const menuRef = ref<HTMLElement | null>(null)
const updatePending = ref(false)
const updateCheckingPending = ref(false)
const updateActionError = ref('')
const updateChecking = computed(
  () => state.updateStatus.phase === 'checking' || updateCheckingPending.value
)
const updateMessage = computed(() => updateActionError.value || state.updateStatus.message)
const updateLabel = computed(() => {
  const status = state.updateStatus
  switch (status.phase) {
    case 'checking':
      return t('update.checking')
    case 'available':
      return t('update.availableShort', { version: status.version })
    case 'downloading':
      return t('update.downloading', { percent: status.percent })
    case 'ready':
      return t('update.inlineReady')
    case 'up-to-date':
      return t('update.upToDateShort')
    case 'error':
      return t('update.inlineCheckFailed')
    default:
      return ''
  }
})
const updateBusy = computed(
  () => updatePending.value || state.updateStatus.phase === 'checking' || state.updateStatus.phase === 'downloading'
)

async function runUpdateAction(action: 'check' | 'apply' = 'check'): Promise<void> {
  if (updateBusy.value) return
  if (action === 'apply') menuRef.value?.querySelector<HTMLButtonElement>('.menu-update-check')?.focus()
  updatePending.value = true
  updateCheckingPending.value = action === 'check'
  updateActionError.value = ''
  try {
    const phase = state.updateStatus.phase
    if (action === 'apply' && phase === 'available') {
      state.updateStatus = (await window.inkdown.downloadUpdate()) as typeof state.updateStatus
    } else if (action === 'apply' && phase === 'ready') {
      if (!(await window.inkdown.restartToUpdate())) updateActionError.value = t('update.inlineActionFailed')
    } else {
      state.updateStatus = (await window.inkdown.checkForUpdates()) as typeof state.updateStatus
    }
  } catch {
    updateActionError.value = t('update.inlineActionFailed')
  } finally {
    updatePending.value = false
    updateCheckingPending.value = false
  }
}

function focusLabel(index: number): void {
  menuRef.value?.querySelectorAll<HTMLButtonElement>('.menu-label')[index]?.focus()
}

function panelItems(panel: Element): HTMLElement[] {
  return Array.from(panel.querySelectorAll<HTMLElement>('[role^="menuitem"]'))
    .filter(item => item.closest('.menu-panel') === panel && item.getAttribute('aria-disabled') !== 'true')
}

function focusPanel(selector: string, last = false): void {
  void nextTick(() => {
    const panel = menuRef.value?.querySelector<HTMLElement>(selector)
    if (!panel) return
    const items = panelItems(panel)
    const item = items[last ? items.length - 1 : 0] ?? panel
    item.focus()
  })
}

function openGroup(index: number): void {
  recentOpen.value = false
  openIndex.value = index
  focusLabel(index)
}

function toggle(index: number, keyboard: boolean): void {
  if (openIndex.value === index && !keyboard) {
    close()
    return
  }
  openGroup(index)
  if (keyboard) focusPanel('.menu-root.open > .menu-panel')
}

/** 悬停时切换到相邻菜单（符合桌面应用习惯）。 */
function hover(index: number): void {
  if (openIndex.value !== -1 && openIndex.value !== index) openGroup(index)
}

function close(): void {
  recentOpen.value = false
  openIndex.value = -1
}

function positionRecent(): void {
  if (!recentOpen.value) return
  const trigger = menuRef.value?.querySelector('.menu-sub-trigger')
  if (!trigger) return
  const rect = trigger.getBoundingClientRect()
  const margin = 4
  const rightSpace = window.innerWidth - rect.right - margin
  const leftSpace = rect.left - margin
  const preferredWidth = 320
  const flip = rightSpace < preferredWidth && leftSpace > rightSpace
  const width = Math.min(preferredWidth, window.innerWidth - 2 * margin, Math.max(144, flip ? leftSpace : rightSpace))
  const left = Math.max(margin, Math.min(flip ? rect.left - width : rect.right, window.innerWidth - margin - width))
  const top = Math.max(margin, Math.min(rect.top - margin, window.innerHeight - 96))
  recentStyle.value = {
    left: left + 'px', top: top + 'px', width: width + 'px',
    maxHeight: window.innerHeight - margin - top + 'px'
  }
}

function openRecent(focus = false): void {
  recentOpen.value = true
  positionRecent()
  if (focus) focusPanel('.menu-sub-panel')
}

function closeRecent(restoreFocus: boolean): void {
  if (!recentOpen.value) return
  if (restoreFocus || document.activeElement?.closest('.menu-sub-panel')) {
    menuRef.value?.querySelector<HTMLButtonElement>('.menu-sub-trigger')?.focus()
  }
  recentOpen.value = false
}

function deleteRecent(path: string): void {
  // Keep focus on the same action in the next surviving row.
  const rows = menuRef.value?.querySelectorAll('.recent-row')
  const index = recentFiles.value.indexOf(path)
  const neighbor = rows?.[index + 1] ?? rows?.[index - 1]
  const selector = document.activeElement?.matches('.recent-remove') ? '.recent-remove' : '.menu-item'
  const next = neighbor?.querySelector<HTMLButtonElement>(selector)
  if (next) next.focus()
  else menuRef.value?.querySelector<HTMLButtonElement>('.menu-sub-trigger')?.focus()
  removeRecent(path)
}

async function run(item: MenuItem): Promise<void> {
  close()
  if (!item.command) return
  // 点击菜单后把焦点交还编辑器，避免快捷键失效
  await executeCommand(item.command, item.payload)
}

/** 最近打开：只取文件名展示，完整路径作为提示。 */
function recentName(p: string): string {
  const parts = p.split(/[\\/]/)
  return parts[parts.length - 1] || p
}

const duplicateRecentNames = computed(() => {
  const seen = new Set<string>()
  const duplicates = new Set<string>()
  for (const path of recentFiles.value) {
    const name = recentName(path).toLowerCase()
    if (seen.has(name)) duplicates.add(name)
    seen.add(name)
  }
  return duplicates
})

/** Show the currently effective shortcut, including user overrides. */
function accelerator(item: MenuItem): string {
  return item.command ? shortcutFor(item.command).replace(/CmdOrCtrl/g, 'Ctrl').replace(/Cmd/g, 'Win') : ''
}

function onGlobalPointerDown(e: PointerEvent): void {
  if (openIndex.value === -1) return
  const el = menuRef.value
  if (el && !el.contains(e.target as Node)) close()
}

function navigationIndex(key: string, current: number, count: number): number {
  if (key === 'Home') return 0
  if (key === 'End') return count - 1
  const step = key === 'ArrowLeft' || key === 'ArrowUp' ? -1 : 1
  return (current + step + count) % count
}

function onKeydown(e: KeyboardEvent, index: number): void {
  if (e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return
  const target = e.target as HTMLElement
  const panel = target.closest('.menu-panel')
  const inRecent = panel?.classList.contains('menu-sub-panel')
  const key = e.key
  if (key === 'Tab') {
    if (openIndex.value !== -1) {
      focusLabel(index)
      close()
    }
    return // The browser handles both Tab directions from the single menu-bar tab stop.
  }
  if (e.shiftKey) return
  if (key === 'Escape' && openIndex.value !== -1) {
    if (recentOpen.value) closeRecent(true)
    else {
      focusLabel(index)
      close()
    }
  } else if (key === 'ArrowLeft' && (inRecent || (recentOpen.value && target.matches('.menu-sub-trigger')))) {
    closeRecent(true)
  } else if (key === 'ArrowRight' && target.matches('.menu-sub-trigger')) {
    openRecent(true)
  } else if (key === 'ArrowLeft' || key === 'ArrowRight' || (!panel && (key === 'Home' || key === 'End'))) {
    const next = navigationIndex(key, index, menus.value.length)
    if (openIndex.value === -1) focusLabel(next)
    else {
      openGroup(next)
      if (panel) focusPanel('.menu-root.open > .menu-panel')
    }
  } else if (key === 'ArrowDown' || key === 'ArrowUp' || key === 'Home' || key === 'End') {
    if (!panel) {
      openGroup(index)
      focusPanel('.menu-root.open > .menu-panel', key === 'ArrowUp')
    } else {
      if (!inRecent) closeRecent(false)
      const items = panelItems(panel)
      if (items.length) items[navigationIndex(key, items.indexOf(target), items.length)].focus()
    }
  } else {
    return // Enter and Space use the native button click.
  }
  e.preventDefault()
  e.stopPropagation()
}

function onFocusOut(e: FocusEvent): void {
  if (e.relatedTarget && !menuRef.value?.contains(e.relatedTarget as Node)) close()
}

onMounted(() => {
  window.addEventListener('pointerdown', onGlobalPointerDown)
  window.addEventListener('resize', positionRecent)
})
onBeforeUnmount(() => {
  window.removeEventListener('pointerdown', onGlobalPointerDown)
  window.removeEventListener('resize', positionRecent)
})

defineExpose({ close })
</script>

<template>
  <div class="menu-bar">
    <div ref="menuRef" class="menu-items" role="menubar" :aria-label="t('app.name')" @focusout="onFocusOut">
    <div
      v-for="(group, index) in menus"
      :key="group.labelKey"
      class="menu-root"
      role="none"
      :class="{ open: openIndex === index }"
      @keydown="onKeydown($event, index)"
    >
      <button class="menu-label" type="button" role="menuitem" aria-haspopup="menu"
        :aria-expanded="openIndex === index" :tabindex="tabIndex === index ? 0 : -1"
        @focus="tabIndex = index" @click="toggle(index, $event.isTrusted && $event.detail === 0)" @mouseenter="hover(index)">
        {{ t(group.labelKey) }}
      </button>
      <div v-if="openIndex === index" class="menu-panel" role="menu" :aria-label="t(group.labelKey)"
        @scroll.self="positionRecent" @click.stop>
        <template v-for="(item, i) in group.items" :key="i">
          <div v-if="item.separator" class="menu-sep" role="separator" />
          <!-- 最近打开子菜单 -->
          <div v-else-if="item.submenu === 'recent'" class="menu-sub" role="none"
            @mouseenter="openRecent()" @mouseleave="closeRecent(false)">
            <button type="button" class="menu-item menu-sub-trigger" role="menuitem" tabindex="-1"
              aria-haspopup="menu" :aria-expanded="recentOpen" @click="openRecent(true)">
              <span class="menu-check" aria-hidden="true" />
              <span class="menu-item-label">{{ t('menu.file.recent') }}</span>
              <span class="menu-item-accel" aria-hidden="true">›</span>
            </button>
            <div v-if="recentOpen" class="menu-panel menu-sub-panel" role="menu" tabindex="-1"
              :aria-label="t('menu.file.recent')" :style="recentStyle">
              <p v-if="!recentFiles.length" class="menu-empty">{{ t('menu.file.recentEmpty') }}</p>
              <template v-else>
                <div v-for="p in recentFiles" :key="p" class="recent-row" role="none"
                  @keydown.delete.exact.stop.prevent="deleteRecent(p)">
                  <button
                    class="menu-item"
                    role="menuitem" tabindex="-1"
                    :title="p"
                    @click="run({ labelKey: '', command: 'file:openRecent', payload: p })"
                  >
                    <span class="menu-item-label recent-label">
                      {{ recentName(p) }}
                      <small v-if="duplicateRecentNames.has(recentName(p).toLowerCase())">{{ p.slice(0, p.length - recentName(p).length) }}</small>
                    </span>
                  </button>
                  <button class="menu-item recent-remove" role="menuitem" tabindex="-1" :title="t('file.removeRecent', { path: p })"
                    :aria-label="t('file.removeRecent', { path: p })" @click.stop="deleteRecent(p)">×</button>
                </div>
                <div class="menu-sep" role="separator" />
                <button class="menu-item" role="menuitem" tabindex="-1" @click="run({ labelKey: '', command: 'file:clearRecent' })">
                  <span class="menu-item-label">{{ t('menu.file.clearRecent') }}</span>
                </button>
              </template>
            </div>
          </div>
          <div v-else-if="item.command === 'help:checkUpdate'" class="menu-update">
            <div class="menu-update-row" :class="`phase-${state.updateStatus.phase}`">
              <button
                class="menu-item menu-update-check"
                role="menuitem" tabindex="-1" :aria-disabled="updateBusy"
                :aria-busy="updateBusy"
                @click="runUpdateAction('check')"
              >
                <span class="menu-check" />
                <span class="menu-item-label">{{ t(item.labelKey) }}</span>
                <span class="menu-update-state" role="status" aria-live="polite" aria-atomic="true">
                  <span v-if="updateLabel" class="update-label">{{ updateLabel }}</span>
                  <span v-if="updateChecking" class="update-spinner" aria-hidden="true" />
                </span>
              </button>
              <button
                v-if="state.updateStatus.phase === 'available' || state.updateStatus.phase === 'ready'"
                class="menu-update-action"
                role="menuitem" tabindex="-1" :aria-disabled="updateBusy"
                :aria-label="t(state.updateStatus.phase === 'available' ? 'update.download' : 'update.restart')"
                :title="t(state.updateStatus.phase === 'available' ? 'update.download' : 'update.restart')"
                @click.stop="runUpdateAction('apply')"
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path v-if="state.updateStatus.phase === 'available'" d="M8 2v8m0 0 3-3m-3 3L5 7M3 13h10" />
                  <path v-else d="M12.8 8a4.8 4.8 0 1 1-1.4-3.4M12.8 2v4h-4" />
                </svg>
              </button>
            </div>
            <div
              v-if="state.updateStatus.phase === 'downloading'"
              class="menu-update-progress"
              role="progressbar"
              :aria-label="t('update.downloading', { percent: state.updateStatus.percent })"
              :aria-valuenow="state.updateStatus.percent"
              :aria-valuemin="0"
              :aria-valuemax="100"
            >
              <span :style="{ transform: `scaleX(${state.updateStatus.percent / 100})` }" />
            </div>
            <p v-if="updateMessage" class="menu-update-message" role="status">{{ updateMessage }}</p>
          </div>
          <button v-else class="menu-item" :role="item.checked === undefined ? 'menuitem' : 'menuitemradio'"
            :aria-checked="item.checked" tabindex="-1" @click="run(item)">
            <span class="menu-check">{{ item.checked ? '✓' : '' }}</span>
            <span class="menu-item-label">{{ t(item.labelKey) }}</span>
            <span v-if="accelerator(item)" class="menu-item-accel">{{ accelerator(item) }}</span>
          </button>
        </template>
      </div>
    </div>
    </div>
    <button type="button" class="menu-search" :aria-label="t('palette.title')"
      :title="t('palette.title') + ' · ' + accelerator(paletteItem)"
      @mousedown.prevent @click="executeCommand(paletteItem.command)">
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor"
        stroke-width="1.5" stroke-linecap="round" aria-hidden="true">
        <circle cx="6.6" cy="6.6" r="4.6" /><path d="m10 10 4 4" />
      </svg>
      <span>{{ t('palette.title') }}</span>
      <kbd>{{ accelerator(paletteItem) }}</kbd>
    </button>
  </div>
</template>

<style scoped>
.menu-bar {
  display: flex;
  align-items: stretch;
  height: 30px;
  flex: none;
  background: var(--ty-tabbar-bg);
  border-bottom: 1px solid var(--ty-border);
  user-select: none;
  position: relative;
  z-index: 30;
}
.menu-root {
  position: relative;
  display: flex;
}
.menu-label {
  border: 0;
  margin: 3px 1px;
  border-radius: 5px;
  padding: 0 9px;
  font-family: inherit;
  background: transparent;
  color: var(--ty-text);
  font-size: 12px;
  cursor: pointer;
}
.menu-label:hover,
.menu-root.open .menu-label {
  background: var(--ty-hover);
}
.menu-panel {
  position: absolute;
  top: 100%;
  left: 0;
  min-width: 230px;
  padding: 5px;
  border: 1px solid var(--ty-border);
  border-radius: 7px;
  background: var(--ty-bg);
  /* Keep the menu surface crisp; a huge blurred shadow becomes expensive
     while the editor below is repainting during scroll. */
  box-shadow: var(--float-shadow);
  max-height: calc(100vh - 34px);
  overflow-y: auto;
  overscroll-behavior: contain;
  z-index: 40;
}
.menu-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  min-height: 28px;
  padding: 4px 10px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--ty-text);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}
.menu-item:hover,
.menu-item:focus-visible,
.menu-sub-trigger[aria-expanded="true"] {
  background: var(--ty-active);
}
.menu-bar button:focus-visible {
  outline: 2px solid var(--ty-accent);
  outline-offset: -2px;
}
.menu-check {
  flex: none;
  width: 12px;
  color: var(--ty-accent);
  font-size: 11px;
}
.menu-item-label {
  flex: 1;
  white-space: nowrap;
}
.recent-row { display: flex; }
.recent-row > .menu-item:first-child { min-width: 0; }
.recent-remove { width: 32px; flex: none; justify-content: center; color: var(--ty-muted); font-size: 15px; }
.recent-label { overflow: hidden; text-overflow: ellipsis; max-width: min(320px, 42vw); }
.recent-label small { display: block; overflow: hidden; text-overflow: ellipsis; color: var(--ty-muted); }
.menu-item-accel {
  flex: none;
  color: var(--ty-muted);
  font-size: 11px;
}
.menu-empty {
  margin: 0;
  padding: 6px 10px;
  color: var(--ty-muted);
  font-size: 12px;
}
/* Fixed positioning lets the flyout cross the scrollable File panel's edge. */
.menu-sub-panel {
  position: fixed;
  min-width: 0;
  overflow-x: hidden;
}
.menu-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--ty-border);
}
.menu-items { display: flex; }
.menu-update-row {
  display: flex;
  align-items: stretch;
  border-radius: 4px;
}
.menu-update-row:hover {
  background: var(--ty-hover);
}
.menu-update-check {
  flex: 1;
  min-width: 0;
}
.menu-update-check[aria-disabled="true"] {
  cursor: default;
}
.menu-update-check[aria-disabled="true"]:hover {
  background: transparent;
}
.menu-update-state {
  display: inline-flex;
  align-items: center;
  justify-content: flex-end;
  gap: 6px;
  color: var(--ty-muted);
  white-space: nowrap;
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}
.phase-available .menu-update-state,
.phase-ready .menu-update-state {
  color: var(--ty-accent);
}
.menu-update-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 28px;
  min-height: 28px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--ty-accent);
  cursor: pointer;
}
.menu-update-action:hover:not([aria-disabled="true"]) {
  background: var(--ty-active);
}
.menu-update-action[aria-disabled="true"] {
  cursor: default;
  opacity: 0.6;
}
.menu-update-action svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.55;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.menu-update-progress {
  height: 2px;
  margin: 0 10px 4px 30px;
  overflow: hidden;
  border-radius: 1px;
  background: var(--ty-border);
}
.menu-update-progress > span {
  display: block;
  height: 100%;
  background: var(--ty-accent);
  transform-origin: left;
}
.menu-update-message {
  max-width: 280px;
  margin: 3px 10px 6px 30px;
  color: var(--ty-muted);
  overflow-wrap: anywhere;
  font-size: 11px;
  line-height: 1.5;
}
.update-spinner {
  flex: none;
  width: 10px;
  height: 10px;
  box-sizing: border-box;
  border: 1.3px solid color-mix(in srgb, var(--ty-muted) 38%, transparent);
  border-top-color: var(--ty-accent);
  border-radius: 50%;
  animation: update-spin 0.8s linear infinite;
}
@media (prefers-reduced-motion: reduce) {
  .update-spinner { animation-duration: 2s; }
}
@keyframes update-spin {
  to { transform: rotate(360deg); }
}
.menu-search {
  align-self: center;
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0 8px 0 auto;
  height: 24px;
  padding: 0 8px;
  border: 1px solid var(--ty-border);
  border-radius: 6px;
  background: var(--ty-bg);
  color: var(--ty-text);
  cursor: pointer;
  white-space: nowrap;
  font-family: inherit;
  font-size: 12px;
}
.menu-search kbd {
  color: color-mix(in srgb, var(--ty-muted) 72%, var(--ty-text));
  font: inherit;
  font-size: 11px;
  margin-inline-start: 8px;
}
.menu-search:hover { border-color: var(--ty-accent); color: var(--ty-accent); }
@media (max-width: 660px) { .menu-search kbd { display: none; } }
@media (max-width: 530px) { .menu-search span { display: none; } }
</style>
