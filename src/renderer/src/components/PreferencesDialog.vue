<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref } from 'vue'
import { settings, state, persistSettings, persistView } from '../store'
import { useI18n } from '../composables/useI18n'
import type { MarkdownShellNewStatus } from '../../../shared/shellIntegration'

const { t, locale, localeOptions, setAppLocale } = useI18n()
const draft = reactive({ ...settings })
const originalTheme = state.theme
const draftLocale = ref(locale.value)
const dialog = ref<HTMLDialogElement>()
const panel = ref<HTMLElement>()
const groups = ['appearance', 'file', 'editing', 'markdown', 'view', 'update'] as const
type Group = typeof groups[number]
const activeGroup = ref<Group>('appearance')
const windowIsWindows = window.inkdown.isWindows
const shellNew = ref<MarkdownShellNewStatus>()
const shellNewBusy = ref(false)
let shellNewRequested = false
const shellNewError = ref(false)
const shellNewDetail = computed(() => {
  if (shellNewBusy.value) return t('pref.shellNew.working')
  if (shellNewError.value) return t('pref.shellNew.error')
  return t(`pref.shellNew.${shellNew.value ?? 'disabled'}`)
})

async function refreshShellNew(enable?: boolean): Promise<void> {
  shellNewBusy.value = true
  shellNewError.value = false
  try {
    shellNew.value = await window.inkdown.markdownShellNew(enable)
  } catch {
    shellNewError.value = true
  } finally {
    shellNewBusy.value = false
  }
}

function selectGroup(group: Group): void {
  if (activeGroup.value === group) return
  activeGroup.value = group
  if (panel.value) panel.value.scrollTop = 0
  if (group === 'file' && windowIsWindows && !shellNewRequested) {
    shellNewRequested = true
    void refreshShellNew()
  }
}

function navigateGroups(event: KeyboardEvent): void {
  if (event.altKey || event.ctrlKey || event.metaKey) return
  const index = groups.indexOf(activeGroup.value)
  const next = (index + 1) % groups.length
  const previous = (index + groups.length - 1) % groups.length
  const target = { ArrowUp: previous, ArrowDown: next, Home: 0, End: groups.length - 1 }[event.key]
  if (target == null) return
  event.preventDefault()
  selectGroup(groups[target])
  dialog.value?.querySelector<HTMLElement>('#pref-tab-' + groups[target])?.focus()
}

function toggleShellNew(): void {
  if (shellNewBusy.value) return
  if (shellNewError.value) void refreshShellNew()
  else if (shellNew.value === 'enabled' || shellNew.value === 'disabled') {
    void refreshShellNew(shellNew.value === 'disabled')
  }
}

const themeOptions = computed(() => [
  { value: 'light' as const, label: t('theme.light') },
  { value: 'dark' as const, label: t('theme.dark') },
  { value: 'github' as const, label: t('theme.github') },
  { value: 'newsprint' as const, label: t('theme.newsprint') },
  { value: 'night' as const, label: t('theme.night') }
])

function close(): void {
  dialog.value?.close()
  state.preferencesVisible = false
}

function save(): void {
  for (const [key, max] of [['tabSize', 8], ['listIndentation', 4]] as const) {
    if (!Number.isInteger(draft[key]) || draft[key] < 1 || draft[key] > max) {
      selectGroup('editing')
      nextTick(() => panel.value?.querySelector<HTMLInputElement>('#pref-' + key)?.reportValidity())
      return
    }
  }
  const changed = (Object.keys(draft) as Array<keyof typeof settings>)
    .filter(key => draft[key] !== settings[key])
  if (changed.length) {
    Object.assign(settings, draft)
    persistSettings()
    window.dispatchEvent(new CustomEvent('inkdown:settings-changed', { detail: changed }))
  }
  if (state.theme !== originalTheme) persistView()
  if (draftLocale.value !== locale.value) void setAppLocale(draftLocale.value)
  close()
}

function cancel(): void {
  state.theme = originalTheme
  close()
}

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
      return t('update.readyShort', { version: status.version })
    case 'up-to-date':
      return t('update.upToDateShort')
    case 'error':
      return t('update.failedShort')
    case 'dev':
      return t('update.devModeShort')
    default:
      return t('update.idle')
  }
})

