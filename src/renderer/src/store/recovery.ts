import { ref } from 'vue'
import type { RecoveryChange, RecoveryDraft, RecoveryRecord } from '../../../shared/recoveryTypes'
import { createTab, isDirty, legacyRecoveryKey, state, type Tab } from './index'

export const recoveryReadError = ref(false)
export const recoveryWriteError = ref(false)

// Only claimed records may be replaced or deleted by this renderer. Unreadable
// records and records not yet restored never enter this map.
const owned = new Map<string, { id: string; durable: RecoveryDraft | null }>()
let writing: Promise<boolean> | undefined

function sameDraft(a: RecoveryDraft | null, b: RecoveryDraft): boolean {
  return !!a && a.content === b.content && a.savedContent === b.savedContent &&
    a.title === b.title && a.filePath === b.filePath
}

type Pending = RecoveryChange & { tabId: string }
function changes(discard: boolean, includePending: boolean): Pending[] {
  const updates: Pending[] = []
  const dirty = new Set<string>()
  if (!discard) {
    for (const tab of state.tabs) {
      if (!isDirty(tab)) continue
      dirty.add(tab.id)
      let record = owned.get(tab.id)
      if (!record) {
        record = { id: crypto.randomUUID(), durable: null }
        owned.set(tab.id, record)
      }
      if (includePending || !sameDraft(record.durable, tab)) {
        const { filePath, title, content, savedContent } = tab
        updates.push({ tabId: tab.id, id: record.id, draft: { filePath, title, content, savedContent } })
      }
    }
  }
  for (const [tabId, record] of owned) {
    if (!dirty.has(tabId)) updates.push({ tabId, id: record.id, draft: null })
  }
  return updates
}

function acknowledge(updates: Pending[], failures: string[]): boolean {
  const failed = new Set(failures)
  for (const change of updates) {
    const record = owned.get(change.tabId)
    if (failed.has(change.id) || record?.id !== change.id) continue
    if (change.draft) record.durable = change.draft
    else owned.delete(change.tabId)
  }
  recoveryWriteError.value = failed.size > 0
  return !recoveryWriteError.value
}

export async function persistRecovery(): Promise<boolean> {
  while (writing) await writing
  const updates = changes(false, false)
  if (!updates.length) {
    recoveryWriteError.value = false
    return true
  }
  const pending = window.inkdown.writeRecovery(updates)
    .then(failures => acknowledge(updates, failures))
    .catch(() => { recoveryWriteError.value = true; return false })
  writing = pending
  try { return await pending } finally { writing = undefined }
}

// Electron cannot await beforeunload. Only this final barrier uses synchronous
// IPC. Main orders it behind normal checkpoints, including in-flight writes.
export function finishRecovery(discard: boolean): void {
  const updates = changes(discard, !!writing)
  if (!updates.length) return
  const failed = window.inkdown.finishRecovery(updates)
  if (failed === null) recoveryWriteError.value = true
  else acknowledge(updates, failed)
}

export async function restoreRecovery(
  openPath: (path: string, options: { activate: boolean }) => Promise<void>,
  pathKey: (path: string) => string,
  recoveredTitle: (name: string) => string,
  reload: () => void
): Promise<number> {
  let raw: string | null = null
  try { raw = localStorage.getItem(legacyRecoveryKey) } catch { recoveryReadError.value = true }
  let records: RecoveryRecord[]
  try {
    const result = await window.inkdown.readRecovery(raw)
    records = result.records
    if (result.unreadable) recoveryReadError.value = true
    if (raw !== null && result.legacyImported) {
      try {
        if (localStorage.getItem(legacyRecoveryKey) === raw) localStorage.removeItem(legacyRecoveryKey)
      } catch { recoveryReadError.value = true }
    }
  } catch {
    recoveryReadError.value = true
    return 0
  }

  let recovered = 0
  for (const { id, draft } of records) {
    let tab: Tab | undefined
    if (draft.filePath) {
      const key = pathKey(draft.filePath)
      const find = () => state.tabs.find(t => t.filePath && pathKey(t.filePath) === key)
      tab = find()
      if (!tab) {
        try { await openPath(draft.filePath, { activate: false }) } catch { /* Keep inaccessible drafts detached. */ }
        tab = find()
      }
    }
    if (tab && !owned.has(tab.id) && tab.content === draft.content) {
      // The file may have been saved just before the crash.
      owned.set(tab.id, { id, durable: draft })
      continue
    }
    if (tab && !owned.has(tab.id) && !isDirty(tab) &&
        tab.content.replace(/\r\n/g, '\n') === draft.savedContent.replace(/\r\n/g, '\n')) {
      tab.content = draft.content
      const alreadyActive = state.activeId === tab.id
      state.activeId = tab.id
      if (alreadyActive) reload()
    } else {
      tab = createTab({
        title: draft.filePath ? recoveredTitle(draft.title) : draft.title,
        content: draft.content,
        savedContent: draft.savedContent
      })
    }
    owned.set(tab.id, { id, durable: draft })
    recovered++
  }
  return recovered
}
