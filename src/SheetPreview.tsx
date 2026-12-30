import { memo, useMemo, useState, type CSSProperties } from 'react';
import { Copy, Check } from '@phosphor-icons/react';
import { copy } from './api';
import { columnName, safeColor, sheetLayout, SHEET_SCALE, type SheetGrid, type SheetRichRun } from './sheetLayout';

const HEADER_WIDTH = 40;
const HEADER_HEIGHT = 22;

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
  rows,
  grid,
  scale = SHEET_SCALE,
}: {
  rows: string[][];
  grid: SheetGrid;
  scale?: number;
}) {
  const layout = useMemo(() => sheetLayout(rows, grid, scale), [rows, grid, scale]);
  const [selected, setSelected] = useState<{ row: number; col: number; text: string } | null>(null);
  const [copied, setCopied] = useState(false);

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

  const selectedRef = selected ? `${columnName(selected.col)}${selected.row + 1}` : '';
  const selectedFormula = selected ? grid.formulas?.[`${selected.row},${selected.col}`] : undefined;

  const copySelected = () => {
    if (!selected) return;
    void copy(selected.text || selectedFormula || '').then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }).catch(() => {});
  };

  return (
    <div className="sheet-surface">
      {selected && (
        <div className="sheet-formula-bar" role="status" aria-label="当前选中单元格">
          <span className="sheet-cell-ref">{selectedRef}</span>
          <span className="sheet-cell-fx" aria-hidden="true">fx</span>
          <span className="sheet-cell-value" title={selectedFormula ? `${selectedFormula}  →  ${selected.text}` : selected.text}>
            {selectedFormula ? <><code>{selectedFormula}</code><span className="sheet-cell-eval"> = {selected.text}</span></> : (selected.text || <em className="sheet-cell-empty">空单元格</em>)}
          </span>
          <button type="button" className="sheet-cell-copy" title="复制单元格内容" aria-label="复制单元格内容" onClick={copySelected}>
            {copied ? <Check size={13} /> : <Copy size={13} />}
          </button>
        </div>
      )}
      <div className="sheet-scroll" tabIndex={0} role="region" aria-label="电子表格预览">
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
              <th aria-label="行号">#</th>
              {layout.cols.map((_, index) => {
                const frozenLeft = freezeLeftOffsets && index < freezeLeftOffsets.length ? freezeLeftOffsets[index] : undefined;
                return (
                  <th
                    key={index}
                    scope="col"
                    className={selected?.col === index ? 'sheet-hdr-active' : undefined}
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
              const frozenTop = freezeTopOffsets && rowIndex < freezeTopOffsets.length ? freezeTopOffsets[rowIndex] : undefined;
              const isFreezeEdgeRow = layout.freezeRows > 0 && rowIndex === layout.freezeRows - 1;
              return (
                <tr key={rowIndex} style={row.hidden ? { visibility: 'collapse' } : { height: row.height }}>
                  <th
                    scope="row"
                    className={selected?.row === rowIndex ? 'sheet-hdr-active' : undefined}
                    style={frozenTop !== undefined ? { top: frozenTop, zIndex: 4 } : undefined}
                  >
                    {rowIndex + 1}
                  </th>
                  {row.cells.map(cell => {
                    const isSelected = selected?.row === rowIndex && selected?.col === cell.col;
                    const frozenLeft = freezeLeftOffsets && cell.col < freezeLeftOffsets.length ? freezeLeftOffsets[cell.col] : undefined;
                    const isFreezeEdgeCol = layout.freezeCols > 0 && cell.col + cell.colSpan - 1 === layout.freezeCols - 1;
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
                      isSelected && 'sheet-cell-selected',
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
                        onClick={() => setSelected({ row: rowIndex, col: cell.col, text: cell.text })}
                      >
                        {cell.runs ? renderRuns(cell.runs, scale) : cell.text}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
});