const updateBusy = computed(
  () => state.updateStatus.phase === 'checking' || state.updateStatus.phase === 'downloading'
)

const updateDetail = computed(() => {
  const status = state.updateStatus
  if (status.message) return status.message
  if (status.phase === 'up-to-date' && status.current) {
    return t('update.upToDateDetail', { current: status.current })
  }
  if (status.phase === 'available') {
    return t('update.availableDetail', {
      current: status.current,
      version: status.version
    })
  }
  return ''
})

const updateAction = computed(() => {
  switch (state.updateStatus.phase) {
    case 'available': return t('update.download')
    case 'ready': return t('update.restart')
    case 'error': return t('update.retry')
    case 'checking':
    case 'downloading': return updateLabel.value
    default: return t('menu.help.update')
  }
})

const requestingUpdate = ref(false)
async function runUpdateAction(): Promise<void> {
  if (requestingUpdate.value || updateBusy.value) return
  const phase = state.updateStatus.phase
  requestingUpdate.value = true
  try {
    if (phase === 'ready') {
      await window.inkdown.restartToUpdate()
    } else {
      const status = phase === 'available'
        ? await window.inkdown.downloadUpdate()
        : await window.inkdown.checkForUpdates()
      state.updateStatus = status as typeof state.updateStatus
    }
  } catch {
    state.updateStatus = { ...state.updateStatus, phase: 'error', message: t('update.failedShort') }
  } finally {
    requestingUpdate.value = false
  }
}

// App.vue already subscribes to the live update status.
onMounted(() => dialog.value?.showModal())
</script>

