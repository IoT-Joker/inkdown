<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { isDirty, state, closeTab, tabLabel, moveTab } from '../store'
import { displayShortcutFor, executeCommand } from '../composables/useCommands'
import { useFile } from '../composables/useFile'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()
const tabs = computed(() => state.tabs)
const list = ref<HTMLElement | null>(null)
watch(() => state.activeId, () => {
  nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.closest('.tab')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }))
})

const pathMenu = ref<HTMLElement | null>(null)
const menuTabId = ref<string | null>(null)
const menuTab = computed(() => tabs.value.find(tab => tab.id === menuTabId.value))
const copyFeedback = ref(false)
let feedbackTimer: number | undefined
onBeforeUnmount(() => window.clearTimeout(feedbackTimer))
watch(menuTab, tab => { if (!tab) pathMenu.value?.hidePopover() })

async function openPathMenu(id: string, x: number, y: number): Promise<void> {
  menuTabId.value = id
  await nextTick()
  const menu = pathMenu.value
  if (!menu || !menuTab.value) return
  menu.showPopover()
  menu.style.left = Math.max(4, Math.min(x, window.innerWidth - menu.offsetWidth - 4)) + 'px'
  menu.style.top = Math.max(4, Math.min(y, window.innerHeight - menu.offsetHeight - 4)) + 'px'
  menu.querySelector<HTMLButtonElement>('button:enabled')?.focus({ preventScroll: true })
}

function onMenuFocusOut(event: FocusEvent): void {
  const next = event.relatedTarget
  if (next instanceof Node && !pathMenu.value?.contains(next)) pathMenu.value?.hidePopover()
}

function menuKeys(event: KeyboardEvent): void {
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
  const items = Array.from(pathMenu.value?.querySelectorAll<HTMLButtonElement>('button:enabled') ?? [])
  if (!items.length) return
  event.preventDefault()
  const index = items.indexOf(document.activeElement as HTMLButtonElement)
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
    : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length
  items[next].focus()
}

async function tabAction(action: 'save' | 'copy' | 'reveal'): Promise<void> {
  const tab = menuTab.value
  pathMenu.value?.hidePopover()
  if (!tab) return
  if (action === 'save') { await useFile().saveTab(tab); return }
  const path = tab.filePath
  if (!path) return
  if (action === 'copy') {
    window.clearTimeout(feedbackTimer)
    copyFeedback.value = false
  }
  try {
    if (action === 'reveal') {
      if (await window.inkdown.exists(path)) await window.inkdown.showItemInFolder(path)
      else state.notice = { text: t('tab.pathMissing', { path }) }
    } else if (await window.inkdown.writeClipboardText(path)) {
      copyFeedback.value = true
      feedbackTimer = window.setTimeout(() => { copyFeedback.value = false }, 1600)
    } else {
      state.notice = { text: t('tab.copyPathFailed') }
    }
  } catch {
    state.notice = { text: t(action === 'copy' ? 'tab.copyPathFailed' : 'tab.revealFailed') }
  }
}

function navigateTab(event: KeyboardEvent, index: number): void {
  if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
    event.preventDefault()
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    void openPathMenu(tabs.value[index].id, rect.left, rect.bottom)
    return
  }
  const last = tabs.value.length - 1
  const destination = { ArrowLeft: (index + last) % (last + 1), ArrowRight: (index + 1) % (last + 1), Home: 0, End: last }[event.key]
  if (destination === undefined || event.altKey || event.ctrlKey || event.metaKey) return
  event.preventDefault()
  state.activeId = tabs.value[destination].id
  nextTick(() => list.value?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus({ preventScroll: true }))
}
const restoring = ref(false)
async function restoreMore(): Promise<void> {
  if (restoring.value) return
  restoring.value = true
  try { await useFile().restoreMoreTabs() } finally { restoring.value = false }
}

/** 正在拖拽的标签 id；null 表示没有拖拽。 */
const draggingId = ref<string | null>(null)
/** 拖拽悬停到的目标标签 id，用于显示插入位置。 */
const overId = ref<string | null>(null)
/** 插入到目标的左侧还是右侧。 */
const dropBefore = ref(true)

function selectTab(id: string): void {
  state.activeId = id
}

/** 关闭标签：先按惯例询问是否保存，用户取消则中止。 */
async function onClose(id: string, e: MouseEvent): Promise<void> {
  e.stopPropagation()
  const tab = state.tabs.find((t) => t.id === id)
  if (!tab) return
  const { confirmClose } = useFile()
  if (!(await confirmClose(tab))) return
  closeTab(id)
}

