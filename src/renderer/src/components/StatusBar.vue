<script setup lang="ts">
import { computed, nextTick } from 'vue'
import { getActiveTab, isDirty, state } from '../store'
import { displayShortcutFor, executeCommand } from '../composables/useCommands'
import { useI18n } from '../composables/useI18n'

const { t } = useI18n()
const tab = computed(() => getActiveTab())

const themeLabel = computed(() => t(`theme.${state.theme}`))

const savedLabel = computed(() => {
  const t0 = tab.value
  if (!t0) return ''
  if (!t0.filePath) return t('status.notSavedToFile')
  return isDirty(t0) ? t('status.unsaved') : t('status.saved')
})

const cursorLabel = computed(() => {
  const anchor = tab.value?.cursor?.anchor
  if (!anchor) return t('status.lineNone')
  // cursor 是源码模式的行列坐标，取行号展示（从 1 开始计数更符合直觉）
  return t('status.line', { n: anchor.line + 1 })
})

async function selectRendered(readOnly: boolean): Promise<void> {
  const current = tab.value
  if (!current) return
  current.readingMode = readOnly
  state.viewMode = 'wysiwyg'
  if (readOnly) return

  await nextTick()
  if (tab.value === current && state.viewMode === 'wysiwyg' && !state.readingMode) {
    await executeCommand('view:focusEditor')
  }
}
</script>

<template>
  <footer class="status-bar">
    <div class="status-left">
      <button v-if="state.viewMode === 'wysiwyg'" class="status-btn reading-back" :disabled="!state.readingMode || !state.readingCanGoBack"
        :title="`${t('reading.back')} · Alt+←`" :aria-label="t('reading.back')" @click="executeCommand('reading:back')">←</button>
      <button v-if="state.viewMode === 'wysiwyg'" class="status-btn reading-forward" :disabled="!state.readingMode || !state.readingCanGoForward"
        :title="`${t('reading.forward')} · Alt+→`" :aria-label="t('reading.forward')" @click="executeCommand('reading:forward')">→</button>
      <span class="status-item save-state" :class="{ pending: tab && isDirty(tab) }">{{ savedLabel }}</span>
      <span v-if="tab?.filePath" class="status-item path" :title="tab.filePath">
        {{ tab.filePath }}
      </span>
    </div>
    <div class="status-right">
      <div class="view-controls">
      <div class="view-switch" role="group" :aria-label="t('menu.view')">
        <button class="status-btn view-read" :class="{ on: state.readingMode }" :aria-pressed="state.readingMode"
          :title="t('view.readOnlyHint')" @click="selectRendered(true)">
          <svg aria-hidden="true" viewBox="0 0 16 16"><rect x="3.2" y="7" width="9.6" height="7.3" rx="1.8"/><path d="M5.2 7V4.5a2.8 2.8 0 0 1 5.6 0V7"/></svg>
          {{ t('status.readOnly') }}
        </button>
        <button class="status-btn view-edit" :class="{ on: state.viewMode === 'wysiwyg' && !state.readingMode }"
          :aria-pressed="state.viewMode === 'wysiwyg' && !state.readingMode" :title="t('status.wysiwyg')"
          @mousedown.left.prevent @click="selectRendered(false)">{{ t('menu.edit') }}</button>
        <button class="status-btn source-preview-toggle" :class="{ on: state.viewMode === 'split' }" :aria-pressed="state.viewMode === 'split'"
          @click="state.viewMode = 'split'">{{ t('view.splitPreview') }}</button>
        <button class="status-btn view-source" :class="{ on: state.viewMode === 'source' }" :aria-pressed="state.viewMode === 'source'"
          @click="state.viewMode = 'source'">{{ t('status.source') }}</button>
      </div>
      <button v-if="state.viewMode === 'wysiwyg'" class="status-btn columns-toggle"
        :class="{ on: state.wysiwygColumns }" :aria-pressed="state.wysiwygColumns"
        :title="t('view.continuousColumnsHint')" @click="executeCommand('view:toggleColumns')">
        <svg viewBox="0 0 16 14" aria-hidden="true">
          <rect x="1.2" y="1.2" width="13.6" height="11.6" rx="2" />
          <path d="M8 1.8v10.4M3.2 4.4h2.6M3.2 6.5h2.6M10.2 4.4h2.6M10.2 6.5h2.6" />
        </svg>
        {{ t('view.continuousColumns') }}
      </button>
      <button v-if="state.viewMode !== 'wysiwyg'" class="status-btn" :class="{ on: state.focusMode }" :aria-pressed="state.focusMode" :title="`${t('menu.view.toggleFocus')} ${displayShortcutFor('view:toggleFocus')}`" @click="executeCommand('view:toggleFocus')">
        {{ t('status.focus') }}
      </button>
      <button v-if="state.viewMode !== 'wysiwyg'"
        class="status-btn"
        :class="{ on: state.typewriterMode }"
        :aria-pressed="state.typewriterMode"
        :title="`${t('menu.view.toggleTypewriter')} ${displayShortcutFor('view:toggleTypewriter')}`"
        @click="executeCommand('view:toggleTypewriter')"
      >
        {{ t('status.typewriter') }}
      </button>
      </div>
      <div class="status-meta">
      <button class="status-btn" :title="t('status.switchTheme', { theme: themeLabel })" @click="executeCommand('view:toggleTheme')">
        {{ themeLabel }}
      </button>
      <span class="status-item word-count">
        <strong v-if="state.selectionWordCount !== null">{{ t('status.selected', { n: state.selectionWordCount }) }} / </strong>{{ t('status.words', { n: state.wordCount }) }}
      </span>
      <span class="status-item">{{ cursorLabel }}</span>
      <span class="status-item zoom">{{ Math.round(state.zoom * 100) }}%</span>
      </div>
    </div>
  </footer>
