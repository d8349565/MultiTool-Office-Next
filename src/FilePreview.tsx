import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type MutableRefObject,
  type PointerEvent,
  type WheelEvent,
} from 'react';
import { Button } from '@fluentui/react-components';
import {
  ArrowClockwise,
  ArrowLeft,
  ArrowRight,
  ArrowsInSimple,
  ArrowsOutSimple,
  ArrowSquareOut,
  Check,
  Code,
  Copy,
  FilePdf,
  MagnifyingGlassMinus,
  MagnifyingGlassPlus,
  PushPin,
  Table,
  TextAlignLeft,
  X,
} from '@phosphor-icons/react';
import { api, copy, desktop } from './api';
import { isHighlightable, tokenizeLine } from './codeHighlight';
import {
  formatPreviewJson,
  previewPosition,
  type FilePreviewData,
  type PreviewLayout,
  type RichDocBlock,
  type TextSpan,
} from './filePreviewModel';
import { columnName, safeColor, type SheetGrid } from './sheetLayout';
import { SheetPreview } from './SheetPreview';
import type { SheetPaste } from './sheetSelection';
import { IconButton } from './components';
import type { PreviewTarget } from './useFilePreview';
import type { Entry } from './types';
import './filePreview.css';

const LazyMarkdownView = lazy(() =>
  import('./AssistantMarkdown').then(m => ({ default: m.MarkdownView })),
);

interface Props {
  target: PreviewTarget;
  request: MutableRefObject<string | null>;
  generation: number;
  onClose: () => void;
  onPin: () => void;
  onOpen: (entry: Entry) => void;
}

interface Cached {
  data: FilePreviewData;
  size: number;
}

const cache = new Map<string, Cached>();
let cacheBytes = 0;
const MAX_CACHE_ITEMS = 48;
const MAX_CACHE_BYTES = 64 * 1024 * 1024;
const layoutKey = 'office-file-preview-layout';
const noPastes: SheetPaste[] = [];

function estimateSize(data: FilePreviewData): number {
  if (data.image) return data.image.length + (data.textSpans?.length ?? 0) * 64 + 1024;
  if (data.text) return data.text.length * 2 + 1024;
  if (data.rows) return data.rows.length * 400 + 2048;
  return 2048;
}

function remember(key: string, data: FilePreviewData) {
  const size = estimateSize(data);
  if (size > 12_000_000) return;
  const existing = cache.get(key);
  if (existing) {
    cacheBytes -= existing.size;
    cache.delete(key);
  }
  cache.set(key, { data, size });
  cacheBytes += size;
  while (cache.size > MAX_CACHE_ITEMS || cacheBytes > MAX_CACHE_BYTES) {
    const oldestKey = cache.keys().next().value;
    if (!oldestKey) break;
    const old = cache.get(oldestKey);
    if (old) cacheBytes -= old.size;
    cache.delete(oldestKey);
  }
}

function savedLayout(): PreviewLayout {
  try {
    const layout = JSON.parse(
      localStorage.getItem(layoutKey) || localStorage.getItem('office-file-preview-size') || 'null',
    );
    if (Number.isFinite(layout?.width) && layout.width > 0 && Number.isFinite(layout?.height) && layout.height > 0) {
      return {
        width: layout.width,
        height: layout.height,
        ...(Number.isFinite(layout.left) && Number.isFinite(layout.top)
          ? { left: layout.left, top: layout.top }
          : {}),
      };
    }
  } catch {
    /* 无法读取偏好时使用默认尺寸。 */
  }
  return { width: 560, height: 460 };
}

function persistLayout(layout: PreviewLayout) {
  try {
    localStorage.setItem(layoutKey, JSON.stringify(layout));
  } catch {
    /* 保存失败不影响本次调整。 */
  }
}