/* ------------------------------ 标签拖拽排序 ------------------------------ */

// Chromium focuses the tab button on mousedown, before it recognizes a drag.
let focusBeforeDrag: HTMLElement | null = null
function rememberDragFocus(id: string): void {
  focusBeforeDrag = id !== state.activeId && document.activeElement instanceof HTMLElement
    ? document.activeElement : null
}

function onDragStart(id: string, e: DragEvent): void {
  focusBeforeDrag?.focus({ preventScroll: true })
  draggingId.value = id
  // 必须设置 data，否则部分平台上拖拽不会触发
  e.dataTransfer?.setData('text/plain', id)
  if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move'
}

function onDragOver(id: string, e: DragEvent): void {
  if (!draggingId.value || draggingId.value === id) return
  // 允许投放
  e.preventDefault()
  if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
  overId.value = id
  // 指针落在目标左半 → 插到前面，右半 → 插到后面
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect()
  dropBefore.value = e.clientX < rect.left + rect.width / 2
}

function onDrop(id: string, e: DragEvent): void {
  e.preventDefault()
  const from = draggingId.value
  resetDrag()
  if (!from || from === id) return
  moveTab(from, id, dropBefore.value)
}

function onDragEnd(): void {
  focusBeforeDrag?.focus({ preventScroll: true })
  focusBeforeDrag = null
  resetDrag()
}

function resetDrag(): void {
  draggingId.value = null
  overId.value = null
}
</script>

<template>
  <div class="tab-bar">
    <div ref="list" class="tab-list" role="tablist" :aria-label="t('tab.documents')">
      <div
        v-for="(tab, index) in tabs"
        :key="tab.id"
        class="tab"
        :class="{
          active: tab.id === state.activeId,
          dragging: tab.id === draggingId,
          'drop-before': tab.id === overId && dropBefore,
          'drop-after': tab.id === overId && !dropBefore
        }"
        :title="(tab.filePath || tab.title) + (isDirty(tab) ? t('tab.unsaved') : '')"
        draggable="true"
        @contextmenu.prevent.stop="openPathMenu(tab.id, $event.clientX, $event.clientY)"
        @click="selectTab(tab.id)"
        @mousedown.left="rememberDragFocus(tab.id)"
        @mousedown.middle="onClose(tab.id, $event)"
        @dragstart="onDragStart(tab.id, $event)"
        @dragover="onDragOver(tab.id, $event)"
        @drop="onDrop(tab.id, $event)"
        @dragend="onDragEnd"
      >
        <button class="tab-title" role="tab" aria-haspopup="menu" :id="'tab-button-' + tab.id" aria-controls="document-panel"
          :aria-selected="tab.id === state.activeId" :tabindex="tab.id === state.activeId ? 0 : -1"
          @keydown="navigateTab($event, index)">{{ tabLabel(tab) }}</button>
        <button class="tab-close" :title="`${t('tab.close')} (${displayShortcutFor('file:closeTab')})`" @click="onClose(tab.id, $event)">×</button>
      </div>
    </div>
    <div ref="pathMenu" popover="auto" role="menu" class="tab-path-menu" :aria-label="t('tab.pathMenu')"
      @keydown="menuKeys" @focusout="onMenuFocusOut">
      <button role="menuitem" :disabled="!menuTab?.filePath" @click="tabAction('copy')">{{ t('tab.copyPath') }}</button>
      <button role="menuitem" :disabled="!menuTab?.filePath" @click="tabAction('reveal')">{{ t('tree.reveal') }}</button>
      <button v-if="menuTab && !menuTab.filePath" role="menuitem" @click="tabAction('save')">{{ t('tab.saveFirst') }}</button>
    </div>
    <span role="status" class="path-feedback">{{ copyFeedback ? t('tab.pathCopied') : '' }}</span>
    <button v-if="state.deferredSessionFiles.length" class="tab-restore" :disabled="restoring"
      @click="restoreMore">{{ t('session.restoreMore', { count: state.deferredSessionFiles.length }) }}</button>
    <button class="tab-new" :title="`${t('tab.new')} (${displayShortcutFor('file:new')})`" @click="executeCommand('file:new')">+</button>
    <button
      class="tab-settings" :aria-label="t('tab.settings')"
      :title="`${t('tab.settings')} (${displayShortcutFor('app:preferences')})`"
      @click="executeCommand('app:preferences')"
    >
      <svg aria-hidden="true" viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
        <path d="M3 5h8m4 0h2M3 10h2m4 0h8M3 15h6m4 0h4"/><circle cx="13" cy="5" r="2"/><circle cx="7" cy="10" r="2"/><circle cx="11" cy="15" r="2"/>
      </svg>
    </button>
  </div>
