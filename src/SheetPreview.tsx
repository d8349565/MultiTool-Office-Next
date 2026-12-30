import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';
import { Copy, Check } from '@phosphor-icons/react';
import { copy } from './api';
import { columnName, safeColor, sheetLayout, SHEET_SCALE, type SheetGrid, type SheetRichRun, type SheetRow } from './sheetLayout';
import { copySheetHtml, copySheetText, planPaste, selectionRange, visibleRange, withPastes, type CellAddress, type SheetPaste, type SheetSelection } from './sheetSelection';

const HEADER_WIDTH = 40;
const HEADER_HEIGHT = 22;

function address(target: EventTarget | null): CellAddress | null {
  const cell = target instanceof Element ? target.closest<HTMLElement>('[data-row][data-col]') : null;
  return cell ? { row: Number(cell.dataset.row), col: Number(cell.dataset.col) } : null;
}

function renderRuns(runs: SheetRichRun[], scale: number) {
  return runs.map((run, idx) => {
    const [text, st] = run;
    if (!st) return <span key={idx}>{text}</span>;
    const style: CSSProperties = {};
    if (st.b) style.fontWeight = 700;
    if (st.i) style.fontStyle = 'italic';
    const dec = [st.u && 'underline', st.s && 'line-through'].filter(Boolean).join(' ');
    if (dec) style.textDecoration = dec;
    const c = safeColor(st.c);
    if (c) style.color = c;
    if (typeof st.sz === 'number' && st.sz > 0) style.fontSize = `${Math.max(7, Math.round(st.sz * 4 / 3 * scale * 10) / 10)}px`;
    return <span key={idx} style={style}>{text}</span>;
  });
}

