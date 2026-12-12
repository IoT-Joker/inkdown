<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { getActiveTab, state } from '../store'
import { displayShortcutFor, executeCommand } from '../composables/useCommands'
import { useI18n } from '../composables/useI18n'
import FileTreeNode from './FileTreeNode.vue'

const { t } = useI18n()
const activeTab = computed(getActiveTab)
const filter = ref('')
const headingQuery = ref('')
const candidate = ref(0)
const headingsTree = ref<HTMLElement | null>(null)
const searching = computed(() => Boolean(headingQuery.value.trim()))

const filteredChildren = computed(() => {
  const children = state.workspace?.children ?? []
  if (!filter.value.trim()) return children
  const q = filter.value.toLowerCase()
  const match = (e: any): any => {
    if (e.name.toLowerCase().includes(q)) return e
    if (e.children) {
      const kids = e.children.map(match).filter(Boolean)
      if (kids.length) return { ...e, children: kids }
    }
    return null
  }
  return children.map(match).filter(Boolean)
})

/** 点击大纲跳转到对应标题。muya 的标题块没有 slug 属性，
 *  因此按标题块在文档中的出现顺序定位，再交给编辑器滚动显示。 */
function onOutlineClick(index: number): void {
  if (state.readingMode) {
    window.dispatchEvent(new CustomEvent('inkdown:reading-heading', { detail: { id: state.activeId, index } }))
    return
  }
  if (state.viewMode !== 'wysiwyg') {
    const line = state.outline[index]?.line
    if (line != null) window.dispatchEvent(new CustomEvent('inkdown:goto-line', { detail: { line: line + 1 } }))
    return
  }
  const muya = (window as unknown as { __inkdownMuya?: { domNode: HTMLElement; revealElement(e: Element): void } }).__inkdownMuya
  if (!muya) return
  const headings = muya.domNode.querySelectorAll<HTMLElement>('.mu-container > .mu-atx-heading, .mu-container > .mu-setext-heading')
  const el = headings[index]
  if (!el) return
  muya.revealElement(el)
  el.scrollIntoView({ behavior: 'smooth', block: 'center' })
}

/** 大纲缩进：按标题层级左移，形成树状观感。 */
function outlineIndent(level: number): string {
  return `${8 + (level - 1) * 14}px`
}

/**
 * 大纲某一项是否为「当前所在章节」。
 *
 * 阅读模式下用阅读分页给出的 heading 索引（更准），
 * 其它模式（所见即所得 / 分栏 / 源码）用滚动位置算出的索引。
 * 两者分开是因为阅读模式的分页逻辑与普通滚动不是一回事。
 */
function isOutlineActive(index: number): boolean {
  if (state.readingMode) return state.readingHeadingIndex === index
  return state.outlineActiveIndex === index
}

/* ------------------------------ 大纲折叠 ------------------------------ */

/**
 * 折叠状态按「标签 + 标题 slug」记录。
 *
 * 按标签分组的原因：不同文档可能有同名标题，
 * 若只按 slug 存，切文档后会出现「上一份的折叠带到这里」。
 */
const collapsed = ref<Set<string>>(new Set())

/** 折叠键：同一文档内唯一标识一个标题。 */
function outlineKey(item: { slug: string; level: number }, index: number): string {
  return `${state.activeId}::${index}::${item.slug}`
}

/** 换文档时清空折叠，避免串到别的文档。 */
watch(
  () => state.activeId,
  () => {
    collapsed.value.clear()
    headingQuery.value = ''
  }
)

/**
 * 每个大纲项是否有子标题。
 *
 * 判定方式：向后扫，直到遇到层级 <= 当前层级的标题；
 * 中途若出现层级更深的，说明有子节点。
 */
const outlineHasChildren = computed<boolean[]>(() => {
  const list = state.outline
  return list.map((item, i) => i + 1 < list.length && list[i + 1].level > item.level)
})

/**
 * 实际渲染的大纲项下标。
 *
 * 被折叠节点之后的、层级更深的项全部隐藏 —— 这正是「折叠」的含义。
 */
const visibleOutline = computed<number[]>(() => {
  const list = state.outline
  const visible: number[] = []
  // 记录当前生效的折叠层级：一旦某个祖先被折叠，所有更深的都跳过
  let hideDepth: number | null = null
  for (let i = 0; i < list.length; i++) {
    const level = list[i].level
    // 遇到层级不深于折叠点的标题，说明已离开该折叠区间
    if (hideDepth !== null && level <= hideDepth) hideDepth = null
    if (hideDepth !== null) continue
    visible.push(i)
    if (outlineHasChildren.value[i] && collapsed.value.has(outlineKey(list[i], i))) {
      hideDepth = level
    }
  }
  return visible
})

