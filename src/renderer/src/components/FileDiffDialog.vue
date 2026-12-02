<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from '../composables/useI18n'
import { compareFileLines, diffLimits, type DiffBlock, type LineComparison } from '../editor/fileDiff'

const props = defineProps<{
  filePath: string
  currentText: string
  diskText: string
  stale?: boolean
  refreshing?: boolean
}>()
const emit = defineEmits<{ close: []; refresh: [] }>()
const { t, locale } = useI18n()
const dialog = ref<HTMLDialogElement>()
const viewport = ref<HTMLElement>()
let opener: HTMLElement | null = null

const result = shallowRef<LineComparison | null>(null)
const failed = ref(false)
const expanded = ref(new Set<number>())
const page = ref(0)
const pageSize = 120
const context = 3
const previewChars = 1024
const limits = computed(() => {
  const format = new Intl.NumberFormat(locale.value).format
  return {
    chars: format(diffLimits.chars), lines: format(diffLimits.lines),
    edits: format(diffLimits.edits), matches: format(diffLimits.matches)
  }
})

watch(() => [props.filePath, props.currentText, props.diskText] as const, async ([, current, disk], _, cleanup) => {
  const controller = new AbortController()
  cleanup(() => controller.abort())
  result.value = null
  failed.value = false
  expanded.value.clear()
  page.value = 0
  try {
    const snapshot = await compareFileLines(current, disk, controller.signal)
    if (!controller.signal.aborted) result.value = snapshot
  } catch {
    if (!controller.signal.aborted) failed.value = true
  }
}, { immediate: true })

interface Run {
  type: 'lines' | 'fold' | 'gap'
  block: DiffBlock
  id: number
  offset: number
  length: number
  hidden: number
}

// Keep ranges compact even when a fold contains tens of thousands of lines.
const runs = computed(() => {
  const snapshot = result.value
  const list: Run[] = []
  if (snapshot?.status !== 'changed') return list
  snapshot.blocks.forEach((block, id) => {
    function run(type: Run['type'], offset: number, length: number, hidden = 0): void {
      if (length) list.push({ type, block, id, offset, length, hidden })
    }
    const count = Math.max(block.currentCount, block.diskCount)
    if (block.kind === 'gap') {
      run('gap', 0, 1)
    } else if (block.kind !== 'equal') {
      run('lines', 0, count)
    } else {
      const before = id > 0 ? Math.min(context, count) : 0
      const after = id + 1 < snapshot.blocks.length ? Math.min(context, count - before) : 0
      const hidden = count - before - after
      run('lines', 0, before)
      if (hidden) {
        run('fold', before, 1, hidden)
        if (expanded.value.has(id)) run('lines', before, hidden)
      }
      run('lines', count - after, after)
    }
  })
  return list
})
const pages = computed(() => Math.max(1, Math.ceil(runs.value.reduce((n, run) => n + run.length, 0) / pageSize)))
const pageIndex = computed(() => Math.min(page.value, pages.value - 1))

function pageTo(index: number): void {
  page.value = index
  if (viewport.value) viewport.value.scrollTop = 0
}

function toggleFold(id: number): void {
  if (expanded.value.has(id)) expanded.value.delete(id)
  else expanded.value.add(id)
}

interface LineRow {
  type: 'lines'
  key: string
  kind: DiffBlock['kind']
  currentLine?: number
  diskLine?: number
  text: string
  clipped: boolean
  ending?: 'fileDiff.withNewline' | 'fileDiff.noNewline'
}
type Row = LineRow | { type: 'fold' | 'gap'; key: string; run: Run }

const rows = computed(() => {
  const snapshot = result.value
  const visible: Row[] = []
  if (snapshot?.status !== 'changed') return visible
  const endingChanged = !!snapshot.current.at(-1)?.endsWith('\n') !== !!snapshot.disk.at(-1)?.endsWith('\n')
  const start = pageIndex.value * pageSize
  let position = 0
  for (const run of runs.value) {
    if (position >= start + pageSize) break
    const first = Math.max(0, start - position)
    const end = Math.min(run.length, start + pageSize - position)
    for (let i = first; i < end; i++) {
      const offset = run.offset + i
      const key = [run.id, run.type, offset].join('-')
      if (run.type !== 'lines') {
        visible.push({ type: run.type, key, run })
        continue
      }
      const block = run.block
      const currentLine = block.currentCount ? block.currentStart + offset + 1 : undefined
      const diskLine = block.diskCount ? block.diskStart + offset + 1 : undefined
      const source = currentLine === undefined ? snapshot.disk : snapshot.current
      const line = currentLine ?? diskLine!
      const token = source[line - 1]
      const terminated = token.endsWith('\n')
      const length = token.length - Number(terminated)
      // Avoid splitting a surrogate pair at the preview boundary.
      let cut = Math.min(length, previewChars)
      if (cut < length && /[\uD800-\uDBFF]/.test(token[cut - 1])) cut--
      visible.push({
        type: 'lines', key, kind: block.kind, currentLine, diskLine, text: token.slice(0, cut),
        clipped: cut < length,
        ending: endingChanged && line === source.length && block.kind !== 'equal'
          ? (terminated ? 'fileDiff.withNewline' : 'fileDiff.noNewline') : undefined
      })
    }
    position += run.length
  }
  return visible
})