</template>

<style scoped>
.tab-bar {
  display: flex;
  align-items: stretch;
  height: 34px;
  background: var(--ty-tabbar-bg);
  border-bottom: 1px solid var(--ty-border);
  user-select: none;
  overflow: hidden;
}
.tab-path-menu {
  position: fixed;
  inset: auto;
  margin: 0;
  min-width: 160px;
  max-width: calc(100vw - 8px);
  padding: 4px;
  color: var(--ty-text);
  background: var(--ty-bg);
  border: 1px solid var(--ty-border);
  border-radius: 6px;
  box-shadow: 0 4px 16px rgb(0 0 0 / 16%);
}
.tab-path-menu button {
  display: block;
  width: 100%;
  padding: 6px 10px;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: 13px;
  text-align: start;
  cursor: pointer;
}
.tab-path-menu button:is(:hover, :focus-visible):enabled { background: var(--ty-hover); }
.tab-path-menu button:disabled { color: var(--ty-muted); opacity: .6; cursor: default; }
.path-feedback { align-self: center; color: var(--ty-muted); font-size: 12px; white-space: nowrap; }
.path-feedback:not(:empty) { margin-inline: 8px; }
.tab-list {
  display: flex;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.tab-list::-webkit-scrollbar {
  display: none;
}
.tab {
  display: flex;
  align-items: center;
  gap: 6px;
  max-width: 190px;
  min-width: 90px;
  padding: 0 8px 0 12px;
  border-right: 1px solid var(--ty-border);
  font-size: 12px;
  color: var(--ty-muted);
  cursor: pointer;
  white-space: nowrap;
}
.tab:hover {
  background: var(--ty-hover);
}
.tab.active {
  color: var(--ty-text);
  background: var(--ty-bg);
  box-shadow: inset 0 2px 0 var(--ty-accent);
}
/* 拖拽中：半透明，并给出插入位置的指示线 */
.tab.dragging {
  opacity: 0.45;
}
.tab.drop-before {
  box-shadow: inset 2px 0 0 var(--ty-accent);
}
.tab.drop-after {
  box-shadow: inset -2px 0 0 var(--ty-accent);
}
.tab.active.drop-before {
  box-shadow: inset 2px 0 0 var(--ty-accent), inset 0 2px 0 var(--ty-accent);
}
.tab.active.drop-after {
  box-shadow: inset -2px 0 0 var(--ty-accent), inset 0 2px 0 var(--ty-accent);
}
.tab-title {
  flex: 1;
  align-self: stretch;
  min-width: 0;
  border: 0;
  padding: 0 2px;
  color: inherit;
  background: transparent;
  font: inherit;
  white-space: nowrap;
  text-align: start;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tab-close {
  flex: none;
  width: 16px;
  height: 16px;
  line-height: 14px;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: inherit;
  font-size: 14px;
  cursor: pointer;
  opacity: 0;
}
.tab:hover .tab-close,
.tab.active .tab-close {
  opacity: 0.7;
}
.tab-close:hover {
  background: var(--ty-hover-strong);
  opacity: 1;
}
.tab-restore {
  flex: none;
  align-self: center;
  margin-inline: 6px;
  padding: 3px 8px;
  border: 1px solid var(--ty-border);
  border-radius: 5px;
  color: var(--ty-text);
  background: var(--ty-bg);
  cursor: pointer;
}
.tab-restore:hover { background: var(--ty-hover); }
.tab-bar button:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: -2px; }
.tab-new {
  flex: none;
  width: 32px;
  border: 0;
  border-left: 1px solid var(--ty-border);
  background: transparent;
  color: var(--ty-muted);
  font-size: 16px;
  cursor: pointer;
}
.tab-new:hover {
  background: var(--ty-hover);
  color: var(--ty-text);
}
.tab-settings {
  flex: none;
  width: 32px;
  border: 0;
  border-left: 1px solid var(--ty-border);
  background: transparent;
  color: var(--ty-muted);
  font-size: 14px;
  cursor: pointer;
}
.tab-settings:hover {
  background: var(--ty-hover);
  color: var(--ty-text);
}
</style>