const normalizeHeading = (text: string): string => text.normalize('NFKC').toLowerCase()
const headingIndex = computed(() => {
  const trail: { level: number; text: string }[] = []
  return state.outline.map((heading, index) => {
    while (trail.length && trail[trail.length - 1].level >= heading.level) trail.pop()
    const context = trail.map(parent => parent.text).join(' › ')
    trail.push(heading)
    return { index, context, title: normalizeHeading(heading.text), path: normalizeHeading(context) }
  })
})
const outlineRows = computed(() => {
  if (!searching.value) return visibleOutline.value
  const terms = normalizeHeading(headingQuery.value.trim()).split(/\s+/)
  return headingIndex.value.filter(item =>
    terms.some(term => item.title.includes(term)) &&
    terms.every(term => item.title.includes(term) || item.path.includes(term))
  ).map(item => item.index)
})
watch(headingQuery, () => { candidate.value = 0 })

function onSearchKey(event: KeyboardEvent): void {
  if (event.isComposing || event.keyCode === 229) return
  const canNavigate = event.key === 'ArrowLeft' && state.readingCanGoBack || event.key === 'ArrowRight' && state.readingCanGoForward
  if (canNavigate && event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && state.readingMode) {
    event.preventDefault()
    event.stopPropagation()
    void executeCommand(event.key === 'ArrowLeft' ? 'reading:back' : 'reading:forward')
    return
  }
  if (!searching.value) return
  if (event.key === 'Escape') {
    event.preventDefault()
    headingQuery.value = ''
    return
  }
  const count = outlineRows.value.length
  if (!count) return
  if (event.key === 'Enter') {
    event.preventDefault()
    onOutlineClick(outlineRows.value[Math.min(candidate.value, count - 1)])
    return
  }
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
  event.preventDefault()
  candidate.value = Math.max(0, Math.min(count - 1, candidate.value + (event.key === 'ArrowDown' ? 1 : -1)))
  nextTick(() => headingsTree.value?.querySelector('.search-candidate')?.scrollIntoView({ block: 'nearest' }))
}