<template>
  <dialog ref="dialog" class="dialog" aria-labelledby="pref-title" @cancel.prevent="cancel"
    @keydown.stop @click.self="cancel">
    <div class="dialog-layout">
      <header class="dialog-head">
        <h2 id="pref-title">{{ t('pref.title') }}</h2>
        <button class="dismiss" :aria-label="t('pref.cancel')" @click="cancel">×</button>
      </header>
      <div class="categories" role="tablist" aria-orientation="vertical"
        aria-labelledby="pref-title" @keydown="navigateGroups">
        <button v-for="group in groups" :id="'pref-tab-' + group" :key="group"
          role="tab" :aria-selected="activeGroup === group" aria-controls="pref-panel"
          :autofocus="activeGroup === group" :tabindex="activeGroup === group ? 0 : -1"
          @click="selectGroup(group)">
          {{ t('pref.' + group) }}
        </button>
      </div>
      <div id="pref-panel" ref="panel" class="dialog-body" role="tabpanel"
        :aria-labelledby="'pref-tab-' + activeGroup">
        <section v-if="activeGroup === 'appearance'" class="group">
          <div class="row">
            <label for="pref-language">{{ t('pref.language') }}</label>
            <select id="pref-language" v-model="draftLocale" class="sel">
              <option v-for="opt in localeOptions" :key="opt.value" :value="opt.value">
                {{ opt.label }}
              </option>
            </select>
          </div>
          <div class="theme-row">
            <div id="theme-label">{{ t('pref.theme') }}</div>
            <div class="theme-list" role="group" aria-labelledby="theme-label">
              <button
                v-for="opt in themeOptions"
                :key="opt.value"
                class="theme-chip"
                :aria-pressed="state.theme === opt.value"
                @click="state.theme = opt.value"
              >
                <span class="theme-swatch" :class="'theme-' + opt.value" aria-hidden="true">Aa</span>
                {{ opt.label }}
              </button>
            </div>
          </div>
          <div class="row">
            <label for="pref-fontSize">{{ t('pref.fontSize') }}</label>
            <input id="pref-fontSize" v-model.number="draft.fontSize" type="range" min="12" max="28" step="1" />
            <span class="value">{{ draft.fontSize }} px</span>
          </div>
          <div class="row">
            <label for="pref-lineHeight">{{ t('pref.lineHeight') }}</label>
            <input id="pref-lineHeight" v-model.number="draft.lineHeight" type="range" min="1.2" max="2.4" step="0.1" />
            <span class="value">{{ draft.lineHeight.toFixed(1) }}</span>
          </div>
          <div class="row">
            <label for="pref-codeFontSize">{{ t('pref.codeFontSize') }}</label>
            <input id="pref-codeFontSize" v-model.number="draft.codeFontSize" type="range" min="10" max="22" step="1" />
            <span class="value">{{ draft.codeFontSize }} px</span>
          </div>
          <div class="row">
            <label for="pref-wrapCode">{{ t('pref.wrapCode') }}</label>
            <input id="pref-wrapCode" v-model="draft.wrapCodeBlocks" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-orbEnabled">{{ t('pref.orbEnabled') }}</label>
            <input id="pref-orbEnabled" v-model="draft.orbEnabled" type="checkbox" />
          </div>
          <div v-if="draft.orbEnabled" class="row">
            <label for="pref-orbOpacity">{{ t('pref.orbOpacity') }}</label>
            <input id="pref-orbOpacity" v-model.number="draft.orbMenuOpacity" type="range" min="0.75" max="1" step="0.01" />
            <span class="value">{{ Math.round(draft.orbMenuOpacity * 100) }}%</span>
          </div>
          <div v-if="draft.orbEnabled" class="row">
            <label for="pref-orbFontSize">{{ t('pref.orbFontSize') }}</label>
            <input id="pref-orbFontSize" v-model.number="draft.orbFontSize" type="range" min="11" max="14" step="0.5" />
            <span class="value">{{ draft.orbFontSize }} px</span>
          </div>
          <div v-if="draft.orbEnabled" class="row">
            <label for="pref-orbAnimations">{{ t('pref.orbAnimations') }}</label>
            <input id="pref-orbAnimations" v-model="draft.orbAnimations" type="checkbox" />
          </div>
        </section>

        <section v-if="activeGroup === 'file'" class="group">
          <div v-if="windowIsWindows" class="shell-new-row">
            <div class="shell-new-copy">
              <label id="shell-new-title">{{ t('pref.shellNew.title') }}</label>
              <span id="shell-new-detail" role="status">{{ shellNewDetail }}</span>
            </div>
            <button
              v-if="shellNewError || !shellNew || shellNew === 'enabled' || shellNew === 'disabled'"
              class="ty-btn shell-new-action"
              type="button"
              aria-labelledby="shell-new-title shell-new-action"
              aria-describedby="shell-new-detail"
              :disabled="shellNewBusy"
              @click="toggleShellNew"
            >
              <span id="shell-new-action">{{ t(shellNewError ? 'update.retry' : shellNew === 'enabled' ? 'pref.shellNew.remove' : 'pref.shellNew.add') }}</span>
            </button>
          </div>
          <div class="row">
            <label for="pref-autoSave">{{ t('pref.autoSave') }}</label>
            <input id="pref-autoSave" v-model="draft.autoSave" type="checkbox" />
            <span class="hint">{{ t('pref.autoSaveHint') }}</span>
          </div>
          <div class="row">
            <label for="pref-autoSaveDelay">{{ t('pref.autoSaveDelay') }}</label>
            <input id="pref-autoSaveDelay" :disabled="!draft.autoSave" v-model.number="draft.autoSaveDelay" type="range" min="500" max="5000" step="100" />
            <span class="value">{{ draft.autoSaveDelay }} ms</span>
          </div>
          <div class="row">
            <label for="pref-openInReadingMode">{{ t('pref.openInReadingMode') }}</label>
            <input id="pref-openInReadingMode" v-model="draft.openInReadingMode" type="checkbox" />
            <span class="hint">{{ t('pref.openInReadingModeHint') }}</span>
          </div>
        </section>

        <section v-if="activeGroup === 'editing'" class="group">
          <div class="row">
            <label for="pref-autoPairBracket">{{ t('pref.autoPairBracket') }}</label>
            <input id="pref-autoPairBracket" v-model="draft.autoPairBracket" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-autoPairMarkdown">{{ t('pref.autoPairMarkdown') }}</label>
            <input id="pref-autoPairMarkdown" v-model="draft.autoPairMarkdownSyntax" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-autoPairQuote">{{ t('pref.autoPairQuote') }}</label>
            <input id="pref-autoPairQuote" v-model="draft.autoPairQuote" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-tabSize">{{ t('pref.tabSize') }}</label>
            <input id="pref-tabSize" v-model.number="draft.tabSize" type="number" required min="1" max="8" class="num" />
          </div>
          <div class="row">
            <label for="pref-listIndentation">{{ t('pref.listIndentation') }}</label>
            <input id="pref-listIndentation" v-model.number="draft.listIndentation" type="number" required min="1" max="4" class="num" />
          </div>
          <div class="row">
            <label for="pref-bulletMarker">{{ t('pref.bulletMarker') }}</label>
            <select id="pref-bulletMarker" v-model="draft.bulletListMarker" class="sel">
              <option value="-">{{ t('pref.bulletDash') }}</option>
              <option value="*">{{ t('pref.bulletStar') }}</option>
              <option value="+">{{ t('pref.bulletPlus') }}</option>
            </select>
          </div>
          <div class="row">
            <label for="pref-looseListItem">{{ t('pref.looseListItem') }}</label>
            <input id="pref-looseListItem" v-model="draft.preferLooseListItem" type="checkbox" />
          </div>
        </section>

        <section v-if="activeGroup === 'markdown'" class="group">
          <div class="row">
            <label for="pref-frontMatter">{{ t('pref.frontMatter') }}</label>
            <input id="pref-frontMatter" v-model="draft.frontMatter" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-superSubScript">{{ t('pref.superSubScript') }}</label>
            <input id="pref-superSubScript" v-model="draft.superSubScript" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-footnote">{{ t('pref.footnote') }}</label>
            <input id="pref-footnote" v-model="draft.footnote" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-texMathDollars">{{ t('pref.texMathDollars') }}</label>
            <input id="pref-texMathDollars" v-model="draft.texMathDollars" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-texMathGfm">{{ t('pref.texMathGfm') }}</label>
            <input id="pref-texMathGfm" v-model="draft.texMathGfm" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-codeLineNumbers">{{ t('pref.codeLineNumbers') }}</label>
            <input id="pref-codeLineNumbers" v-model="draft.codeBlockLineNumbers" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-githubAlerts">{{ t('pref.githubAlerts') }}</label>
            <input id="pref-githubAlerts" v-model="draft.githubAlerts" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-multilineBlockquote">{{ t('pref.multilineBlockquote') }}</label>
            <input id="pref-multilineBlockquote" v-model="draft.multilineBlockquote" type="checkbox" />
          </div>
        </section>

        <section v-if="activeGroup === 'update'" class="group">
          <div class="row">
            <label for="pref-autoCheckUpdate">{{ t('pref.autoCheckUpdate') }}</label>
            <input id="pref-autoCheckUpdate" v-model="draft.autoCheckUpdate" type="checkbox" />
          </div>
          <div class="row">
            <span class="hint">{{ t('pref.autoCheckUpdateHint') }}</span>
          </div>
          <div class="update-row">
            <div class="update-copy" role="status">
              <span class="update-title">{{ updateLabel }}</span>
              <span v-if="updateDetail" class="update-detail">{{ updateDetail }}</span>
              <span v-if="state.updateStatus.phase === 'downloading'" class="update-progress">
                <span :style="{ width: `${state.updateStatus.percent}%` }" />
              </span>
            </div>
            <button
              class="update-action"
              :class="{ ready: state.updateStatus.phase === 'ready' }"
              :disabled="requestingUpdate || updateBusy || state.updateStatus.phase === 'dev'"
              :title="updateAction"
              @click="runUpdateAction"
            >
              <span v-if="state.updateStatus.phase === 'checking'" class="update-spinner" />
              <svg v-else-if="state.updateStatus.phase === 'up-to-date'" viewBox="0 0 16 16" aria-hidden="true">
                <path d="m3 8.4 3.1 3.1L13 4.8" />
              </svg>
              <svg v-else-if="state.updateStatus.phase === 'ready' || state.updateStatus.phase === 'available'" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13h10" />
              </svg>
              <svg v-else-if="state.updateStatus.phase === 'error'" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M12.8 8a4.8 4.8 0 1 1-1.4-3.4M12.8 2v4h-4" />
              </svg>
              <svg v-else viewBox="0 0 16 16" aria-hidden="true">
                <path d="M12.8 8a4.8 4.8 0 1 1-1.4-3.4M12.8 2v4h-4" />
              </svg>
              <span class="update-action-text">{{ updateAction }}</span>
            </button>
          </div>
        </section>

        <section v-if="activeGroup === 'view'" class="group">
          <div class="row">
            <label for="pref-spellcheck">{{ t('pref.spellcheck') }}</label>
            <input id="pref-spellcheck" v-model="draft.spellcheckEnabled" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-hideQuickInsert">{{ t('pref.hideQuickInsert') }}</label>
            <input id="pref-hideQuickInsert" v-model="draft.hideQuickInsertHint" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-hideLinkPopup">{{ t('pref.hideLinkPopup') }}</label>
            <input id="pref-hideLinkPopup" v-model="draft.hideLinkPopup" type="checkbox" />
          </div>
          <div class="row">
            <label for="pref-disableHtml">{{ t('pref.disableHtml') }}</label>
            <input id="pref-disableHtml" v-model="draft.disableHtml" type="checkbox" />
          </div>
        </section>
      </div>

      <footer class="dialog-foot">
        <button class="ty-btn" @click="cancel">{{ t('pref.cancel') }}</button>
        <button class="ty-btn primary" @click="save">{{ t('pref.save') }}</button>
      </footer>
    </div>
  </dialog>
