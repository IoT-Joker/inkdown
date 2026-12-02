import type { ClipboardCell, TableCopyScope } from '../../../shared/tableClipboard'

export function tableCellAt(target: EventTarget | null, root: HTMLElement | null): HTMLTableCellElement | null {
  const element = target instanceof Element ? target : target instanceof Node ? target.parentElement : null
  const cell = element?.closest('th,td')
  return cell instanceof HTMLTableCellElement && root?.contains(cell) && cell.closest('table') ? cell : null
}

const ignored = [
  '[hidden]', '[aria-hidden="true"]', 'script', 'style', 'template', 'button', 'input', 'textarea',
  'select', 'iframe', 'object', 'svg', 'annotation', '.mu-remove', '.mu-output-remove',
  '.mu-link-marker', '.mu-math-marker', '.mu-emoji-marker:not(.mu-warn)', '.mu-ruby-text',
  '.mu-hard-line-break-space', '.mu-float-container'
].join(',')

// Read the rendered tree without cloning it or changing the editor selection.
// Keep text nodes verbatim: innerText collapses tabs and consecutive spaces.
function renderedValue(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return node.nodeValue ?? ''
  if (!(node instanceof Element) || node.matches(ignored)) return ''
  const style = getComputedStyle(node)
  if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse') return ''
  if (node.matches('br')) return '\n'
  if (node.matches('img')) return node.getAttribute('alt') ?? ''
  if (node.matches('.mu-emoji-marked-text[data-emoji]')) return node.getAttribute('data-emoji')!
  if (node.matches('.mu-html-escape[data-character]')) return node.getAttribute('data-character')!
  if (node.matches('.mu-soft-newline-as-space')) return ' '
  if (node.matches('.mu-math, .katex')) {
    const presentation = node.querySelector('math semantics > :first-child')
    return presentation?.textContent ?? node.querySelector('.mu-math-text')?.textContent ?? ''
  }
  if (node.matches('.mu-hide:not(.mu-ruby), .mu-gray')) return ''
  const text = Array.from(node.childNodes, renderedValue).join('')
  return node.matches('.mu-table-cell-content') && text === '\u200b' ? '' : text
}

export function readTableCells(cell: HTMLTableCellElement, scope: TableCopyScope): ClipboardCell[][] {
  const table = cell.closest('table')!
  const muya = table.classList.contains('mu-table-inner')
  const read = (item: HTMLTableCellElement): ClipboardCell => ({
    text: renderedValue(item).replace(/\r\n?/g, '\n'),
    header: item.tagName === 'TH' || (muya && item.parentElement === table.rows[0])
  })
  if (scope === 'cell') return [[read(cell)]]
  return Array.from(table.rows, row => Array.from(row.cells, read))
}
