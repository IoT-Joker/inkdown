const assert = require('node:assert/strict')
const { test } = require('node:test')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')

function load(name, directory = path.join(__dirname, '../src/renderer/src/editor')) {
  const file = path.resolve(directory, name + '.ts')
  const js = ts.transpileModule(fs.readFileSync(file, 'utf8'), {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS }
  }).outputText
  const exports = {}
  vm.runInNewContext(js, {
    exports,
    require(id) {
      if (!id.startsWith('.')) throw new Error('Unexpected dependency: ' + id)
      return load(id, path.dirname(file))
    }
  }, { filename: file })
  return exports
}
const { ReadingDocument, ReadingHistory } = load('reading')
const { ReadingPlaces } = load('readingPosition')

// Use the reader's actual cached geometry and navigation methods. Changing the
// scroll coordinates must never cause a DOM measurement until invalidation.
function reader(headings, limit, step = 0) {
  const object = Object.create(ReadingDocument.prototype)
  const scroller = { scrollTop: 0, scrollLeft: 0, getBoundingClientRect: assert.fail }
  const back = []
  Object.assign(object, {
    scroller, dirty: false, maxTop: limit, columnOrigin: 44, history: new ReadingHistory(back),
    chapterIds: headings.map(h => h[0]),
    headings: headings.map(([,offset]) => ({ x: 44 + step * offset, y: step ? 30 : 30 + offset })),
    options: { active: () => true, pages: () => step ? { step, last: limit + 1 } : null },
    queue() {}
  })
  return { object, scroller, back }
}

test('resume follows a moved duplicate heading across layouts and records a reversible jump', () => {
  const a = reader([['intro',0],['repeat',500],['repeat-1',1000],['end',2000]],2400)
  a.scroller.scrollTop = 1250
  const mark = a.object.captureBookmark()
  assert.equal(mark.heading, 'repeat-1')
  assert.equal(mark.fraction, 0.25)
  const b = reader([['new',0],['intro',2],['repeat',5],['repeat-1',8],['end',16]],20,480)
  b.scroller.scrollLeft = 2 * 480
  assert.equal(b.object.resumeBookmark(mark), true)
  assert.equal(b.scroller.scrollLeft, 10 * 480)
  assert.equal(b.object.back(), true)
  assert.equal(b.scroller.scrollLeft, 2 * 480)
})

test('horizontal page capture maps back to a single page; deleted headings fall back to document progress', () => {
  const a = reader([['intro',0],['target',4],['end',8]],12,600)
  a.scroller.scrollLeft = 6 * 600
  const mark = a.object.captureBookmark()
  assert.equal(mark.heading, 'target')
  const b = reader([['intro',0],['target',600],['end',1600]],2400)
  b.object.resumeBookmark(mark)
  assert.equal(b.scroller.scrollTop, 1100)
  const c = reader([['intro',0],['end',2200]],3000)
  c.object.resumeBookmark(mark)
  assert.equal(c.scroller.scrollTop, 1500)
})

test('uses document progress before the first heading and with a heading-free document', () => {
  for (const headings of [[], [['late',700]]]) {
    const a = reader(headings,1200)
    assert.equal(a.object.captureBookmark(), null)
    a.scroller.scrollTop = 300
    const mark = a.object.captureBookmark()
    assert.equal(mark.heading, null)
    const b = reader(headings,2400)
    b.object.resumeBookmark(mark)
    assert.equal(b.scroller.scrollTop,600)
  }
})

test('bounded path store isolates documents, ignores unnamed/repeated updates, and survives reopening', () => {
  let raw = null, reads = 0, writes = 0
  const storage = () => ({ getItem() { reads++; return raw }, setItem(_, value) { writes++; raw = value } })
  const places = new ReadingPlaces(storage)
  const mark = { heading: 'chapter', fraction: 0.5, progress: 0.4 }
  places.save('', mark)
  places.save('a.md', mark)
  places.save('a.md', { ...mark })
  assert.equal(places.get('b.md'), null)
  assert.equal(reads, 1)
  assert.equal(writes, 1)
  for (let i = 0; i < 100; i++) places.save('chapter-' + i, mark)
  const restarted = new ReadingPlaces(storage)
  assert.equal(restarted.get('a.md'), null)
  assert.equal(restarted.get('chapter-99').heading, 'chapter')
  restarted.save('chapter-99', null)
  assert.equal(new ReadingPlaces(storage).get('chapter-99'), null)
  raw = '{'
  assert.equal(new ReadingPlaces(storage).get('a.md'), null)
})