function lineRange(start: number, count: number): string {
  return count === 1 ? String(start + 1) : (start + 1) + '–' + (start + count)
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Tab') return
  const items = dialog.value?.querySelectorAll<HTMLElement>('button:enabled, [tabindex="0"]')
  if (!items?.length) return
  const edge = event.shiftKey ? items[0] : items[items.length - 1]
  if (document.activeElement === edge) {
    event.preventDefault()
    items[event.shiftKey ? items.length - 1 : 0].focus()
  }
}

onMounted(() => {
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  dialog.value?.showModal()
})
onBeforeUnmount(() => {
  dialog.value?.close()
  if (opener?.isConnected) opener.focus({ preventScroll: true })
})
</script>

<template>
  <dialog ref="dialog" class="file-diff-dialog" aria-modal="true" aria-labelledby="file-diff-title"
    aria-describedby="file-diff-path" @keydown.stop="onKeydown" @cancel.prevent="emit('close')">
    <header class="diff-head">
      <div>
        <h2 id="file-diff-title">{{ t('fileDiff.title') }}</h2>
        <p id="file-diff-path" :title="filePath">{{ filePath }}</p>
      </div>
      <button type="button" class="file-diff-close" autofocus @click="emit('close')">{{ t('fileDiff.close') }}</button>
    </header>
    <div class="diff-legend">
      <span class="removed"><b>−</b> {{ t('fileDiff.current') }}</span>
      <span class="added"><b>+</b> {{ t('fileDiff.disk') }}</span>
    </div>
    <div v-if="stale || refreshing" class="file-diff-stale">
      <span role="status">{{ t('fileDiff.stale') }}</span>
      <button type="button" class="file-diff-refresh" :disabled="refreshing" :aria-busy="!!refreshing"
        @click="emit('refresh')">{{ t('fileDiff.refresh') }}</button>
    </div>
    <p v-if="result?.status !== 'changed'" class="file-diff-status" role="status">
      {{ failed ? t('fileDiff.failed') : result?.status === 'identical' ? t('fileDiff.identical')
        : result?.status === 'tooLarge' ? t('fileDiff.tooLarge', limits) : t('fileDiff.comparing') }}
    </p>
    <template v-else>
      <div ref="viewport" class="file-diff-viewport" tabindex="0" role="region" :aria-label="t('fileDiff.title')">
        <table>
          <thead>
            <tr>
              <th scope="col">{{ t('fileDiff.currentLine') }}</th>
              <th scope="col">{{ t('fileDiff.diskLine') }}</th>
              <th scope="col">{{ t('fileDiff.content') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in rows" :key="row.key" class="file-diff-row" :data-kind="row.type === 'lines' ? row.kind : row.type">
              <template v-if="row.type === 'lines'">
                <td>{{ row.currentLine }}</td>
                <td>{{ row.diskLine }}</td>
                <td><span class="sign">{{ row.kind === 'remove' ? '−' : row.kind === 'add' ? '+' : ' ' }}</span><code>{{ row.text }}</code><span
                  v-if="row.clipped" class="line-note">{{ t('fileDiff.clipped', { chars: previewChars }) }}</span><span
                  v-if="row.ending" class="line-note">{{ t(row.ending) }}</span></td>
              </template>
              <td v-else-if="row.type === 'fold'" colspan="3" class="diff-control">
                <button type="button" class="file-diff-fold" :aria-expanded="expanded.has(row.run.id)"
                  @click="toggleFold(row.run.id)">{{ t(expanded.has(row.run.id) ? 'fileDiff.collapse' : 'fileDiff.expand', { n: row.run.hidden }) }}</button>
              </td>
              <td v-else colspan="3" class="diff-gap">
                {{ t('fileDiff.gap', {
                  ...limits,
                  current: lineRange(row.run.block.currentStart, row.run.block.currentCount),
                  disk: lineRange(row.run.block.diskStart, row.run.block.diskCount)
                }) }}
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <nav v-if="pages > 1" class="file-diff-pages" :aria-label="t('fileDiff.pagination')">
        <button type="button" class="file-diff-prev" :disabled="pageIndex === 0" @click="pageTo(pageIndex - 1)">{{ t('fileDiff.prev') }}</button>
        <span role="status">{{ t('fileDiff.page', { page: pageIndex + 1, total: pages }) }}</span>
        <button type="button" class="file-diff-next" :disabled="pageIndex + 1 === pages" @click="pageTo(pageIndex + 1)">{{ t('fileDiff.next') }}</button>
      </nav>
    </template>
  </dialog>
</template>

<style scoped>
.file-diff-dialog {
  --diff-red: #a32630;
  --diff-green: #17633a;
  width: min(900px, 92vw);
  max-height: 82vh;
  box-sizing: border-box;
  padding: 0;
  border: 1px solid var(--ty-border);
  border-radius: 10px;
  color: var(--ty-text);
  background: var(--ty-bg);
  box-shadow: 0 18px 60px #0005;
  font: inherit;
}
.file-diff-dialog[open] { display: flex; flex-direction: column; }
.file-diff-dialog::backdrop { background: rgb(0 0 0 / 42%); }
body.theme-dark .file-diff-dialog, body.theme-night .file-diff-dialog { --diff-red: #ffa4ab; --diff-green: #8cddaa; }
.diff-head, .diff-legend, .file-diff-stale, .file-diff-pages { display: flex; align-items: center; gap: 12px; flex: none; }
.diff-head { justify-content: space-between; padding: 16px 18px 8px; }
.diff-head div { min-width: 0; }
.diff-head h2 { font-size: 17px; margin: 0; }
.diff-head p { font-size: 12px; color: var(--ty-muted); margin: 4px 0 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.diff-legend { flex-wrap: wrap; gap: 4px 16px; padding: 4px 18px 12px; font-size: 13px; }
.removed, [data-kind="remove"] .sign { color: var(--diff-red); }
.added, [data-kind="add"] .sign { color: var(--diff-green); }
.file-diff-dialog button {
  font: inherit; font-size: 13px; color: var(--ty-text); background: var(--ty-sidebar-bg);
  border: 1px solid var(--ty-border); padding: 4px 10px; border-radius: 5px; cursor: pointer;
}
button:enabled:hover { background: var(--ty-hover); }
button:disabled { opacity: .55; cursor: default; }
:focus-visible { outline: 2px solid var(--ty-accent); outline-offset: -2px; }
.file-diff-stale, .file-diff-status, .file-diff-pages { padding: 10px 18px; border-top: 1px solid var(--ty-border); font-size: 13px; }
.file-diff-stale { background: var(--ty-sidebar-bg); justify-content: space-between; }
.file-diff-status { margin: 0; padding-block: 24px; }
.file-diff-pages { justify-content: flex-end; }
.file-diff-viewport { overflow: auto; min-height: 0; border-top: 1px solid var(--ty-border); user-select: text; }
table { width: 100%; border-collapse: separate; border-spacing: 0; font-size: 13px; }
th { position: sticky; top: 0; background: var(--ty-sidebar-bg); color: var(--ty-text); font-weight: 500; z-index: 1; }
td, th { text-align: left; padding: 3px 8px; line-height: 1.5; }
th:first-child, th:nth-child(2), td:not([colspan]):nth-child(-n+2) { width: 1%; white-space: nowrap; text-align: right; font-variant-numeric: tabular-nums; }
td:not([colspan]):nth-child(-n+2) { color: var(--ty-muted); user-select: none; }
[data-kind="remove"] { background: color-mix(in srgb, var(--diff-red) 11%, var(--ty-bg)); }
[data-kind="add"] { background: color-mix(in srgb, var(--diff-green) 11%, var(--ty-bg)); }
code, .sign { font-family: Consolas, ui-monospace, monospace; white-space: pre; tab-size: 4; }
.sign { display: inline-block; width: 1.5em; font-weight: 700; user-select: none; }
.line-note { display: inline-block; font-size: 11px; margin-inline: 8px; color: var(--ty-muted); }
td.diff-control, td.diff-gap { padding: 5px 12px; background: var(--ty-sidebar-bg); }
.diff-control .file-diff-fold { color: var(--ty-accent); border: 0; background: transparent; }
.diff-gap { font-style: italic; }
</style>