</template>

<style scoped>
.status-bar {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto auto;
  grid-template-areas: "document views meta";
  align-items: center;
  gap: 3px 10px;
  flex: none;
  padding: 3px 10px;
  border-top: 1px solid var(--ty-border);
  background: var(--ty-statusbar-bg);
  color: var(--ty-muted);
  font-size: 11px;
  user-select: none;
}
.status-right { display: contents; }
.status-left, .view-controls, .status-meta, .view-switch {
  display: flex;
  align-items: center;
  min-width: 0;
}
.status-left { grid-area: document; gap: 4px; }
.view-controls { grid-area: views; gap: 4px; }
.status-meta {
  grid-area: meta;
  gap: 8px;
  padding-inline-start: 8px;
  border-inline-start: 1px solid var(--ty-border);
  font-variant-numeric: tabular-nums;
}
.status-item, .status-btn { white-space: nowrap; }
.word-count strong { color: var(--ty-accent); font-weight: 600; }
.status-item.path { overflow: hidden; text-overflow: ellipsis; }
.save-state { color: var(--ty-text); }
.save-state.pending::before {
  content: '';
  display: inline-block;
  width: 5px;
  height: 5px;
  margin-inline-end: 4px;
  border-radius: 50%;
  background: var(--ty-accent);
  vertical-align: 2px;
}
.status-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  min-height: 22px;
  padding: 1px 6px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--ty-text);
  font: inherit;
  cursor: pointer;
}
.status-btn:disabled { opacity: .42; cursor: default; }
.status-btn:enabled:hover { background: var(--ty-hover-strong); }
.status-btn.on { color: var(--ty-accent); background: var(--ty-active); }
.status-left .status-btn { min-width: 23px; padding-inline: 3px; }
.status-btn:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: -2px; }
.view-switch { gap: 2px; padding: 2px; border-radius: 6px; background: var(--ty-hover); }
.view-switch .status-btn { padding-inline: 8px; }
.view-switch .status-btn.on {
  background: var(--ty-bg);
  color: var(--ty-text);
  font-weight: 600;
  box-shadow: 0 0 0 1px var(--ty-border);
}
.status-btn svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.25;
  stroke-linecap: round;
  stroke-linejoin: round;
}
@media (max-width: 960px) {
  .status-bar {
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas: "document meta" "views views";
    padding: 3px 8px 4px;
  }
  .view-controls { border-top: 1px solid var(--ty-border); padding-top: 3px; }
}
</style>
