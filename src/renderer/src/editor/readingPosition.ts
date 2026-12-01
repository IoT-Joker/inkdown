/** Layout-independent fractions. A missing heading falls back to whole-document progress. */
export interface ReadingBookmark {
  heading: string | null
  fraction: number
  progress: number
}

const storageKey = 'inkdown-reading-positions-v1'
const capacity = 100

function valid(value: unknown): value is ReadingBookmark {
  if (!value || typeof value !== 'object') return false
  const mark = value as Partial<ReadingBookmark>
  const fraction = (n: unknown) => typeof n === 'number' && n >= 0 && n <= 1
  return (mark.heading === null || typeof mark.heading === 'string') &&
    fraction(mark.fraction) && fraction(mark.progress)
}

/** Callers supply normalized file paths. Entries are oldest first and contain no document body. */
export class ReadingPlaces {
  private entries = new Map<string, ReadingBookmark>()
  private loaded = false

  constructor(private storage: () => Pick<Storage, 'getItem' | 'setItem'>) {}

  get(path: string): ReadingBookmark | null {
    if (!this.loaded) {
      this.loaded = true
      try {
        const entries: unknown = JSON.parse(this.storage().getItem(storageKey) ?? '[]')
        if (Array.isArray(entries)) {
          for (const pair of entries.slice(-capacity)) {
            if (Array.isArray(pair) && typeof pair[0] === 'string' && valid(pair[1])) this.entries.set(pair[0], pair[1])
          }
        }
      } catch { /* Optional reading navigation also works in memory. */ }
    }
    return this.entries.get(path) ?? null
  }

  save(path: string, mark: ReadingBookmark | null): void {
    const previous = this.get(path)
    if (!path || (previous?.heading === mark?.heading && previous?.fraction === mark?.fraction && previous?.progress === mark?.progress)) return
    this.entries.delete(path)
    if (mark) this.entries.set(path, mark)
    if (this.entries.size > capacity) this.entries.delete(this.entries.keys().next().value!)
    try { this.storage().setItem(storageKey, JSON.stringify([...this.entries])) } catch { /* Retain positions for this run. */ }
  }
}
