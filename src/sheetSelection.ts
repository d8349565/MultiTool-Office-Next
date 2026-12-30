import type { SheetGrid, SheetLayout } from './sheetLayout';

export interface CellAddress { row: number; col: number }
export interface SheetSelection { anchor: CellAddress; focus: CellAddress }
export interface CellRange { top: number; left: number; bottom: number; right: number }

// A negative coordinate denotes a row/column header. The corner selects the whole preview.
export function selectionRange({ anchor, focus }: SheetSelection, layout: SheetLayout): CellRange {
  const wholeCols = anchor.row < 0, wholeRows = anchor.col < 0;
  return {
    top: wholeCols ? 0 : Math.max(0, Math.min(anchor.row, focus.row)),
    bottom: wholeCols ? layout.rows.length - 1 : Math.max(anchor.row, focus.row),
    left: wholeRows ? 0 : Math.max(0, Math.min(anchor.col, focus.col)),
    right: wholeRows ? layout.cols.length - 1 : Math.max(anchor.col, focus.col),
  };
}

export function visibleRange(range: CellRange, layout: SheetLayout) {
  const rows: number[] = [], cols: number[] = [];
  for (let r = range.top; r <= range.bottom; r++) if (!layout.rows[r].hidden) rows.push(r);
  for (let c = range.left; c <= range.right; c++) if (layout.cols[c] > 0) cols.push(c);
  return { rows, cols };
}

// Excel and WPS use tab-separated cells, with quoted fields for embedded tabs and line breaks.
function needsTextFormat(value: string) {
  return /^\s*(?:[=@]|[+-](?!\d+(?:\.\d+)?$)|0\d+|\d{16,})/.test(value);
}

export function copySheetText(values: string[][], rows: number[], cols: number[], protectText = false) {
  return rows.map(r => cols.map(c => {
    const raw = values[r]?.[c] ?? '';
    // A final empty one-column row must not look like the clipboard's line terminator.
    if (!raw && cols.length === 1) return '""';
    const value = protectText && needsTextFormat(raw) ? "'" + raw : raw;
    return /[\t\r\n"]/.test(value) ? '"' + value.replaceAll('"', '""') + '"' : value;
  }).join('\t')).join('\r\n');
}

// Provide Excel a typed table for identifiers and literal formula-like text.
// No document markup, formulas or external links are copied into the HTML.
export function copySheetHtml(values: string[][], rows: number[], cols: number[]) {
  const body = rows.map(r => '<tr>' + cols.map(c => {
    const value = values[r]?.[c] ?? '';
    const content = value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
      .replace(/\r\n?|\n/g, '<br style="mso-data-placement:same-cell">');
    const format = needsTextFormat(value) ? ' x:str style="mso-number-format:\'\\@\';white-space:pre-wrap"' : ' style="white-space:pre-wrap"';
    return '<td' + format + '>' + content + '</td>';
  }).join('') + '</tr>').join('');
  return '<table xmlns:x="urn:schemas-microsoft-com:office:excel">' + body + '</table>';
}

// Clipboard text only. Pasted strings never become formulas or HTML.
export function parseSheetText(text: string) {
  const result: string[][] = [];
  let row: string[] = [], field = '';
  const input = text.replace(/\r\n?/g, '\n').replace(/\n$/, '');
  const quotedField = /"((?:[^"]|"")*)"(?=\t|\n|$)/y;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i];
    if (ch === '"' && !field) {
      quotedField.lastIndex = i;
      const quoted = quotedField.exec(input);
      if (quoted) {
        field = quoted[1].replaceAll('""', '"');
        i = quotedField.lastIndex - 1;
        continue;
      }
    }
    if (ch === '\t' || ch === '\n') {
      row.push(field);
      field = '';
      if (ch === '\n') { result.push(row); row = []; }
    } else field += ch;
  }
  row.push(field);
  result.push(row);
  return result;
}

export interface SheetPaste { rows: number[]; cols: number[]; values: string[][] }

export function planPaste(text: string, range: CellRange, layout: SheetLayout, grid: SheetGrid): SheetPaste {
  if (!text) throw new Error('请先复制单元格或文字');
  if (text.length > 500_000) throw new Error('内容太多，请分批粘贴');
  const values = parseSheetText(text);
  const width = values.reduce((max, row) => Math.max(max, row.length), 0);
  const fill = values.length === 1 && width === 1;
  const { rows, cols } = visibleRange(fill ? range : {
    ...range, bottom: layout.rows.length - 1, right: layout.cols.length - 1,
  }, layout);
  if (!rows.length || !cols.length || values.length > rows.length || width > cols.length) {
    throw new Error('超出预览范围，未粘贴');
  }
  if (!fill) { rows.length = values.length; cols.length = width; }
  if (fill && text.length * rows.length * cols.length > 500_000) throw new Error('内容太多，请缩小选区');
  if (grid.merges.some(([top, left, bottom, right]) =>
    rows[0] <= bottom && rows[rows.length - 1] >= top && cols[0] <= right && cols[cols.length - 1] >= left &&
    !(rows.length === 1 && cols.length === 1 && rows[0] === top && cols[0] === left)
  )) throw new Error('选区包含合并单元格，未粘贴');
  return { rows, cols, values };
}

export function withPastes(rows: string[][], grid: SheetGrid, pastes: SheetPaste[]) {
  if (!pastes.length) return { rows, grid };
  const edited = rows.map(row => row.slice());
  const formulas = { ...grid.formulas }, richCells = { ...grid.richCells };
  for (const paste of pastes) {
    const fill = paste.values.length === 1 && paste.values[0].length === 1;
    paste.rows.forEach((r, i) => paste.cols.forEach((c, j) => {
      edited[r][c] = fill ? paste.values[0][0] : paste.values[i][j] ?? '';
      const key = [r, c].join(',');
      delete formulas[key];
      delete richCells[key];
    }));
  }
  return { rows: edited, grid: { ...grid, formulas, richCells } };
}