</template>

<style scoped>
.dialog {
  --secondary: color-mix(in srgb, var(--ty-muted) 70%, var(--ty-text));
  padding: 0;
  margin: auto;
  width: min(708px, 96vw);
  color: var(--ty-text);
  background: var(--ty-bg);
  border: 1px solid var(--ty-border);
  border-radius: 12px;
  box-shadow: 0 14px 48px rgb(0 0 0 / 20%);
  font: inherit;
  font-size: 13px;
  overflow: hidden;
}
.dialog::backdrop { background: rgb(12 19 30 / 32%); }
.dialog-layout {
  display: grid;
  grid-template-columns: clamp(112px, 21vw, 148px) minmax(0, 1fr);
  grid-template-rows: 50px minmax(0, 1fr) auto;
  height: min(590px, 92vh);
}
button, input, select { font: inherit; }
:is(button, input, select):focus-visible { outline: 2px solid var(--ty-accent); outline-offset: 2px; }
.dialog-head, .dialog-foot {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
}
.dialog-head {
  justify-content: space-between;
  padding: 0 12px 0 20px;
  border-bottom: 1px solid var(--ty-border);
}
.dialog-head h2 { margin: 0; font-size: 15px; font-weight: 600; }
.dismiss, .categories button {
  border: 0;
  background: transparent;
  color: inherit;
  border-radius: 6px;
  cursor: pointer;
}
.dismiss { width: 30px; height: 30px; font-size: 20px; color: var(--secondary); }
.categories {
  padding: 14px 10px;
  overflow: auto;
  background: var(--ty-sidebar-bg);
  border-inline-end: 1px solid var(--ty-border);
}
.categories button {
  display: block;
  width: 100%;
  text-align: start;
  padding: 9px 12px;
  margin-bottom: 4px;
  overflow-wrap: anywhere;
}
.categories button:hover, .dismiss:hover { background: var(--ty-hover); }
.categories button[aria-selected="true"] {
  background: var(--ty-active);
  color: color-mix(in srgb, var(--ty-accent) 84%, var(--ty-text));
  font-weight: 600;
}
.dialog-body {
  padding: 12px 22px 16px;
  overflow: auto;
  overscroll-behavior: contain;
}
.row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 40px;
  padding: 5px 0;
  box-sizing: border-box;
}
.row > label { margin-inline-end: auto; cursor: pointer; overflow-wrap: anywhere; }
.row:has(.hint) { flex-wrap: wrap; row-gap: 2px; }
.row .hint { flex-basis: 100%; }
.row:has(input[type='range']) > label { flex: 1; min-width: 35%; }
input[type='range'], input[type='checkbox'] {
  accent-color: var(--ty-accent);
  margin: 0;
  cursor: pointer;
}
input[type='range'] { flex: 1; min-width: 60px; }
input[type='checkbox'] { width: 16px; height: 16px; }
input:disabled { cursor: default; }
.num, .sel {
  padding: 4px 8px;
  border: 1px solid var(--ty-border);
  border-radius: 5px;
  background: var(--ty-bg);
  color: var(--ty-text);
  min-height: 30px;
  box-sizing: border-box;
}
.num { width: 70px; }
.value {
  width: 55px;
  text-align: end;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.hint { color: var(--secondary); font-size: 12px; line-height: 1.55; }
.shell-new-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 10px;
  padding: 10px 11px;
  border: 1px solid var(--ty-border);
  border-radius: 7px;
  background: var(--ty-sidebar-bg);
}
.shell-new-copy { display: grid; gap: 4px; min-width: 0; }
.shell-new-copy label { color: var(--ty-text); font-size: 13px; font-weight: 600; }
.shell-new-copy [role='status'] { color: var(--secondary); font-size: 12px; line-height: 1.4; }
.shell-new-action { min-height: 30px; flex: none; }
.shell-new-action:disabled { opacity: 0.6; cursor: wait; }