/** 按 Excel 原有的列宽、行高、字体、颜色、边框、合并单元格、冻结窗格与富文本 1:1 还原表格。 */
export const SheetPreview = memo(function SheetPreview({
  rows: sourceRows,
  grid: sourceGrid,
  onPin,
  pastes,
  onPastes,
  scale = SHEET_SCALE,
}: {
  rows: string[][];
  grid: SheetGrid;
  onPin: () => void;
  pastes: SheetPaste[];
  onPastes: (history: SheetPaste[]) => void;
  scale?: number;
}) {
  const { rows, grid } = useMemo(() => withPastes(sourceRows, sourceGrid, pastes), [sourceRows, sourceGrid, pastes]);
  const layout = useMemo(() => sheetLayout(rows, grid, scale, true), [rows, grid, scale]);
  const [selected, setSelected] = useState<SheetSelection | null>(null);
  const [message, setMessage] = useState('');
  const scroll = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; x: number; y: number; frame: number } | null>(null);
  const range = selected && selectionRange(selected, layout);
  const visible = range && visibleRange(range, layout);
  const count = visible ? visible.rows.length * visible.cols.length : 0;

  function finishDrag() {
    if (drag.current) cancelAnimationFrame(drag.current.frame);
    drag.current = null;
  }
  useEffect(() => finishDrag, []);
  useEffect(() => {
    if (!message) return;
    const timer = setTimeout(() => setMessage(''), 1800);
    return () => clearTimeout(timer);
  }, [message]);

  function startSelection(event: PointerEvent<HTMLDivElement>) {
    const point = address(event.target);
    if (!point || event.button !== 0 || !event.isPrimary) return;
    event.preventDefault();
    onPin();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, frame: 0 };
    const anchor = event.shiftKey && selected ? selected.anchor : point;
    setSelected({ anchor, focus: point });
    setMessage('');
  }

  function extendSelection() {
    const d = drag.current, el = scroll.current;
    if (!d || !el) return;
    d.frame = 0;
    const rect = el.getBoundingClientRect();
    const right = rect.left + el.clientWidth, bottom = rect.top + el.clientHeight;
    const dx = d.x < rect.left ? -18 : d.x >= right ? 18 : 0;
    const dy = d.y < rect.top ? -14 : d.y >= bottom ? 14 : 0;
    const left = el.scrollLeft, top = el.scrollTop;
    if (dx || dy) el.scrollBy(dx, dy);
    const hit = document.elementFromPoint(
      Math.min(right - 1, Math.max(rect.left + HEADER_WIDTH + 1, d.x)),
      Math.min(bottom - 1, Math.max(rect.top + HEADER_HEIGHT + 1, d.y)),
    );
    const focus = el.contains(hit) && address(hit);
    if (focus) setSelected(prev => !prev || (prev.focus.row === focus.row && prev.focus.col === focus.col)
      ? prev : { ...prev, focus });
    if (left !== el.scrollLeft || top !== el.scrollTop) d.frame = requestAnimationFrame(extendSelection);
  }

  function moveSelection(event: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d || d.id !== event.pointerId) return;
    d.x = event.clientX;
    d.y = event.clientY;
    if (!d.frame) extendSelection();
  }

  // Precompute sticky offsets for frozen rows/columns (Excel freeze panes).
  const freezeTopOffsets = useMemo(() => {
    if (!layout.freezeRows) return null;
    const offsets: number[] = [];
    let acc = HEADER_HEIGHT;
    for (let r = 0; r < layout.freezeRows && r < layout.rows.length; r++) {
      offsets.push(acc);
      acc += layout.rows[r].hidden ? 0 : layout.rows[r].height;
    }
    return offsets;
  }, [layout.freezeRows, layout.rows]);

  const freezeLeftOffsets = useMemo(() => {
    if (!layout.freezeCols) return null;
    const offsets: number[] = [];
    let acc = HEADER_WIDTH;
    for (let c = 0; c < layout.freezeCols && c < layout.cols.length; c++) {
      offsets.push(acc);
      acc += layout.cols[c];
    }
    return offsets;
  }, [layout.freezeCols, layout.cols]);

  const ref = (row: number, col: number) => columnName(col) + (row + 1);
  const selectedRef = range ? ref(range.top, range.left) +
    (range.top === range.bottom && range.left === range.right ? '' : ':' + ref(range.bottom, range.right)) : '';
  const single = count === 1 && visible ? { row: visible.rows[0], col: visible.cols[0] } : null;
  const selectedText = single ? rows[single.row]?.[single.col] ?? '' : '';
  const selectedFormula = single ? grid.formulas?.[[single.row, single.col].join(',')] : undefined;

  const copySelected = () => {
    if (!visible || !count) return;
    scroll.current?.focus({ preventScroll: true });
    const writeSelection = async () => {
      if (navigator.clipboard?.write && typeof ClipboardItem !== 'undefined') {
        try {
          await navigator.clipboard.write([new ClipboardItem({
            'text/plain': new Blob([copySheetText(rows, visible.rows, visible.cols)], { type: 'text/plain' }),
            'text/html': new Blob([copySheetHtml(rows, visible.rows, visible.cols)], { type: 'text/html' }),
          })]);
          return;
        } catch { /* Older WebView2 versions may only support plain text. */ }
      }
      await copy(copySheetText(rows, visible.rows, visible.cols, true));
    };
    void writeSelection()
      .then(() => setMessage('已复制 ' + visible.rows.length + ' 行 × ' + visible.cols.length + ' 列'))
      .catch(() => setMessage('复制失败，请重试'));
  };

  function paste(event: React.ClipboardEvent<HTMLDivElement>) {
    event.preventDefault();
    if (!range) { setMessage('先选择粘贴位置'); return; }
    try {
      const next = planPaste(event.clipboardData.getData('text/plain'), range, layout, grid);
      onPin();
      onPastes([...pastes, next]);
      setSelected({ anchor: { row: next.rows[0], col: next.cols[0] },
        focus: { row: next.rows.at(-1)!, col: next.cols.at(-1)! } });
      setMessage('已临时粘贴，Ctrl+Z 撤销');
    } catch (error) {
      setMessage(error instanceof Error ? error.message : '粘贴失败');
    }
  }

  function undoPaste() {
    if (!pastes.length) return;
    onPastes(pastes.slice(0, -1));
    scroll.current?.focus({ preventScroll: true });
    setMessage('已撤销本次粘贴');
  }

  function keyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.altKey || event.nativeEvent.isComposing) return;
    const key = event.key.toLowerCase();
    if (event.ctrlKey || event.metaKey) {
      if (key === 'c' && selected) {
        event.preventDefault();
        if (!event.repeat) copySelected();
      } else if (key === 'z' && !event.shiftKey && pastes.length) {
        event.preventDefault();
        if (!event.repeat) undoPaste();
      } else if (key === 'a') {
        event.preventDefault();
        onPin();
        const corner = { row: -1, col: -1 };
        setSelected({ anchor: corner, focus: corner });
        setMessage('');
      }
      return;
    }
    const dr = Number(key === 'arrowdown') - Number(key === 'arrowup');
    const dc = Number(key === 'arrowright') - Number(key === 'arrowleft');
    if (!dr && !dc) return;
    event.preventDefault();
    event.stopPropagation();
    let row = layout.rows.findIndex(r => !r.hidden), col = layout.cols.findIndex(w => !!w);
    if (row < 0 || col < 0) return;
    if (selected) {
      row = selected.focus.row < 0 ? row : selected.focus.row;
      col = selected.focus.col < 0 ? col : selected.focus.col;
      do {
        row += dr; col += dc;
        if (row < 0 || col < 0 || row >= layout.rows.length || col >= layout.cols.length) return;
      } while (layout.rows[row].hidden || !layout.cols[col] || !layout.rows[row].cells.some(cell => cell.col === col));
    }
    onPin();
    const focus = { row, col };
    setSelected({ anchor: event.shiftKey && selected ? selected.anchor : focus, focus });
    setMessage('');
    scroll.current?.querySelector('[data-row="' + row + '"][data-col="' + col + '"]')
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }

  return (
    <div className="sheet-surface">
      <div className="sheet-formula-bar" role="status" aria-label="表格选区">
        {selected && <span className="sheet-cell-ref">{selectedRef}</span>}
        {single && <span className="sheet-cell-fx" aria-hidden="true">fx</span>}
        <span className="sheet-cell-value" title={selectedFormula || selectedText}>
          {message || (!visible ? '拖选后 Ctrl+C 复制，Ctrl+V 临时粘贴' :
            !single ? visible.rows.length + ' 行 × ' + visible.cols.length + ' 列' :
            selectedFormula ? <><code>{selectedFormula}</code>{selectedText !== selectedFormula && <span className="sheet-cell-eval"> = {selectedText}</span>}</>
            : selectedText || <em className="sheet-cell-empty">空单元格</em>)}
        </span>
        {!!pastes.length && <button type="button" className="sheet-cell-copy" title="撤销临时粘贴 (Ctrl+Z)" onClick={undoPaste}>撤销</button>}
        <button type="button" disabled={!count} className="sheet-cell-copy" title="复制选中区域 (Ctrl+C)" onClick={copySelected}>
          {message.startsWith('已复制') ? <Check size={13} /> : <Copy size={13} />}复制
        </button>
      </div>
      <div className="sheet-scroll" ref={scroll} tabIndex={0} role="region" aria-label="电子表格预览"
        onPointerDown={startSelection} onPointerMove={moveSelection} onPointerUp={finishDrag}
        onPointerCancel={finishDrag} onLostPointerCapture={finishDrag} onKeyDown={keyDown} onPaste={paste}>
        <table
          className={`sheet-grid${grid.gridlines ? '' : ' no-lines'}`}
          style={{
            width: layout.width + HEADER_WIDTH,
            fontSize: layout.fontSize,
            ...(layout.fontFamily ? { fontFamily: layout.fontFamily } : {}),
          }}
        >
          <colgroup>
            <col style={{ width: HEADER_WIDTH }} />
            {layout.cols.map((width, index) => (
              <col key={index} style={width ? { width } : { width: 0, visibility: 'collapse' }} />
            ))}
          </colgroup>
          <thead>
            <tr>
              <th data-row={-1} data-col={-1} title="全选预览内容 (Ctrl+A)" aria-label="全选预览内容">#</th>
              {layout.cols.map((_, index) => {
                const frozenLeft = freezeLeftOffsets && index < freezeLeftOffsets.length ? freezeLeftOffsets[index] : undefined;
                return (
                  <th
                    key={index}
                    scope="col"
                    data-row={-1} data-col={index}
                    className={range && index >= range.left && index <= range.right ? 'sheet-hdr-active' : undefined}
                    style={frozenLeft !== undefined ? { left: frozenLeft, zIndex: 4 } : undefined}
                  >
                    {columnName(index)}
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {layout.rows.map((row, rowIndex) => {
              const within = range && rowIndex >= range.top && rowIndex <= range.bottom;
              return <GridRow key={rowIndex} row={row} rowIndex={rowIndex} scale={scale}
                frozenTop={freezeTopOffsets?.[rowIndex]} freezeLeftOffsets={freezeLeftOffsets}
                freezeCols={layout.freezeCols} isFreezeEdgeRow={rowIndex === layout.freezeRows - 1}
                left={within ? range.left : -1} right={within ? range.right : -1}
                first={rowIndex === range?.top} last={rowIndex === range?.bottom} />;
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
});

// Dragging across a large sheet should only repaint the rows whose selection changed.
const GridRow = memo(function GridRow({
  row, rowIndex, scale, frozenTop, freezeLeftOffsets, freezeCols, isFreezeEdgeRow, left, right, first, last,
}: {
  row: SheetRow; rowIndex: number; scale: number; frozenTop?: number; freezeLeftOffsets: number[] | null;
  freezeCols: number; isFreezeEdgeRow: boolean; left: number; right: number; first: boolean; last: boolean;
}) {
  return (
    <tr style={row.hidden ? { visibility: 'collapse' } : { height: row.height }}>
      <th
        scope="row"
        data-row={rowIndex} data-col={-1}
        className={left >= 0 ? 'sheet-hdr-active' : undefined}
        style={frozenTop !== undefined ? { top: frozenTop, zIndex: 4 } : undefined}
      >
        {rowIndex + 1}
      </th>
      {row.cells.map(cell => {
        const isSelected = left >= 0 && cell.col >= left && cell.col <= right;
        const frozenLeft = freezeLeftOffsets && cell.col < freezeLeftOffsets.length ? freezeLeftOffsets[cell.col] : undefined;
        const isFreezeEdgeCol = freezeCols > 0 && cell.col + cell.colSpan === freezeCols;
        let cellCss = cell.css as CSSProperties;
        if (frozenTop !== undefined || frozenLeft !== undefined) {
          cellCss = {
            ...cellCss,
            position: 'sticky',
            ...(frozenTop !== undefined ? { top: frozenTop } : {}),
            ...(frozenLeft !== undefined ? { left: frozenLeft } : {}),
            zIndex: frozenTop !== undefined && frozenLeft !== undefined ? 3 : 2,
            backgroundColor: cellCss.backgroundColor || '#ffffff',
          };
        }
        const classes = [
          cell.spillWidth && 'sheet-cell-overflow',
          isSelected && 'sheet-cell-selected',
          isSelected && cell.col === left && 'range-left',
          isSelected && cell.col + cell.colSpan > right && 'range-right',
          isSelected && first && 'range-top',
          isSelected && last && 'range-bottom',
          isFreezeEdgeRow && 'sheet-freeze-bottom',
          isFreezeEdgeCol && 'sheet-freeze-right',
        ].filter(Boolean).join(' ') || undefined;
        return (
          <td
            key={cell.col}
            className={classes}
            colSpan={cell.colSpan > 1 ? cell.colSpan : undefined}
            rowSpan={cell.rowSpan > 1 ? cell.rowSpan : undefined}
            style={cellCss}
            title={cell.text.length > 24 ? cell.text : undefined}
            data-row={rowIndex} data-col={cell.col} aria-selected={isSelected}
          >
            {cell.spillWidth ? (
              <span style={{ width: cell.spillWidth }}>{cell.runs ? renderRuns(cell.runs, scale) : cell.text}</span>
            ) : cell.runs ? renderRuns(cell.runs, scale) : cell.text}
          </td>
        );
      })}
    </tr>
  );
});
