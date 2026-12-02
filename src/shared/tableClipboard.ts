export interface ClipboardCell {
  text: string
  header: boolean
}

export type TableCopyScope = 'cell' | 'table'

// Excel retains at most 15 significant decimal digits. IDs, dates, exponents,
// explicit plus signs and padded values stay text so their spelling survives.
function isExcelNumber(text: string): boolean {
  if (!/^-?(?:0|[1-9]\d*)(?:\.\d+)?$/.test(text)) return false
  const digits = text.replace(/[-.]/g, '').replace(/^0+/, '')
  const number = Number(text)
  return digits.length <= 15 && Number.isFinite(number) &&
    (number === 0 ? !digits.length : Math.abs(number) >= 2.2250738585072014e-308)
}

function safePlainText(value: string): string {
  return /^[\s\p{Cc}\p{Cf}]*[=+\-@＝＋－＠]/u.test(value) && !isExcelNumber(value) ? "'" + value : value
}

function tsvField(text: string): string {
  const value = safePlainText(text)
  return /[\t\r\n"]/.test(value) ? '"' + value.replace(/"/g, '""') + '"' : value
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

function htmlCell({ text, header }: ClipboardCell): string {
  const tag = header ? 'th' : 'td'
  if (text === '') return '<' + tag + '></' + tag + '>'
  const value = escapeHtml(text)
  if (isExcelNumber(text)) return '<' + tag + ' x:num="' + text + '">' + text + '</' + tag + '>'

  // x:str carries the literal Excel value, including whitespace. The HTML body
  // is separately escaped for clipboard readers that ignore Office attributes.
  const literal = value.replace(/\t/g, '&#9;').replace(/\n/g, '&#10;')
  // A clipboard fragment can lose its surrounding Office namespace. Excel
  // then reads the visible HTML body and collapses ordinary whitespace.
  const body = value
    .replace(/^ +| +$| {2,}|(?<=\t) +| +(?=\t)/gm, spaces =>
      '<span style="mso-spacerun:yes">' + '&nbsp;'.repeat(spaces.length) + '</span>')
    .replace(/\t/g, '&#9;').replace(/\n/g, '<br style="mso-data-placement:same-cell">')
  return '<' + tag + ' x:str="\''
    + literal + '" style=\'mso-number-format:"\\@";white-space:pre-wrap\'>'
    + body + '</' + tag + '>'
}

export function tableClipboardFormats(rows: ClipboardCell[][], scope: TableCopyScope) {
  const text = scope === 'cell'
    ? rows[0][0].text
    : rows.map(row => row.map(cell => tsvField(cell.text)).join('\t')).join('\r\n')
  const html = '<table xmlns:x="urn:schemas-microsoft-com:office:excel">'
    + rows.map(row => '<tr>' + row.map(htmlCell).join('') + '</tr>').join('') + '</table>'
  return { text, html }
}
