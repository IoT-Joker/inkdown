<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { state } from '../store'
import { readingCommandAllowed } from '../editor/reading'
import {
  commandLabelKey,
  displayShortcutFor,
  executeCommand,
  listCommandIds
} from '../composables/useCommands'
import { useI18n } from '../composables/useI18n'

/**
 * 命令面板：模糊检索并执行所有已注册命令。
 *
 * 列出命令中心里已注册的全部命令，按名称模糊过滤后回车执行。
 * 命令的显示名复用 i18n 词条：命令 id 形如 'file:new'，
 * 对应词条 'menu.file.new'；取不到时退回 id 本身。
 */

const { t } = useI18n()
const query = ref('')
const activeIndex = ref(0)
const dialog = ref<HTMLDialogElement>()
const listRef = ref<HTMLElement | null>(null)

interface PaletteItem {
  id: string
  label: string
  shortcut: string
  /** 搜索范围包括命令名称、内部标识和当前快捷键。 */
  haystack: string
}

/** 命令的显示名：优先菜单词条，其次回退映射，最后才是 id。 */
function displayName(id: string): string {
  const key = commandLabelKey(id)
  const label = t(key)
  if (label !== key) return label
  return id
}

/**
 * 内部辅助命令，不应出现在用户可见的命令面板里。
 * 它们不面向用户，只是菜单/快捷键实现中复用的中间步骤。
 */
const INTERNAL_COMMANDS = new Set(['view:focusEditor', 'app:commandPalette', 'app:quit', 'file:openRecent'])
const common = ['file:open', 'edit:find', 'view:toggleOutline', 'view:toggleColumns', 'file:reopenClosed',
  'file:save', 'file:exportPdf', 'app:preferences', 'help:shortcuts']
function priority(id: string): number {
  const index = common.indexOf(id)
  return index < 0 ? common.length : index
}

const allItems = computed<PaletteItem[]>(() =>
  listCommandIds()
    .filter((id) => !id.startsWith('test:') && !INTERNAL_COMMANDS.has(id))
    .filter(id => state.viewMode !== 'wysiwyg' || !state.readingMode || readingCommandAllowed(id))
    .sort((a, b) => priority(a) - priority(b))
    .map((id) => {
      const label = displayName(id)
      const shortcut = displayShortcutFor(id)
      return {
        id,
        label,
        shortcut,
        haystack: `${id} ${shortcut} ${label} ${id.replace(':', ' ')}`.toLowerCase()
      }
    })
)

/** 按关键词过滤；支持空格分隔的多词「与」匹配。 */
const filtered = computed<PaletteItem[]>(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return allItems.value
  const terms = q.split(/\s+/).filter(Boolean)
  return allItems.value.filter(it => terms.every(term => it.haystack.includes(term)))
    .sort((a, b) => Number(b.label.toLowerCase().startsWith(q)) - Number(a.label.toLowerCase().startsWith(q)))
})

watch(filtered, () => {
  activeIndex.value = 0
  if (listRef.value) listRef.value.scrollTop = 0
})

onMounted(() => dialog.value?.showModal())

function close(): void {
  dialog.value?.close()
  state.paletteVisible = false
}

async function run(item: PaletteItem | undefined): Promise<void> {
  if (!item) return
  close()
  await executeCommand(item.id)
}

function onKeydown(e: KeyboardEvent): void {
  if (e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') {
    e.preventDefault()
    close()
    return
  }
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    activeIndex.value = Math.max(0, Math.min(activeIndex.value + 1, filtered.value.length - 1))
    scrollActiveIntoView()
    return
  }
  if (e.key === 'ArrowUp') {
    e.preventDefault()
    activeIndex.value = Math.max(activeIndex.value - 1, 0)
    scrollActiveIntoView()
    return
  }
  if (e.key === 'Enter') {
    e.preventDefault()
    void run(filtered.value[activeIndex.value])
  }
}

function scrollActiveIntoView(): void {
  nextTick(() => {
    const el = listRef.value?.querySelector('.palette-item.active') as HTMLElement | null
    el?.scrollIntoView({ block: 'nearest' })
  })
}
</script>

<template>
  <dialog ref="dialog" class="palette-mask" :aria-label="t('palette.title')"
    @click.self="close" @keydown.stop @cancel.prevent="close">
    <div class="palette">
      <div class="palette-input-row">
        <span class="palette-icon" aria-hidden="true">›</span>
        <input
          autofocus role="combobox" aria-expanded="true" aria-controls="palette-options"
          :aria-label="t('palette.title')" aria-autocomplete="list"
          :aria-activedescendant="filtered.length ? 'command-' + activeIndex : undefined"
          v-model="query"
          class="palette-input"
          :placeholder="t('palette.placeholder')"
          @keydown="onKeydown"
        />
      </div>
      <div id="palette-options" ref="listRef" class="palette-list" role="listbox" :aria-label="t('palette.title')">
        <p v-if="!filtered.length" class="palette-empty">{{ t('palette.empty') }}</p>
        <button
          v-for="(item, i) in filtered"
          :key="item.id"
          :id="'command-' + i" class="palette-item" role="option"
          :aria-selected="i === activeIndex" tabindex="-1" @mousedown.prevent
          :class="{ active: i === activeIndex }"
          @mousemove="activeIndex = i"
          @click="run(item)"
        >
          <span class="palette-label">{{ item.label }}</span>
          <kbd v-if="item.shortcut" class="palette-key">{{ item.shortcut }}</kbd>
        </button>
      </div>
      <div class="palette-hint">{{ t('palette.hint') }}</div>
    </div>
  </dialog>
</template>

<style scoped>
.palette-mask {
  margin: 12vh auto auto;
  padding: 0;
  width: min(560px, 92vw);
  border: 0;
  background: transparent;
  color: var(--ty-text);
  overflow: visible;
}
.palette-mask::backdrop { background: rgb(12 19 30 / 32%); }
.palette {
  display: flex;
  flex-direction: column;
  max-height: min(60vh, 396px);
  border: 1px solid var(--ty-border);
  border-radius: 10px;
  background: var(--ty-bg);
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.34);
  overflow: hidden;
}
.palette-input-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  padding: 10px 14px;
  border-bottom: 1px solid var(--ty-border);
}
.palette-icon {
  flex: none;
  color: var(--ty-accent);
  font-size: 16px;
}
.palette-input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--ty-text);
  font-size: 14px;
  font-family: inherit;
}
.palette-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px;
}
.palette-empty {
  margin: 0;
  padding: 16px 12px;
  color: var(--ty-muted);
  font-size: 13px;
}
.palette-item {
  font-family: inherit;
  min-height: 34px;
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 6px 10px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--ty-text);
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}
.palette-item.active {
  background: var(--ty-active);
}
.palette-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.palette-key {
  flex: none;
  padding: 2px 6px;
  border: 1px solid var(--ty-border);
  border-radius: 4px;
  background: var(--ty-sidebar-bg);
  color: color-mix(in srgb, var(--ty-muted) 62%, var(--ty-text));
  font: inherit;
  font-size: 12px;
}
.palette-hint {
  flex: none;
  padding: 6px 14px;
  border-top: 1px solid var(--ty-border);
  background: var(--ty-sidebar-bg);
  color: var(--ty-muted);
  font-size: 11px;
}
</style>
