<script setup lang="ts">
import { computed } from 'vue'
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

const renderedLabel = computed(() => tab.value?.readingMode ? t('status.reading') : t('status.wysiwyg'))
</script>

<template>
  <footer class="status-bar">
    <div class="status-left">
      <button v-if="state.viewMode === 'wysiwyg'" class="status-btn reading-back" :disabled="!state.readingMode || !state.readingCanGoBack"
        :title="`${t('reading.back')} · Alt+←`" @click="executeCommand('reading:back')">← {{ t('reading.back') }}</button>
      <span class="status-item">{{ savedLabel }}</span>
      <span v-if="tab?.filePath" class="status-item path" :title="tab.filePath">
        {{ tab.filePath }}
      </span>
    </div>
    <div class="status-right">
      <div class="view-switch" role="group" :aria-label="t('menu.view')">
        <!--
          所见即所得按钮：已在所见即所得时点击切换编辑 / 阅读，
          在其它视图时点击先回到所见即所得。
        -->
        <button class="status-btn" :class="{ on: state.viewMode === 'wysiwyg' }" :aria-pressed="state.viewMode === 'wysiwyg'"
          :title="state.viewMode === 'wysiwyg'
            ? (state.readingMode ? t('view.readingToEditHint') : t('view.editToReadingHint'))
            : undefined"
          @click="state.viewMode === 'wysiwyg'
            ? executeCommand('view:toggleReading')
            : (state.viewMode = 'wysiwyg')">
          <svg v-if="tab?.readingMode" aria-hidden="true" viewBox="0 0 16 16"><path d="M8 4c-1.5-1-4-1.5-6-1v9c2-.5 4.5 0 6 1 1.5-1 4-1.5 6-1V3c-2-.5-4.5 0-6 1Zm0 0v9"/></svg>
          {{ renderedLabel }}
        </button>
        <button class="status-btn source-preview-toggle" :class="{ on: state.viewMode === 'split' }" :aria-pressed="state.viewMode === 'split'"
          @click="state.viewMode = 'split'">{{ t('view.splitPreview') }}</button>
        <button class="status-btn" :class="{ on: state.viewMode === 'source' }" :aria-pressed="state.viewMode === 'source'"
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
      <button v-if="state.viewMode !== 'wysiwyg'" class="status-btn" :class="{ on: state.focusMode }" :title="`${t('menu.view.toggleFocus')} ${displayShortcutFor('view:toggleFocus')}`" @click="executeCommand('view:toggleFocus')">
        {{ t('status.focus') }}
      </button>
      <button v-if="state.viewMode !== 'wysiwyg'"
        class="status-btn"
        :class="{ on: state.typewriterMode }"
        :title="`${t('menu.view.toggleTypewriter')} ${displayShortcutFor('view:toggleTypewriter')}`"
        @click="executeCommand('view:toggleTypewriter')"
      >
        {{ t('status.typewriter') }}
      </button>
      <button class="status-btn" :title="t('status.switchTheme', { theme: themeLabel })" @click="executeCommand('view:toggleTheme')">
        {{ themeLabel }}
      </button>
      <span class="status-item">{{ t('status.words', { n: state.wordCount }) }}</span>
      <span class="status-item">{{ cursorLabel }}</span>
      <span class="status-item zoom">{{ Math.round(state.zoom * 100) }}%</span>
    </div>
  </footer>
</template>

<style scoped>
.status-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 26px;
  flex: none;
  padding: 0 10px;
  border-top: 1px solid var(--ty-border);
  background: var(--ty-statusbar-bg);
  font-size: 11px;
  color: var(--ty-muted);
  user-select: none;
}
.status-left,
.status-right {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.status-item {
  white-space: nowrap;
}
.status-item.path {
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 46vw;
}
.status-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: var(--ty-muted);
  font-size: 11px;
  padding: 2px 6px;
  cursor: pointer;
}
.status-btn:disabled { opacity: .4; cursor: default; }
.status-btn:hover {
  background: var(--ty-hover);
  color: var(--ty-text);
}
.status-btn.on {
  color: var(--ty-accent);
  background: var(--ty-active);
}
.columns-toggle svg {
  width: 15px;
  height: 13px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.25;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.split-toggle span {
  max-width: 76px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.zoom {
  min-width: 34px;
  text-align: right;
}
</style>

<style scoped>
.view-switch { display: inline-flex; align-items: stretch; gap: 2px; padding: 2px; border-radius: 6px; background: var(--ty-hover); }
.view-switch .status-btn { min-height: 18px; padding: 1px 8px; border-radius: 4px; white-space: nowrap; }
.view-switch .status-btn.on { background: var(--ty-bg); color: var(--ty-text); font-weight: 600; box-shadow: 0 0 0 1px var(--ty-border); }
.view-switch svg { width: 13px; height: 13px; fill: none; stroke: currentColor; stroke-linejoin: round; }
.status-btn:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: -1px; }
@media (max-width: 800px) { .status-right { gap: 3px; } .status-item.path { max-width: 25vw; } }
</style>