.update-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
  padding: 10px 11px;
  border: 1px solid var(--ty-border);
  border-radius: 7px;
  background: var(--ty-sidebar-bg);
}
.update-copy {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 3px;
}
.update-title {
  color: var(--ty-text);
  font-size: 12px;
  font-weight: 600;
}
.update-detail {
  overflow: hidden;
  color: var(--ty-muted);
  font-size: 11px;
  line-height: 1.45;
  text-overflow: ellipsis;
}
.update-progress {
  display: block;
  height: 3px;
  margin-top: 3px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--ty-border);
}
.update-progress > span {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--ty-accent);
  transition: width 0.2s ease;
}
.update-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  flex: none;
  min-width: 34px;
  height: 30px;
  padding: 0 8px;
  border: 1px solid var(--ty-border);
  border-radius: 6px;
  background: var(--ty-bg);
  color: var(--ty-text);
  cursor: pointer;
}
.update-action:hover:not(:disabled) {
  border-color: var(--ty-accent);
  color: var(--ty-accent);
  background: var(--ty-active);
}
.update-action:disabled {
  cursor: default;
  opacity: 0.62;
}
.update-action svg {
  width: 15px;
  height: 15px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.update-action-text {
  font-size: 12px;
}
.update-spinner {
  width: 14px;
  height: 14px;
  box-sizing: border-box;
  border: 1.5px solid var(--ty-border);
  border-top-color: var(--ty-accent);
  border-radius: 50%;
  animation: update-spin 0.8s linear infinite;
}
@keyframes update-spin {
  to { transform: rotate(360deg); }
}
.theme-row {
  margin: 10px 0 6px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--ty-border);
}
.theme-list {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(72px, 1fr));
  gap: 8px;
  margin-top: 8px;
}
.theme-chip {
  padding: 3px 3px 5px;
  border: 1px solid var(--ty-border);
  border-radius: 7px;
  background: transparent;
  color: var(--ty-text);
  font-size: 12px;
  cursor: pointer;
}
.theme-swatch {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  margin-bottom: 3px;
  height: 36px;
  font: 600 17px Georgia, serif;
  color: var(--ty-text);
  background: var(--ty-bg);
  border-radius: 4px;
  border: 1px solid var(--ty-border);
}
.theme-swatch::after {
  content: '';
  width: 14px;
  height: 2px;
  background: var(--ty-accent);
  box-shadow: 0 4px var(--ty-muted), 0 -4px var(--ty-muted);
}
.theme-chip:hover { border-color: var(--ty-accent); }
.theme-chip[aria-pressed="true"] {
  border-color: var(--ty-accent);
  box-shadow: inset 0 0 0 1px var(--ty-accent);
  background: var(--ty-active);
}
.dialog-foot {
  justify-content: flex-end;
  gap: 10px;
  padding: 12px 20px;
  border-top: 1px solid var(--ty-border);
}
.dialog-foot .ty-btn { min-height: 32px; min-width: 76px; border-radius: 6px; }
.primary, .update-action.ready {
  border-color: var(--ty-accent);
  background: var(--ty-accent);
  color: var(--ty-bg);
}
.primary:hover { background: color-mix(in srgb, var(--ty-accent) 88%, var(--ty-text)); }
@media (max-width: 620px) {
  .dialog-body { padding-inline: 14px; }
  .theme-list { gap: 5px; }
  .categories { padding-inline: 6px; }
  .categories button { padding-inline: 8px; }
  .shell-new-row, .update-row { flex-wrap: wrap; }
}
</style>
