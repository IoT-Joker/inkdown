import * as fs from 'node:fs/promises'
import { join } from 'node:path'
import { createHash, randomUUID } from 'node:crypto'
import type { RecoveryChange, RecoveryDraft, RecoveryList } from '../shared/recoveryTypes'

const idPattern = /^(?:(legacy-[0-9a-f]{64})_)?([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/

function isDraft(value: unknown): value is RecoveryDraft {
  if (!value || typeof value !== 'object') return false
  const doc = value as Partial<RecoveryDraft>
  return (doc.filePath === null || typeof doc.filePath === 'string') &&
    typeof doc.title === 'string' && typeof doc.content === 'string' && typeof doc.savedContent === 'string'
}

function missing(error: unknown): boolean {
  return (error as NodeJS.ErrnoException)?.code === 'ENOENT'
}

async function replaceDraft(directory: string, id: string, draft: RecoveryDraft): Promise<void> {
  const temporary = join(directory, randomUUID() + '.tmp')
  const handle = await fs.open(temporary, 'wx', 0o600)
  try {
    try {
      await handle.writeFile(JSON.stringify(draft), 'utf8')
      await handle.sync()
    } finally {
      await handle.close()
    }
    await fs.rename(temporary, join(directory, id + '.json'))
  } finally {
    await fs.rm(temporary, { force: true })
  }
}

// Publish the entire legacy import with one rename. The committed directory also
// marks the import complete if Inkdown exits before localStorage is cleared.
async function importLegacy(directory: string, raw: string): Promise<void> {
  const committed = join(directory, 'legacy-' + createHash('sha256').update(raw).digest('hex'))
  try {
    if (!(await fs.lstat(committed)).isDirectory()) throw new Error('Invalid migration directory')
    return
  } catch (error) { if (!missing(error)) throw error }
  const entries: unknown = JSON.parse(raw)
  if (!Array.isArray(entries)) throw new Error('Invalid legacy snapshot')
  const staging = await fs.mkdtemp(join(directory, '.import-'))
  try {
    for (const entry of entries) {
      const id = randomUUID()
      if (isDraft(entry)) await replaceDraft(staging, id, entry)
      else {
        // Preserve unreadable entries verbatim as JSON values alongside valid
        // records. The reader reports them and never assigns their IDs to tabs.
        await fs.writeFile(join(staging, id + '.json'), JSON.stringify(entry), { mode: 0o600, flush: true })
      }
    }
    await fs.rename(staging, committed)
  } finally {
    await fs.rm(staging, { recursive: true, force: true })
  }
}

export async function listDrafts(directory: string, legacy: string | null): Promise<RecoveryList> {
  const result: RecoveryList = { records: [], unreadable: false, legacyImported: false }
  await fs.mkdir(directory, { recursive: true, mode: 0o700 })
  if (legacy !== null) {
    try {
      await importLegacy(directory, legacy)
      result.legacyImported = true
    } catch { result.unreadable = true }
  }
  const imports = (await fs.readdir(directory, { withFileTypes: true }))
    .filter(entry => entry.isDirectory() && /^legacy-[0-9a-f]{64}$/.test(entry.name))
  for (const prefix of ['', ...imports.map(entry => entry.name)]) {
    const folder = join(directory, prefix)
    let names: string[]
    try { names = await fs.readdir(folder) } catch (error) {
      result.unreadable = true
      continue
    }
    for (const name of names) {
      const id = name.slice(0, -5)
      if (!name.endsWith('.json') || !idPattern.test(id) || id.startsWith('legacy-')) continue
      try {
        const draft: unknown = JSON.parse(await fs.readFile(join(folder, name), 'utf8'))
        if (!isDraft(draft)) throw new Error('Invalid recovery record')
        result.records.push({ id: prefix ? prefix + '_' + id : id, draft })
      } catch { result.unreadable = true }
    }
  }
  return result
}

// Each ID identifies only a recovery file in this profile, never a source path.
export async function applyDrafts(directory: string, changes: RecoveryChange[]): Promise<string[]> {
  const failed: string[] = []
  await fs.mkdir(directory, { recursive: true, mode: 0o700 })
  for (const { id, draft } of changes) {
    try {
      const match = typeof id === 'string' && id.match(idPattern)
      if (!match) throw new Error('Invalid recovery ID')
      const folder = join(directory, match[1] ?? '')
      const name = match[2]
      if (draft === null) await fs.rm(join(folder, name + '.json'), { force: true })
      else if (isDraft(draft)) await replaceDraft(folder, name, draft)
      else throw new Error('Invalid recovery record')
    } catch { failed.push(id) }
  }
  return failed
}