function RichDocView({ blocks }: { blocks: RichDocBlock[] }) {
  return (
    <div className="preview-rich-doc">
      {blocks.map((block, idx) => {
        if (block.type === 'table') {
          return (
            <table key={idx} className="preview-rich-table">
              <tbody>
                {block.rows.map((row, rIdx) => (
                  <tr key={rIdx}>
                    {row.map((cell, cIdx) => {
                      const bg = safeColor(cell.bg);
                      return (
                        <td key={cIdx} style={bg ? { backgroundColor: bg } : undefined}>
                          {cell.t}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          );
        }
        const align = block.a as CSSProperties['textAlign'] | undefined;
        const cls = block.h ? `preview-rich-h preview-rich-h${Math.min(4, block.h)}` : 'preview-rich-p';
        return (
          <p key={idx} className={cls} style={align ? { textAlign: align } : undefined}>
            {block.runs.map((run, rIdx) => {
              const [text, st] = run;
              if (!st) return <span key={rIdx}>{text}</span>;
              const style: CSSProperties = {};
              if (st.b) style.fontWeight = 700;
              if (st.i) style.fontStyle = 'italic';
              if (st.u) style.textDecoration = 'underline';
              const c = safeColor(st.c);
              if (c) style.color = c;
              if (typeof st.sz === 'number' && st.sz > 0) style.fontSize = `${Math.max(11, Math.min(32, st.sz * 1.15))}px`;
              return (
                <span key={rIdx} style={style}>
                  {text}
                </span>
              );
            })}
          </p>
        );
      })}
    </div>
  );
}

function CodePreview({
  text,
  language,
  wrap,
}: {
  text: string;
  language?: string;
  wrap: boolean;
}) {
  const highlight = isHighlightable(language);
  const lines = useMemo(() => text.split(/\r?\n/), [text]);
  // Highlight up to 2,500 lines synchronously (< 4ms); huge logs stay ultra-fast plain text.
  const canTokenize = highlight && lines.length <= 2500;
  return (
    <div className={`preview-code-wrap${wrap ? ' wrap' : ''}`}>
      <table className="preview-code-table" aria-label="代码与文本预览">
        <tbody>
          {lines.map((line, idx) => (
            <tr key={idx}>
              <td className="preview-code-ln" aria-hidden="true">
                {idx + 1}
              </td>
              <td className="preview-code-line">
                {canTokenize && language
                  ? tokenizeLine(line, language).map(([kind, part], tIdx) =>
                      kind === 'plain' ? (
                        part
                      ) : (
                        <span key={tIdx} className={`tok-${kind}`}>
                          {part}
                        </span>
                      ),
                    )
                  : line || ' '}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function TextLayer({ spans, pageHeightPx }: { spans: TextSpan[]; pageHeightPx: number }) {
  if (!spans.length) return null;
  return (
    <div className="preview-text-layer" aria-label="页面可选文字层">
      {spans.map(([x, y, w, h, text], idx) => (
        <span
          key={idx}
          style={{
            left: `${x * 100}%`,
            top: `${y * 100}%`,
            width: `${w * 100}%`,
            height: `${h * 100}%`,
            fontSize: `${Math.max(6, h * pageHeightPx * 0.86)}px`,
            lineHeight: `${Math.max(6, h * pageHeightPx)}px`,
          }}
        >
          {text}
        </span>
      ))}
    </div>
  );
}

export function FilePreview({
  target,
  request,
  generation,
  onClose,
  onPin,
  onOpen,
}: Props) {
  const { entry, pinned } = target;
  const ext = (entry.extension || entry.name.split('.').at(-1) || '').toLowerCase();
  const isDocLike = ext === 'pdf' || ext === 'docx' || ext === 'ppt' || ext === 'pptx';
  const isSpreadsheet = ext === 'xlsx' || ext === 'xls';
  const isPureImage = ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'tif', 'tiff'].includes(ext);

  const [page, setPage] = useState(1);
  const [pageInput, setPageInput] = useState('1');
  const [sheet, setSheet] = useState(0);
  const [mode, setMode] = useState<'default' | 'layout'>('default');
  const [layoutNotice, setLayoutNotice] = useState('');
  const [retry, setRetry] = useState(0);
  const [maximized, setMaximized] = useState(false);

  // Zoom & view state for 1:1 inspection
  const [fitMode, setFitMode] = useState<'width' | 'page' | 'custom'>(
    isPureImage || ext === 'ppt' || ext === 'pptx' ? 'page' : 'width',
  );
  const [zoom, setZoom] = useState(1);
  const [sheetZoom, setSheetZoom] = useState<number | null>(null);
  const defaultSheetScale = maximized ? 1 : 0.9;
  const effectiveSheetScale = sheetZoom ?? defaultSheetScale;
  const [rotation, setRotation] = useState(0);
  const [wrapText, setWrapText] = useState(true);
  const [prettyJson, setPrettyJson] = useState(false);
  const [copiedText, setCopiedText] = useState(false);

  const [loaded, setLoaded] = useState<{
    fileKey: string;
    baseKey: string;
    key: string;
    data: FilePreviewData;
  } | null>(null);
  const [failed, setFailed] = useState<{ key: string; error: string } | null>(null);
  const [viewport, setViewport] = useState({ width: window.innerWidth, height: window.innerHeight });
  const [layout, setLayout] = useState(savedLayout);
  const [stageSize, setStageSize] = useState<{ w: number; h: number }>({ w: 0, h: 0 });

  const panel = useRef<HTMLElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const stageImgRef = useRef<HTMLImageElement>(null);
  const rafDrag = useRef<number | null>(null);
  const pendingLayout = useRef<PreviewLayout | null>(null);
  const drag = useRef<{
    pointerId: number;
    mode: 'move' | 'start' | 'end';
    x: number;
    y: number;
    left: number;
    top: number;
    width: number;
    height: number;
  } | null>(null);

  const position = useMemo(() => {
    if (maximized) {
      const w = Math.max(480, Math.round(viewport.width * 0.92));
      const h = Math.max(360, Math.round(viewport.height * 0.9));
      return {
        left: Math.max(12, Math.round((viewport.width - w) / 2)),
        top: Math.max(12, Math.round((viewport.height - h) / 2)),
        width: w,
        height: h,
      };
    }
    return previewPosition(viewport.width, viewport.height, layout);
  }, [maximized, viewport.width, viewport.height, layout]);

  const commitLayout = useCallback((next: PreviewLayout, save = true) => {
    const bounded = previewPosition(window.innerWidth, window.innerHeight, next);
    setLayout(bounded);
    if (save) persistLayout(bounded);
  }, []);

  const scheduleDragLayout = useCallback((next: PreviewLayout) => {
    pendingLayout.current = previewPosition(window.innerWidth, window.innerHeight, next);
    if (rafDrag.current !== null) return;
    rafDrag.current = requestAnimationFrame(() => {
      rafDrag.current = null;
      if (pendingLayout.current) setLayout(pendingLayout.current);
    });
  }, []);

  function changeSize(
    width: number,
    height: number,
    corner: 'start' | 'end',
    base = position,
    save = true,
  ) {
    const bounded = previewPosition(window.innerWidth, window.innerHeight, { width, height });
    const next = {
      width: Math.min(
        bounded.width,
        corner === 'start' ? base.left + base.width - 12 : window.innerWidth - base.left - 12,
      ),
      height: Math.min(
        bounded.height,
        corner === 'start' ? base.top + base.height - 12 : window.innerHeight - base.top - 12,
      ),
    };
    const finalLayout = {
      ...next,
      left: corner === 'start' ? base.left + base.width - next.width : base.left,
      top: corner === 'start' ? base.top + base.height - next.height : base.top,
    };
    if (save) commitLayout(finalLayout, true);
    else scheduleDragLayout(finalLayout);
  }

  function startDrag(event: PointerEvent<HTMLElement>, dragMode: 'move' | 'start' | 'end') {
    if (event.button !== 0 || drag.current) return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    onPin();
    if (maximized) setMaximized(false);
    drag.current = { ...position, pointerId: event.pointerId, mode: dragMode, x: event.clientX, y: event.clientY };
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function moveDrag(event: PointerEvent<HTMLElement>) {
    const d = drag.current;
    if (d?.pointerId !== event.pointerId) return;
    const dx = event.clientX - d.x, dy = event.clientY - d.y;
    if (d.mode === 'move') scheduleDragLayout({ width: d.width, height: d.height, left: d.left + dx, top: d.top + dy });
    else {
      const direction = d.mode === 'start' ? -1 : 1;
      changeSize(d.width + dx * direction, d.height + dy * direction, d.mode, d, false);
    }
  }

  function endDrag(event: PointerEvent<HTMLElement>) {
    if (drag.current?.pointerId !== event.pointerId) return;
    drag.current = null;
    if (rafDrag.current !== null) {
      cancelAnimationFrame(rafDrag.current);
      rafDrag.current = null;
    }
    if (pendingLayout.current) {
      setLayout(pendingLayout.current);
      persistLayout(pendingLayout.current);
      pendingLayout.current = null;
    }
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  }

  // Request 260 DPI crystal-clear re-render when user zooms in or maximizes a document.
  const targetDpi = (isDocLike || mode === 'layout') && (maximized || (fitMode === 'custom' && zoom > 1.35)) ? 260 : 180;
  const revision = `${entry.path}|${entry.modified}|${entry.size}`;
  const fileKey = `${revision}|${generation}`;
  // Local to this preview. Never put pasted values in the file preview cache.
  const [draft, setDraft] = useState<{ revision: string; sheets: Record<number, SheetPaste[]> }>();
  const sheets = draft?.revision === revision ? draft.sheets : {};
  const hasPastes = Object.values(sheets).some(history => history.length > 0);
  const updatePastes = useCallback((history: SheetPaste[]) => {
    setDraft(prev => ({ revision, sheets: { ...(prev?.revision === revision ? prev.sheets : {}), [sheet]: history } }));
  }, [revision, sheet]);
  const baseKey = `${fileKey}|${page}|${sheet}|${mode}`;
  const key = `${baseKey}|${targetDpi}`;

  // Keep showing the 180 DPI render smoothly while a 260 DPI HD upgrade loads!
  const data = loaded?.key === key ? loaded.data : loaded?.baseKey === baseKey ? loaded.data : undefined;
  const error = failed?.key === key ? failed.error : undefined;
  const navigation = loaded?.fileKey === fileKey ? loaded.data : undefined;
  const pageCount = navigation?.pageCount ?? data?.pageCount ?? 0;
  const columns = Math.max(0, ...(data?.rows || []).map(row => row.length));
  const sheetGrid = useMemo<SheetGrid | undefined>(() => {
    if (data?.grid || !isSpreadsheet || !columns) return data?.grid;
    // Old XLS workbooks can have values but no readable style table.
    return { cols: Array(columns).fill(112), styles: [], cells: [], merges: [], rowHeights: [],
      rowHeight: 24, gridlines: true, baseSize: 11 };
  }, [data?.grid, isSpreadsheet, columns]);

  useEffect(() => {
    setPageInput(String(page));
  }, [page]);

  useEffect(() => {
    const resize = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener('resize', resize);
    return () => window.removeEventListener('resize', resize);
  }, []);

  useEffect(() => {
    let alive = true;
    const cached = cache.get(key);
    setFailed(null);
    if (cached) {
      setLoaded({ fileKey, baseKey, key, data: cached.data });
      return;
    }
    const requestId = crypto.randomUUID();
    request.current = requestId;
    const timer = setTimeout(() => {
      if (alive) {
        alive = false;
        setFailed({ key, error: '预览加载超时，可重试或用原程序打开。' });
        void api('cancel_file_preview', { requestId }).catch(() => {});
      }
    }, 30_000);

    void api<FilePreviewData>('file_preview', {
      path: entry.path,
      requestId,
      page,
      sheet,
      dpi: targetDpi,
      mode,
    })
      .then(value => {
        if (!alive || request.current !== requestId) return;
        clearTimeout(timer);
        if (mode === 'layout' && value.kind === 'table') {
          // A conversion failure is a normal worksheet, never a cached layout.
          setLayoutNotice(value.notice);
          setPage(1);
          setMode('default');
          return;
        }
        if (value.kind !== 'text' || !/\.(docx|pptx?)$/i.test(entry.path)) remember(key, value);
        setLoaded({ fileKey, baseKey, key, data: value });
      })
      .catch(reason => {
        if (alive && request.current === requestId) {
          clearTimeout(timer);
          setFailed({ key, error: String(reason) });
        }
      });

    return () => {
      alive = false;
      clearTimeout(timer);
      if (request.current === requestId) request.current = null;
      void api('cancel_file_preview', { requestId }).catch(() => {});
    };
  }, [fileKey, baseKey, key, retry, entry.path, page, sheet, targetDpi, mode, request]);

  // Silent background prefetch of adjacent pages / next sheet so navigation is 0ms instant!
  useEffect(() => {
    if (!desktop || !data || loaded?.key !== key) return;
    const totalPages = data.pageCount ?? 0;
    if (totalPages > 1) {
      const candidates = [page + 1, page - 1].filter(p => p >= 1 && p <= totalPages);
      for (const p of candidates) {
        const nextKey = `${fileKey}|${p}|${sheet}|${mode}|${targetDpi}`;
        if (!cache.has(nextKey)) {
          void api('prefetch_file_preview', {
            path: entry.path,
            page: p,
            sheet,
            dpi: targetDpi,
            mode,
          }).catch(() => {});
        }
      }
    } else if (data.sheets && data.sheets.length > 1 && mode === 'default') {
      const nextSheet = sheet + 1;
      if (nextSheet < data.sheets.length) {
        const nextKey = `${fileKey}|1|${nextSheet}|default|${targetDpi}`;
        if (!cache.has(nextKey)) {
          void api('prefetch_file_preview', {
            path: entry.path,
            page: 1,
            sheet: nextSheet,
            dpi: targetDpi,
            mode: 'default',
          }).catch(() => {});
        }
      }
    }
  }, [data, loaded?.key, key, fileKey, entry.path, page, sheet, targetDpi, mode]);

  useEffect(() => {
    if (pinned && !panel.current?.contains(document.activeElement)) {
      panel.current?.focus({ preventScroll: true });
    }
  }, [pinned]);

  // Track rendered image dimensions for 1:1 text-layer font scaling.
  useEffect(() => {
    const img = stageImgRef.current;
    if (!img) return;
    const update = () => {
      const rect = img.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) setStageSize({ w: rect.width, h: rect.height });
    };
    const ro = new ResizeObserver(update);
    ro.observe(img);
    update();
    return () => ro.disconnect();
  }, [data?.image, fitMode, zoom, rotation, maximized, position.width, position.height]);

  const displayedText = useMemo(() => {
    if (data?.kind !== 'text' || !data.text) return '';
    if (prettyJson && ext === 'json') {
      return formatPreviewJson(data.text);
    }
    return data.text;
  }, [data, prettyJson, ext]);

  const stepZoom = useCallback((delta: number) => {
    onPin();
    setFitMode('custom');
    setZoom(z => Math.round(Math.max(0.4, Math.min(3.0, z + delta)) * 100) / 100);
  }, [onPin]);

  const handleWheelZoom = useCallback(
    (event: WheelEvent<HTMLDivElement>) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      if (data?.kind === 'table' && sheetGrid) {
        onPin();
        setSheetZoom(z => Math.round(Math.max(0.5, Math.min(1.8, (z ?? defaultSheetScale) + (event.deltaY < 0 ? 0.1 : -0.1))) * 100) / 100);
      } else if (data?.kind === 'image') {
        stepZoom(event.deltaY < 0 ? 0.15 : -0.15);
      }
    },
    [data?.kind, sheetGrid, onPin, stepZoom, defaultSheetScale],
  );

  const commitPageJump = () => {
    const n = parseInt(pageInput, 10);
    if (Number.isFinite(n) && n >= 1 && n <= pageCount) {
      onPin();
      setPage(n);
    } else {
      setPageInput(String(page));
    }
  };

  const handlePanelKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.key === 'Escape') {
      event.stopPropagation();
      if (maximized) setMaximized(false);
      else onClose();
      return;
    }
    if (event.target instanceof HTMLInputElement || event.target instanceof HTMLSelectElement) return;
    if (pageCount > 1) {
      if (event.key === 'ArrowRight' || event.key === 'PageDown') {
        if (page < pageCount) {
          event.preventDefault();
          onPin();
          setPage(p => Math.min(pageCount, p + 1));
        }
      } else if (event.key === 'ArrowLeft' || event.key === 'PageUp') {
        if (page > 1) {
          event.preventDefault();
          onPin();
          setPage(p => Math.max(1, p - 1));
        }
      }
    }
    if (data?.kind === 'image') {
      if (event.key === '+' || event.key === '=') {
        event.preventDefault();
        stepZoom(0.2);
      } else if (event.key === '-') {
        event.preventDefault();
        stepZoom(-0.2);
      } else if (event.key === '0') {
        event.preventDefault();
        setFitMode('width');
        setZoom(1);
        setRotation(0);
      }
    }
  };

  const imgStageStyle = useMemo<CSSProperties>(() => {
    if (data?.kind !== 'image') return {};
    const style: CSSProperties = {};
    if (fitMode === 'custom') {
      const natW = data.width || 0;
      if (natW > 0) style.width = `${Math.round((natW / (data.dpi ? data.dpi / 96 : 1)) * zoom)}px`;
      else style.width = `${Math.round(zoom * 100)}%`;
    }
    if (rotation % 360 !== 0) {
      style.transform = `rotate(${rotation}deg)`;
    }
    return style;
  }, [data, fitMode, zoom, rotation]);

  const metaBadge = useMemo(() => {
    if (!data) return '';
    if (data.kind === 'image' && data.width && data.height) {
      return `${data.width}×${data.height}${data.dpi ? ` · ${Math.round(data.dpi)} DPI` : ''}`;
    }
    if (data.kind === 'text' && data.lineCount) {
      return `${(data.language || ext || 'TXT').toUpperCase()} · ${data.lineCount} 行`;
    }
    if (data.kind === 'table' && data.rows) {
      return `${data.rows.length} 行 × ${columns} 列`;
    }
    return '';
  }, [data, ext, columns]);

  const showControls =
    !!(navigation?.sheets || data?.sheets || pageCount > 1 || data?.kind === 'image' || (data?.kind === 'text' && data.format !== 'markdown') || data?.supportsLayoutMode);

  return (
    <section
      className={`file-preview ${pinned ? 'pinned' : ''} ${maximized ? 'maximized' : ''}`}
      role="dialog"
      aria-label={`文件预览：${entry.name}`}
      aria-modal="false"
      tabIndex={-1}
      ref={panel}
      style={position}
      onKeyDown={handlePanelKeyDown}
    >
      <header className="file-preview-head">
        <div
          className="file-preview-title"
          role="group"
          aria-label="移动文件预览窗口"
          tabIndex={0}
          title="拖动标题移动，双击放大/还原，方向键微调"
          onDoubleClick={() => {
            onPin();
            setMaximized(v => !v);
          }}
          onPointerDown={event => startDrag(event, 'move')}
          onPointerMove={moveDrag}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          onLostPointerCapture={endDrag}
          onKeyDown={event => {
            if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
            event.preventDefault();
            event.stopPropagation();
            onPin();
            setMaximized(false);
            commitLayout({
              ...position,
              left: position.left + (event.key === 'ArrowRight' ? 20 : event.key === 'ArrowLeft' ? -20 : 0),
              top: position.top + (event.key === 'ArrowDown' ? 20 : event.key === 'ArrowUp' ? -20 : 0),
            });
          }}
        >
          <span className="file-preview-meta-row">
            <span>{pinned ? '固定预览' : '悬停预览'}</span>
            {metaBadge && <em className="file-preview-badge">{metaBadge}</em>}
          </span>
          <strong title={entry.path}>{entry.name}</strong>
        </div>
        <div className="file-preview-actions">
          <IconButton
            label={maximized ? '还原窗口大小' : '放大 1:1 阅读'}
            onClick={() => {
              onPin();
              setMaximized(v => !v);
            }}
          >
            {maximized ? <ArrowsInSimple size={16} /> : <ArrowsOutSimple size={16} />}
          </IconButton>
          {!pinned && (
            <IconButton label="固定预览" onClick={onPin}>
              <PushPin size={16} />
            </IconButton>
          )}
          <IconButton label="关闭预览" onClick={onClose}>
            <X size={16} />
          </IconButton>
        </div>
      </header>

      {showControls && (
        <div className="file-preview-controls">
          <div className="file-preview-controls-left">
            {(navigation?.sheets || data?.sheets) && mode === 'default' && (
              <label className="file-preview-sheet-picker">
                <span>工作表</span>
                <select
                  aria-label="预览工作表"
                  value={sheet}
                  onChange={event => {
                    onPin();
                    setLayoutNotice('');
                    setSheet(Number(event.target.value));
                  }}
                >
                  {(navigation?.sheets || data?.sheets || []).map((name, index) => (
                    <option key={index} value={index}>
                      {name}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {(isSpreadsheet && (data?.supportsLayoutMode || navigation?.supportsLayoutMode)) && (
              <div className="file-preview-segmented" role="group" aria-label="Excel 预览模式">
                <button
                  type="button"
                  className={mode === 'default' ? 'active' : ''}
                  onClick={() => {
                    onPin();
                    setPage(1);
                    setMode('default');
                  }}
                  title="极速交互表格视图（支持冻结窗格、公式查看与复制）"
                >
                  <Table size={13} /> 表格
                </button>
                <button
                  type="button"
                  className={mode === 'layout' ? 'active' : ''}
                  onClick={() => {
                    onPin();
                    setLayoutNotice('');
                    setPage(1);
                    setMode('layout');
                  }}
                  title="使用本机 Excel 1:1 原样打印渲染（完整还原图表、图形与条件格式）"
                >
                  <FilePdf size={13} /> 原样版式
                  {data?.hasVisuals && mode === 'default' && <i className="preview-visual-dot" title="检测到图表或条件格式" />}
                </button>
              </div>
            )}

            {data?.kind === 'image' && (
              <div className="file-preview-zoom" role="group" aria-label="缩放与旋转">
                <button
                  type="button"
                  className={`preview-chip ${fitMode === 'width' ? 'active' : ''}`}
                  onClick={() => {
                    onPin();
                    setFitMode('width');
                    setZoom(1);
                  }}
                  title="适应预览窗口宽度"
                >
                  适宽
                </button>
                <button
                  type="button"
                  className={`preview-chip ${fitMode === 'page' ? 'active' : ''}`}
                  onClick={() => {
                    onPin();
                    setFitMode('page');
                    setZoom(1);
                  }}
                  title="完整显示整页"
                >
                  整页
                </button>
                <IconButton label="缩小" onClick={() => stepZoom(-0.2)}>
                  <MagnifyingGlassMinus size={14} />
                </IconButton>
                <button
                  type="button"
                  className="preview-zoom-label"
                  title="点击切换 100% 原始比例"
                  onClick={() => {
                    onPin();
                    setFitMode('custom');
                    setZoom(1);
                  }}
                >
                  {fitMode === 'custom' ? `${Math.round(zoom * 100)}%` : fitMode === 'width' ? '适宽' : '整页'}
                </button>
                <IconButton label="放大" onClick={() => stepZoom(0.2)}>
                  <MagnifyingGlassPlus size={14} />
                </IconButton>
                <IconButton
                  label="顺时针旋转 90°"
                  onClick={() => {
                    onPin();
                    setRotation(r => (r + 90) % 360);
                  }}
                >
                  <ArrowClockwise size={14} />
                </IconButton>
              </div>
            )}

            {data?.kind === 'table' && sheetGrid && (
              <div className="file-preview-zoom" role="group" aria-label="表格缩放">
                <IconButton
                  label="缩小表格"
                  onClick={() => {
                    onPin();
                    setSheetZoom(z => Math.round(Math.max(0.5, (z ?? defaultSheetScale) - 0.1) * 100) / 100);
                  }}
                >
                  <MagnifyingGlassMinus size={14} />
                </IconButton>
                <button
                  type="button"
                  className="preview-zoom-label"
                  title="点击恢复 100% 比例"
                  onClick={() => {
                    onPin();
                    setSheetZoom(1.0);
                  }}
                >
                  {Math.round(effectiveSheetScale * 100)}%
                </button>
                <IconButton
                  label="放大表格"
                  onClick={() => {
                    onPin();
                    setSheetZoom(z => Math.round(Math.min(1.8, (z ?? defaultSheetScale) + 0.1) * 100) / 100);
                  }}
                >
                  <MagnifyingGlassPlus size={14} />
                </IconButton>
              </div>
            )}

            {data?.kind === 'text' && data.format !== 'markdown' && !data.richDoc && (
              <div className="file-preview-zoom" role="group" aria-label="文本显示选项">
                <button
                  type="button"
                  className={`preview-chip ${wrapText ? 'active' : ''}`}
                  onClick={() => {
                    onPin();
                    setWrapText(v => !v);
                  }}
                  title="切换自动换行"
                >
                  <TextAlignLeft size={13} /> 换行
                </button>
                {ext === 'json' && (
                  <button
                    type="button"
                    className={`preview-chip ${prettyJson ? 'active' : ''}`}
                    onClick={() => {
                      onPin();
                      setPrettyJson(v => !v);
                    }}
                    title="格式化 JSON 缩进"
                  >
                    <Code size={13} /> 格式化
                  </button>
                )}
                {displayedText && (
                  <button
                    type="button"
                    className="preview-chip"
                    onClick={() => {
                      void copy(displayedText).then(() => {
                        setCopiedText(true);
                        setTimeout(() => setCopiedText(false), 1200);
                      }).catch(() => {});
                    }}
                    title="复制当前预览正文"
                  >
                    {copiedText ? <Check size={13} /> : <Copy size={13} />} {copiedText ? '已复制' : '复制'}
                  </button>
                )}
              </div>
            )}
          </div>

          {pageCount > 1 && (
            <div className="file-preview-pagination">
              <IconButton
                label="预览上一页"
                disabled={page <= 1}
                onClick={() => {
                  onPin();
                  setPage(value => Math.max(1, value - 1));
                }}
              >
                <ArrowLeft size={14} />
              </IconButton>
              <form
                className="file-preview-page-jump"
                onSubmit={e => {
                  e.preventDefault();
                  commitPageJump();
                }}
              >
                <input
                  aria-label="跳转页码"
                  type="number"
                  min={1}
                  max={pageCount}
                  value={pageInput}
                  onChange={e => setPageInput(e.target.value)}
                  onBlur={commitPageJump}
                />
                <span>/ {pageCount}</span>
              </form>
              <IconButton
                label="预览下一页"
                disabled={page >= pageCount}
                onClick={() => {
                  onPin();
                  setPage(value => Math.min(pageCount, value + 1));
                }}
              >
                <ArrowRight size={14} />
              </IconButton>
            </div>
          )}
        </div>
      )}

      <div className="file-preview-body" ref={bodyRef} key={baseKey} onWheel={handleWheelZoom}>
        {error ? (
          <div className="file-preview-message" role="alert">
            <p>{error}</p>
            <Button size="small" onClick={() => setRetry(value => value + 1)}>
              重试预览
            </Button>
          </div>
        ) : !data ? (
          <div className="file-preview-message" role="status">
            <span className="file-preview-spinner" aria-hidden="true" />
            正在渲染 1:1 预览…
          </div>
        ) : data.kind === 'image' ? (
          <div
            className={`file-preview-image fit-${fitMode}${isPureImage ? ' is-raster' : ' is-document'}`}
          >
            <div className="preview-page-stage" style={imgStageStyle}>
              <img
                ref={stageImgRef}
                src={data.image}
                alt={`${entry.name} 第 ${data.page || 1} 页`}
                decoding="async"
                draggable={false}
                onLoad={e => {
                  const rect = e.currentTarget.getBoundingClientRect();
                  if (rect.width > 0 && rect.height > 0) setStageSize({ w: rect.width, h: rect.height });
                }}
              />
              {!!data.textSpans?.length && stageSize.h > 0 && (
                <TextLayer spans={data.textSpans} pageHeightPx={stageSize.h} />
              )}
            </div>
          </div>
        ) : data.kind === 'table' ? (
          data.rows?.length ? (
            sheetGrid ? (
              <SheetPreview rows={data.rows} grid={sheetGrid} scale={effectiveSheetScale} onPin={onPin}
                pastes={sheets[sheet] ?? noPastes} onPastes={updatePastes} />
            ) : (
              <div className="sheet-surface">
                <div className="sheet-scroll" tabIndex={0} role="region" aria-label="表格数据预览">
                  <table className="file-preview-table">
                    <thead>
                      <tr>
                        <th aria-label="行号">#</th>
                        {Array.from({ length: columns }, (_, index) => (
                            <th key={index}>{columnName(index)}</th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {data.rows.map((row, index) => (
                        <tr key={index}>
                          <th scope="row">{index + 1}</th>
                          {Array.from({ length: columns }, (_, column) => (
                            <td key={column}>{row[column] || ''}</td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            )
          ) : (
            <p className="file-preview-message">此工作表没有可预览的数据。</p>
          )
        ) : data.format === 'markdown' ? (
          <Suspense fallback={<pre className="file-preview-text">{data.text || ''}</pre>}>
            <LazyMarkdownView text={data.text || ''} />
          </Suspense>
        ) : data.richDoc?.length ? (
          <RichDocView blocks={data.richDoc} />
        ) : isHighlightable(data.language || ext) && displayedText ? (
          <CodePreview text={displayedText} language={data.language || ext} wrap={wrapText} />
        ) : (
          <pre className={`file-preview-text${wrapText ? '' : ' nowrap'}`}>
            {displayedText ||
              (data.pageCount
                ? '此页没有可预览的文字。'
                : data.pageCount === 0
                  ? '演示文稿没有幻灯片。'
                  : '此文件没有可预览的文字。')}
          </pre>
        )}
      </div>

      {/* Excel-style bottom sheet tabs for 1-click worksheet switching */}
      {mode === 'default' && (navigation?.sheets || data?.sheets) && (navigation?.sheets || data?.sheets)!.length > 1 && (
        <div className="file-preview-sheet-tabs" role="tablist" aria-label="Excel 工作表标签">
          {(navigation?.sheets || data?.sheets)!.map((name, index) => (
            <button
              key={index}
              type="button"
              role="tab"
              aria-selected={sheet === index}
              className={`sheet-tab ${sheet === index ? 'active' : ''}`}
              onClick={() => {
                onPin();
                  setLayoutNotice('');
                setSheet(index);
              }}
              title={name}
            >
                {name}{!!sheets[index]?.length && ' · 临时'}
            </button>
          ))}
        </div>
      )}

      <footer className="file-preview-footer">
        <span>
          {data?.truncated ? '内容已截取 · ' : ''}
          {hasPastes ? (mode === 'layout' ? '版式显示原文件，临时粘贴仅在表格中可见。' : '临时粘贴未写入原文件，关闭预览后清除。') : layoutNotice || data?.notice || '仅在本机预览'}
          {!pinned && ' · 图钉固定，Alt 或 Esc 退出'}
        </span>
        <Button
          appearance="subtle"
          size="small"
          icon={<ArrowSquareOut size={14} />}
          onClick={() => onOpen(entry)}
        >
          打开文件
        </Button>
      </footer>

      {!maximized &&
        (['start', 'end'] as const).map(corner => (
          <div
            key={corner}
            className={`file-preview-resize ${corner}`}
            role="separator"
            aria-label={`从${corner === 'start' ? '左上' : '右下'}角调整文件预览窗口大小`}
            aria-valuetext={`${Math.round(position.width)} × ${Math.round(position.height)} 像素`}
            title="拖动调整大小，方向键微调"
            tabIndex={0}
            onPointerDown={event => startDrag(event, corner)}
            onPointerMove={moveDrag}
            onPointerUp={endDrag}
            onPointerCancel={endDrag}
            onLostPointerCapture={endDrag}
            onKeyDown={event => {
              if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
              event.preventDefault();
              event.stopPropagation();
              onPin();
              const direction = corner === 'start' ? -1 : 1;
              changeSize(
                position.width + (event.key === 'ArrowRight' ? 20 : event.key === 'ArrowLeft' ? -20 : 0) * direction,
                position.height + (event.key === 'ArrowDown' ? 20 : event.key === 'ArrowUp' ? -20 : 0) * direction,
                corner,
              );
            }}
          />
        ))}
    </section>
  );
}
