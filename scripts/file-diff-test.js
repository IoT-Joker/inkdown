const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const ts = require('typescript')

const root = path.resolve(__dirname, '..')
function loadTypeScript(file) {
  const source = fs.readFileSync(path.join(root, file), 'utf8')
  const { outputText } = ts.transpileModule(source, { compilerOptions: {
    target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS
  } })
  const exports = {}
  Function('exports', outputText)(exports)
  return exports
}
const { compareFileLines } = loadTypeScript('src/renderer/src/editor/fileDiff.ts')

function checkRanges(result, current, disk) {
  assert.equal(result.status, 'changed')
  assert.equal(result.current.join(''), current.replace(/\r\n?/g, '\n'))
  assert.equal(result.disk.join(''), disk.replace(/\r\n?/g, '\n'))
  let left = 0, right = 0
  for (const block of result.blocks) {
    assert.equal(block.currentStart, left)
    assert.equal(block.diskStart, right)
    assert.ok(block.currentCount + block.diskCount > 0)
    if (block.kind === 'equal') {
      assert.deepEqual(result.current.slice(left, left + block.currentCount), result.disk.slice(right, right + block.diskCount))
    } else if (block.kind === 'remove') {
      assert.equal(block.diskCount, 0)
    } else if (block.kind === 'add') {
      assert.equal(block.currentCount, 0)
    }
    left += block.currentCount
    right += block.diskCount
  }
  assert.equal(left, result.current.length)
  assert.equal(right, result.disk.length)
}

test('empty and identical files, CRLF, LF and blank lines', async () => {
  for (const [a, b] of [['', ''], ['\n', '\r\n'], ['你好\r\n\r\n世界', '你好\n\n世界'], ['abc', 'abc']]) {
    assert.equal((await compareFileLines(a, b)).status, 'identical')
  }
})

test('pure additions and deletions have physical line numbers and no phantom EOF line', async () => {
  for (const [a, b, kind] of [['', '一\r\n\r\n三\n', 'add'], ['\n', '', 'remove'], ['未换行', '', 'remove']]) {
    const result = await compareFileLines(a, b)
    checkRanges(result, a, b)
    assert.deepEqual(result.blocks.map(block => block.kind), [kind])
    assert.equal((kind === 'add' ? result.disk : result.current).length, kind === 'add' ? 3 : 1)
  }
})

test('missing or added final newline changes the last physical line in both directions', async () => {
  for (const [a, b] of [['头\r\n尾', '头\n尾\r\n'], ['头\n尾\n', '头\r\n尾']]) {
    const result = await compareFileLines(a, b)
    checkRanges(result, a, b)
    assert.deepEqual(result.blocks.map(block => block.kind), ['equal', 'remove', 'add'])
    assert.notEqual(result.current.at(-1).endsWith('\n'), result.disk.at(-1).endsWith('\n'))
  }
})

test('shortest edit script matches an independent LCS oracle, including repeated lines', async () => {
  let seed = 7
  function sample(mod) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
    return (seed >>> 12) % mod
  }
  const document = () => Array.from({ length: sample(15) }, () => ['a\n', '中\n', '\n', 'c\n'][sample(4)])
  for (let attempt = 0; attempt < 500; attempt++) {
    const a = document(), b = document()
    const lcs = Array.from({ length: a.length + 1 }, () => Array(b.length + 1).fill(0))
    for (let i = 0; i < a.length; i++) {
      for (let j = 0; j < b.length; j++) {
        lcs[i + 1][j + 1] = a[i] === b[j] ? 1 + lcs[i][j] : Math.max(lcs[i][j + 1], lcs[i + 1][j])
      }
    }
    const current = a.join(''), disk = b.join('')
    const result = await compareFileLines(current, disk)
    if (current === disk) { assert.equal(result.status, 'identical'); continue }
    checkRanges(result, current, disk)
    assert.ok(result.blocks.every(block => block.kind !== 'gap'))
    const matches = result.blocks.reduce((n, block) => n + (block.kind === 'equal' ? block.currentCount : 0), 0)
    assert.equal(matches, lcs[a.length][b.length])
  }
})

test('distant edits in a long file remain exact', async () => {
  const lines = Array.from({ length: 30_000 }, (_, i) => i + '\n')
  const a = lines.join('')
  lines[5] = 'changed\n'
  lines[29_900] = 'also changed\n'
  const b = lines.join('')
  const result = await compareFileLines(a, b)
  checkRanges(result, a, b)
  assert.deepEqual(result.blocks.filter(x => x.kind === 'remove').map(x => x.currentStart), [5, 29_900])
  assert.ok(!result.blocks.some(x => x.kind === 'gap'))
})

test('complex changes retain verified boundaries and mark only the unresolved ranges', async () => {
  const a = 'start\n' + 'a\n'.repeat(800) + 'end'
  const b = 'start\n' + 'b\n'.repeat(900) + 'end'
  const result = await compareFileLines(a, b)
  checkRanges(result, a, b)
  assert.deepEqual(result.blocks.map(x => x.kind), ['equal', 'gap', 'equal'])
  assert.deepEqual(result.blocks[1], { kind: 'gap', currentStart: 1, diskStart: 1, currentCount: 800, diskCount: 900 })
})

test('input limits are explicit and large comparisons can be cancelled before processing', async () => {
  assert.equal((await compareFileLines('\n'.repeat(100_001), '')).status, 'tooLarge')
  assert.equal((await compareFileLines('a'.repeat(4 * 1024 * 1024 + 1), '')).status, 'tooLarge')
  const controller = new AbortController()
  const pending = compareFileLines('a\n'.repeat(25_000), '', controller.signal)
  controller.abort()
  await assert.rejects(pending, { name: 'AbortError' })
})

test('component keys exist in both language dictionaries with matching placeholders', () => {
  const { DICTS } = loadTypeScript('src/shared/i18n.ts')
  const component = fs.readFileSync(path.join(root, 'src/renderer/src/components/FileDiffDialog.vue'), 'utf8')
  const keys = new Set(component.match(/fileDiff\.[a-zA-Z]+/g))
  assert.ok(keys.size > 0)
  for (const key of keys) {
    for (const locale of ['en', 'zh-CN']) assert.ok(DICTS[locale][key], locale + ' ' + key)
    const placeholders = text => (text.match(/\{\w+\}/g) || []).sort()
    assert.deepEqual(placeholders(DICTS.en[key]), placeholders(DICTS['zh-CN'][key]))
  }
})