/** 切换某个标题的折叠状态。 */
function toggleOutline(index: number): void {
  const item = state.outline[index]
  if (!item) return
  const key = outlineKey(item, index)
  // Set 的变更不会被 Vue 追踪，必须换一个新 Set
  const next = new Set(collapsed.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  collapsed.value = next
}

/** 一键收起所有有子节点的标题。 */
function collapseAll(): void {
  const next = new Set<string>()
  for (let i = 0; i < state.outline.length; i++) {
    if (outlineHasChildren.value[i]) {
      next.add(outlineKey(state.outline[i], i))
    }
  }
  collapsed.value = next
}

/** 一键展开。 */
function expandAll(): void {
  collapsed.value = new Set()
}
</script>

<template>
  <aside class="sidebar" :class="{ collapsed: !state.sidebarVisible }">
    <div class="sidebar-tabs">
      <button
        class="sidebar-tab"
        :class="{ active: state.sidebarTab === 'files' }"
        @click="state.sidebarTab = 'files'"
      >
        {{ t('sidebar.files') }}
      </button>
      <button
        class="sidebar-tab"
        :class="{ active: state.sidebarTab === 'outline' }"
        @click="state.sidebarTab = 'outline'"
      >
        {{ t('sidebar.outline') }}
      </button>
      <button class="sidebar-hide" :title="t('sidebar.hide')" @click="state.sidebarVisible = false">«</button>
    </div>

    <div v-show="state.sidebarTab === 'files'" class="sidebar-body">
      <div v-if="state.workspace" class="sidebar-actions">
        <button class="mini-btn" :title="t('sidebar.openFolder')" @click="executeCommand('file:openFolder')">
          {{ t('sidebar.openFolder') }}
        </button>
        <button
          class="mini-btn"
          :title="t('sidebar.refresh')"
          @click="$emit('refresh')"
        >
          {{ t('sidebar.refresh') }}
        </button>
      </div>
      <input v-if="state.workspace" v-model="filter" class="sidebar-filter" :placeholder="t('sidebar.filter')" />
      <div class="tree">
        <template v-if="state.workspace">
          <div class="workspace-name">{{ state.workspace.name }}</div>
          <FileTreeNode
            v-for="child in filteredChildren"
            :key="child.path"
            :entry="child"
            :depth="0"
            @refresh="$emit('refresh')"
          />
        </template>
        <section v-else class="file-start">
          <template v-if="activeTab?.filePath">
            <p class="file-caption">{{ t('sidebar.currentFile') }}</p>
            <strong class="file-title" :title="activeTab.filePath">{{ activeTab.title }}</strong>
          </template>
          <p v-else class="file-caption">{{ t('sidebar.noFolder') }}</p>
          <div class="file-start-actions">
            <button type="button" @click="executeCommand('file:open')">
              {{ t('menu.file.open') }} <kbd>{{ displayShortcutFor('file:open') }}</kbd>
            </button>
            <button type="button" @click="executeCommand('file:openFolder')">
              {{ t('menu.file.openFolder') }} <kbd>{{ displayShortcutFor('file:openFolder') }}</kbd>
            </button>
          </div>
        </section>
      </div>
    </div>

    <div v-show="state.sidebarTab === 'outline'" class="sidebar-body">
      <!-- 大纲工具条：一键折叠/展开，长文档时按层级收起更易浏览 -->
      <input v-if="state.outline.length || searching" v-model="headingQuery"
        class="sidebar-filter heading-filter" type="search" role="combobox" autocomplete="off"
        :aria-label="t('sidebar.searchHeadings')" :placeholder="t('sidebar.searchHeadings')"
        :aria-expanded="searching" aria-controls="outline-results"
        :aria-activedescendant="searching && outlineRows[candidate] != null ? 'outline-heading-' + outlineRows[candidate] : undefined"
        @keydown="onSearchKey" />
      <div v-if="state.outline.length && !searching" class="outline-tools">
        <button class="mini-btn" :title="t('sidebar.collapseAll')" @click="collapseAll">
          {{ t('sidebar.collapseAllShort') }}
        </button>
        <button class="mini-btn" :title="t('sidebar.expandAll')" @click="expandAll">
          {{ t('sidebar.expandAllShort') }}
        </button>
      </div>
      <div id="outline-results" ref="headingsTree" class="tree" :role="searching ? 'listbox' : undefined" :aria-label="t('sidebar.outline')">
        <p v-if="searching && !outlineRows.length" class="sidebar-empty" role="status">{{ t('sidebar.noMatchingHeadings') }}</p>
        <p v-else-if="!state.outline.length" class="sidebar-empty">{{ t('sidebar.noHeadings') }}</p>
        <div
          v-for="(index, row) in outlineRows"
          :id="'outline-heading-' + index"
          :role="searching ? 'option' : undefined"
          :aria-selected="searching ? row === candidate : undefined"
          :key="state.outline[index].slug + index"
          class="outline-row"
          :class="[
            `lvl-${state.outline[index].level}`,
            { active: isOutlineActive(index), 'search-hit': searching, 'search-candidate': searching && row === candidate }
          ]"
          :aria-current="isOutlineActive(index) ? 'location' : undefined"
          :style="{ paddingLeft: searching ? '10px' : outlineIndent(state.outline[index].level) }"
          :title="state.outline[index].text"
          @click="onOutlineClick(index)"
        >
          <!-- 有子标题才画折叠箭头；叶子节点留出等宽占位以保持对齐 -->
          <button
            v-if="!searching && outlineHasChildren[index]"
            class="outline-toggle"
            :title="collapsed.has(outlineKey(state.outline[index], index)) ? t('sidebar.expand') : t('sidebar.collapse')"
            @click.stop="toggleOutline(index)"
          >
            <span :class="{ collapsed: collapsed.has(outlineKey(state.outline[index], index)) }">▾</span>
          </button>
          <span v-else-if="!searching" class="outline-toggle placeholder" />
          <span v-if="searching" class="outline-hit-text">
            <span class="outline-text">{{ state.outline[index].text }}</span>
            <small v-if="headingIndex[index].context">{{ headingIndex[index].context }}</small>
          </span>
          <button v-else class="outline-heading-button outline-text" @click.stop="onOutlineClick(index)">{{ state.outline[index].text }}</button>
        </div>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.sidebar {
  display: flex;
  flex-direction: column;
  width: clamp(176px, 25vw, 250px);
  flex: none;
  border-right: 1px solid var(--ty-border);
  background: var(--ty-sidebar-bg);
  overflow: hidden;
}
.sidebar.collapsed {
  display: none;
}
.sidebar-tabs {
  display: flex;
  align-items: center;
  height: 34px;
  border-bottom: 1px solid var(--ty-border);
  flex: none;
}
.sidebar-tab {
  flex: 1;
  height: 100%;
  border: 0;
  background: transparent;
  color: var(--ty-muted);
  font-size: 12px;
  cursor: pointer;
}
.sidebar-tab.active {
  color: var(--ty-text);
  box-shadow: inset 0 -2px 0 var(--ty-accent);
}
.sidebar-hide {
  flex: none;
  width: 26px;
  height: 100%;
  border: 0;
  background: transparent;
  color: var(--ty-muted);
  cursor: pointer;
}
.sidebar-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.sidebar-actions {
  display: flex;
  gap: 6px;
  padding: 8px;
  flex: none;
}
.mini-btn {
  flex: 1;
  padding: 4px 6px;
  border: 1px solid var(--ty-border);
  border-radius: 4px;
  background: transparent;
  color: var(--ty-text);
  font-size: 12px;
  cursor: pointer;
}
.mini-btn:hover:not(:disabled) {
  background: var(--ty-hover);
}
.mini-btn:disabled {
  opacity: 0.5;
  cursor: default;
}
.sidebar-filter {
  margin: 0 8px 6px;
  padding: 4px 8px;
  border: 1px solid var(--ty-border);
  border-radius: 4px;
  background: var(--ty-bg);
  color: var(--ty-text);
  font-size: 12px;
  outline: none;
  flex: none;
}
.tree {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding-bottom: 12px;
}
.file-start { padding: 20px 12px; }
.file-caption { margin: 0; color: var(--ty-muted); font-size: 12px; }
.file-title {
  display: block;
  margin-top: 4px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--ty-text);
  font-size: 14px;
  font-weight: 600;
}
.file-start-actions { display: grid; gap: 5px; margin-top: 12px; }
.file-start-actions button {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 32px;
  padding: 4px 9px;
  border: 1px solid var(--ty-border);
  border-radius: 5px;
  background: var(--ty-bg);
  color: var(--ty-text);
  font: inherit;
  font-size: 12px;
  text-align: start;
  cursor: pointer;
}
.file-start-actions kbd { color: var(--ty-muted); font: inherit; font-size: 11px; }
@media (max-width: 840px) {
  .file-start-actions kbd { display: none; }
}
.file-start-actions button:hover { background: var(--ty-hover); }
.file-start-actions button:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: 1px; }
.workspace-name {
  padding: 6px 10px;
  font-size: 11px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.5px;
  color: var(--ty-muted);
}
.outline-row {
  display: flex;
  align-items: center;
  gap: 2px;
  height: 24px;
  line-height: 24px;
  padding-right: 8px;
  font-size: 13px;
  color: var(--ty-text);
  cursor: pointer;
  overflow: hidden;
}
/* 折叠箭头：有子标题时显示，叶子节点用占位保持对齐 */
.outline-toggle {
  flex: none;
  width: 16px;
  height: 16px;
  padding: 0;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: var(--ty-muted);
  font-size: 12px;
  line-height: 16px;
  text-align: center;
  cursor: pointer;
}
.outline-toggle:hover {
  background: var(--ty-hover);
  color: var(--ty-text);
}
.outline-toggle.placeholder {
  visibility: hidden;
  cursor: default;
}
.outline-toggle > span {
  display: inline-block;
  transition: transform 0.12s ease;
}
/* 折叠时箭头转向右 */
.outline-toggle > span.collapsed {
  transform: rotate(-90deg);
}
.outline-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* 大纲工具条 */
.outline-tools {
  display: flex;
  gap: 6px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--ty-border);
}
.heading-filter { margin: 8px 8px 4px; min-height: 28px; }
.sidebar-filter:focus-visible, .outline-heading-button:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: -2px; }
.outline-heading-button { flex: 1; padding: 0 2px; border: 0; background: transparent; color: inherit; font: inherit; text-align: left; cursor: pointer; }
.outline-row.search-hit { height: auto; min-height: 32px; padding-block: 4px; }
.outline-hit-text { display: grid; min-width: 0; line-height: 1.45; }
.outline-hit-text small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ty-muted); font-size: 11px; font-weight: 400; }
.sidebar-body:focus-within .search-candidate { outline: 1px solid var(--ty-accent); outline-offset: -2px; }
.outline-row.active { background: var(--ty-active); color: var(--ty-accent); font-weight: 600; }
.outline-row:hover {
  background: var(--ty-hover);
}
.sidebar-empty {
  padding: 16px 12px;
  font-size: 12px;
  color: var(--ty-muted);
}
</style>
