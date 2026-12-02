/** Half-open, zero-based line ranges. A gap is deliberately unclassified. */
export interface DiffBlock {
  kind: 'equal' | 'remove' | 'add' | 'gap'
  currentStart: number
  diskStart: number
  currentCount: number
  diskCount: number
}

export type LineComparison =
  | { status: 'identical' | 'tooLarge' }
  | { status: 'changed'; current: string[]; disk: string[]; blocks: DiffBlock[] }

export const diffLimits = { chars: 4 * 1024 * 1024, lines: 100_000, edits: 256, matches: 1_000_000 } as const

interface DocumentLines {
  lines: string[]
  ids: number[]
}

type Slices<T> = Generator<void, T, void>

// Keep the normalized terminator in the token. Empty input has zero lines,
// and "a" and "a\n" compare as different physical lines.
function* tokenize(text: string, dictionary: Map<string, number>): Slices<DocumentLines | null> {
  const lines: string[] = []
  const ids: number[] = []
  const newline = /\r\n|[\n\r]/g
  let start = 0
  while (start < text.length) {
    if (lines.length === diffLimits.lines) return null
    const end = newline.exec(text)
    const line = end ? text.slice(start, end.index) + '\n' : text.slice(start)
    start = end ? newline.lastIndex : text.length
    let id = dictionary.get(line)
    if (id === undefined) {
      id = dictionary.size
      dictionary.set(line, id)
    }
    lines.push(line)
    ids.push(id)
    if (lines.length % 1024 === 0) yield
  }
  return { lines, ids }
}

interface Edit {
  kind: 'remove' | 'add'
  x: number
}

// At distance d, slot i represents diagonal 2*i-d. Each frontier stores
// the furthest current-line index reached along each diagonal after matches.
function fromDisk(previous: Int32Array, i: number): boolean {
  return i === 0 || (i < previous.length && previous[i - 1] < previous[i])
}

function* shortestEdits(a: number[], b: number[], start: number, n: number, m: number): Slices<Edit[] | null> {
  if (Math.abs(n - m) > diffLimits.edits) return null
  const trace: Int32Array[] = []
  let steps = 0
  for (let d = 0; d <= diffLimits.edits; d++) {
    const frontier = new Int32Array(d + 1)
    const previous = trace[d - 1]
    for (let i = 0; i <= d; i++) {
      const k = 2 * i - d
      let x = !previous ? 0 : fromDisk(previous, i) ? previous[i] : previous[i - 1] + 1
      let y = x - k
      while (x < n && y < m && a[start + x] === b[start + y]) {
        x++
        y++
        if (++steps >= diffLimits.matches) return null
        if (steps % 2048 === 0) yield
      }
      frontier[i] = x
      if (x !== n || y !== m) continue
      const edits: Edit[] = []
      let slot = i
      for (let depth = d; depth > 0; depth--) {
        const before = trace[depth - 1]
        const added = fromDisk(before, slot)
        if (!added) slot--
        edits.push({ kind: added ? 'add' : 'remove', x: start + before[slot] })
      }
      return edits.reverse()
    }
    trace.push(frontier)
    yield
  }
  return null
}

function* compare(currentText: string, diskText: string): Slices<LineComparison> {
  if (Math.max(currentText.length, diskText.length) > diffLimits.chars) return { status: 'tooLarge' }
  if (currentText === diskText) return { status: 'identical' }
  const dictionary = new Map<string, number>()
  const a = yield* tokenize(currentText, dictionary)
  if (!a) return { status: 'tooLarge' }
  const b = yield* tokenize(diskText, dictionary)
  if (!b) return { status: 'tooLarge' }

  const shared = Math.min(a.ids.length, b.ids.length)
  let head = 0
  while (head < shared && a.ids[head] === b.ids[head]) {
    if (++head % 2048 === 0) yield
  }
  if (head === a.ids.length && head === b.ids.length) return { status: 'identical' }
  let tail = 0
  while (tail < shared - head && a.ids[a.ids.length - 1 - tail] === b.ids[b.ids.length - 1 - tail]) {
    if (++tail % 2048 === 0) yield
  }

  const blocks: DiffBlock[] = []
  let currentStart = 0
  let diskStart = 0
  function append(kind: DiffBlock['kind'], currentCount: number, diskCount: number): void {
    if (!currentCount && !diskCount) return
    const last = blocks.at(-1)
    if (last?.kind === kind) {
      last.currentCount += currentCount
      last.diskCount += diskCount
    } else {
      blocks.push({ kind, currentStart, diskStart, currentCount, diskCount })
    }
    currentStart += currentCount
    diskStart += diskCount
  }

  append('equal', head, head)
  const n = a.ids.length - head - tail
  const m = b.ids.length - head - tail
  if (!n || !m) {
    append(n ? 'remove' : 'add', n, m)
  } else {
    const edits = yield* shortestEdits(a.ids, b.ids, head, n, m)
    if (!edits) {
      append('gap', n, m)
    } else {
      for (const edit of edits) {
        const matched = edit.x - currentStart
        append('equal', matched, matched)
        append(edit.kind, Number(edit.kind === 'remove'), Number(edit.kind === 'add'))
      }
      const matched = a.ids.length - tail - currentStart
      append('equal', matched, matched)
    }
  }
  append('equal', tail, tail)
  return { status: 'changed', current: a.lines, disk: b.lines, blocks }
}

/** Yield to input/paint between slices and abandon superseded snapshots. */
export async function compareFileLines(current: string, disk: string, signal?: AbortSignal): Promise<LineComparison> {
  const work = compare(current, disk)
  const pause = () => new Promise<void>(resolve => setTimeout(resolve, 0))
  if (current.length + disk.length > 32_768) await pause()
  signal?.throwIfAborted()
  let deadline = performance.now() + 6
  for (;;) {
    const step = work.next()
    if (step.done) return step.value
    if (performance.now() >= deadline) {
      await pause()
      signal?.throwIfAborted()
      deadline = performance.now() + 6
    }
  }
}

