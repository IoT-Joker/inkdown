<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { getActiveTab, isDirty, state, closeTab, tabLabel, moveTab } from '../store'
import { displayShortcutFor, executeCommand } from '../composables/useCommands'
import { useFile } from '../composables/useFile'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()
const tabs = computed(() => state.tabs)
const list = ref<HTMLElement | null>(null)
watch(() => state.activeId, () => {
  nextTick(() => list.value?.querySelector('[aria-selected="true"]')?.closest('.tab')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }))
})

function navigateTab(event: KeyboardEvent, index: number): void {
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

function onDragStart(id: string, e: DragEvent): void {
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
        @click="selectTab(tab.id)"
        @mousedown.middle="onClose(tab.id, $event)"
        @dragstart="onDragStart(tab.id, $event)"
        @dragover="onDragOver(tab.id, $event)"
        @drop="onDrop(tab.id, $event)"
        @dragend="onDragEnd"
      >
        <button class="tab-title" role="tab" :id="'tab-button-' + tab.id" aria-controls="document-panel"
          :aria-selected="tab.id === state.activeId" :tabindex="tab.id === state.activeId ? 0 : -1"
          @keydown="navigateTab($event, index)">{{ tabLabel(tab) }}</button>
        <button class="tab-close" :title="`${t('tab.close')} (${displayShortcutFor('file:closeTab')})`" @click="onClose(tab.id, $event)">×</button>
      </div>
    </div>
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
