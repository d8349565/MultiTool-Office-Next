"""用户主动触发的本地只读预览；不加载链接、宏或外部资源。"""
import atexit
import base64
from collections import OrderedDict
import csv
import ctypes
import io
import json
import posixpath
import re
import zipfile
import xml.etree.ElementTree as ET

from sheet_style import (
    SAFE_FONT,
    cell_format,
    cell_style,
    color as parse_color,
    format_value,
    on as xml_on,
    parse_styles,
    theme_colors,
)

MAX_FILE = 100 * 1024 * 1024
MAX_XML = 8 * 1024 * 1024
MAX_CHARS = 40_000
MAX_ROWS = 120
MAX_COLS = 24
TEXT_TYPES = {".txt", ".md", ".markdown", ".csv", ".tsv", ".json", ".xml", ".yaml", ".yml", ".log", ".ini", ".toml", ".rs", ".ts", ".tsx", ".js", ".jsx", ".css", ".html", ".htm", ".py", ".sql"}
IMAGE_TYPES = {".pdf", ".png", ".jpg", ".jpeg", ".bmp", ".tif", ".tiff", ".webp", ".gif"}
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
S = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
STRICT_P = "{http://purl.oclc.org/ooxml/presentationml/main}"
STRICT_A = "{http://purl.oclc.org/ooxml/drawingml/main}"
STRICT_R = "{http://purl.oclc.org/ooxml/officeDocument/relationships}"

# Open PDF document cache (serial worker) to make page flips instant.
_pdf_docs = OrderedDict()


def _close_cached_pdfs():
    while _pdf_docs:
        _, (doc, _) = _pdf_docs.popitem(last=False)
        try:
            doc.close()
        except Exception:
            pass


atexit.register(_close_cached_pdfs)


def xml_part(archive, name):
    info = archive.getinfo(name)
    if info.file_size > MAX_XML:
        raise ValueError("文档内部数据过大，请用原程序打开")
    with archive.open(info) as source:
        data = source.read(MAX_XML + 1)
    declarations = data.replace(b"\x00", b"").upper()
    if len(data) > MAX_XML or b"<!DOCTYPE" in declarations or b"<!ENTITY" in declarations:
        raise ValueError("文档包含不支持的 XML 声明或超出预览限制")
    return ET.fromstring(data)


def decode_text(data):
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        return data.decode("utf-16", errors="replace")
    if b"\x00" in data[:4096]:
        raise ValueError("文件不是可预览的文本，请用原程序打开")
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError as error:
        if error.reason == "unexpected end of data":
            return data.decode("utf-8-sig", errors="replace")
        return data.decode("gb18030", errors="replace")


def text_preview(path):
    with path.open("rb") as source:
        data = source.read(128 * 1024 + 1)
    text = decode_text(data[:128 * 1024])
    truncated = len(data) > 128 * 1024 or len(text) > MAX_CHARS
    text = text[:MAX_CHARS]
    if path.suffix.lower() in {".csv", ".tsv"}:
        # 不计算公式；只把单元格当作普通文字展示。
        reader = csv.reader(io.StringIO(text), delimiter="\t" if path.suffix.lower() == ".tsv" else ",")
        rows = []
        for row in reader:
            if len(rows) == MAX_ROWS:
                truncated = True
                break
            truncated |= len(row) > MAX_COLS or any(len(cell) > 400 for cell in row)
            rows.append([cell[:400] for cell in row[:MAX_COLS]])
        return dict(kind="table", rows=rows, truncated=truncated, notice="最多显示 120 行、24 列；单元格按文字展示。")
    return dict(kind="text", text=text, format="markdown" if path.suffix.lower() in {".md", ".markdown"} else "plain", truncated=truncated, notice="仅在本机读取；最多显示 40,000 个字符。")


def paragraph_text(element):
    return "".join(node.text or "" if node.tag == W + "t" else "\t" if node.tag == W + "tab" else "\n" if node.tag == W + "br" else "" for node in element.iter())


def _docx_runs(p_node):
    runs = []
    for child in p_node.iter(W + "r"):
        text = "".join(
            n.text or "" if n.tag == W + "t" else "\t" if n.tag == W + "tab" else "\n" if n.tag == W + "br" else ""
            for n in child
        )
        if not text:
            continue
        rpr = child.find(W + "rPr")
        style = {}
        if rpr is not None:
            if xml_on(rpr.find(W + "b")):
                style["b"] = 1
            if xml_on(rpr.find(W + "i")):
                style["i"] = 1
            u = rpr.find(W + "u")
            if u is not None and u.get(W + "val", "single") != "none":
                style["u"] = 1
            c = rpr.find(W + "color")
            if c is not None:
                val = c.get(W + "val", "")
                if re.fullmatch(r"[0-9A-Fa-f]{6}", val) and val.lower() != "000000":
                    style["c"] = "#" + val.lower()
            sz = rpr.find(W + "sz")
            if sz is not None:
                try:
                    pt = int(sz.get(W + "val", "0")) / 2.0
                    if 6 <= pt <= 72:
                        style["sz"] = pt
                except ValueError:
                    pass
        runs.append([text, style] if style else [text])
    return runs


def docx_preview(path):
    with zipfile.ZipFile(path) as archive:
        document = xml_part(archive, "word/document.xml")
    body = document.find(W + "body")
    parts = []
    rich_blocks = []
    rich_complete = True
    length = 0
    truncated = False
    for block in body if body is not None else []:
        if block.tag == W + "tbl":
            tbl_rows = []
            table_rows = block.findall(W + "tr")
            if len(table_rows) > 120:
                rich_complete = False
            for row in table_rows[:120]:
                cells = []
                row_cells = row.findall(W + "tc")
                if len(row_cells) > 24:
                    rich_complete = False
                for cell in row_cells[:24]:
                    paragraphs = [paragraph_text(p) for p in cell.findall(W + "p")]
                    txt = "\n".join(paragraphs)
                    if len(txt) > 400 or "".join(paragraphs) != paragraph_text(cell):
                        rich_complete = False
                    shd = cell.find(f"{W}tcPr/{W}shd")
                    fill = shd.get(W + "fill", "") if shd is not None else ""
                    bg = "#" + fill.lower() if re.fullmatch(r"[0-9A-Fa-f]{6}", fill) and fill.lower() not in {"ffffff", "auto"} else None
                    cells.append({"t": txt[:400], **({"bg": bg} if bg else {})})
                tbl_rows.append(cells)
            table_text = [[paragraph_text(cell) for cell in row.findall(W + "tc")] for row in table_rows]
            value = "\n".join(" | ".join(row) for row in table_text)
            if "".join("".join(row) for row in table_text) != paragraph_text(block):
                # A content control can wrap an entire row or cell.
                value = paragraph_text(block)
                rich_complete = False
            if len(rich_blocks) < 250 and tbl_rows:
                rich_blocks.append({"type": "table", "rows": tbl_rows})
            elif value:
                rich_complete = False
        elif block.tag == W + "p":
            value = paragraph_text(block)
            if len(rich_blocks) < 250:
                ppr = block.find(W + "pPr")
                pstyle = ppr.find(W + "pStyle").get(W + "val", "") if ppr is not None and ppr.find(W + "pStyle") is not None else ""
                jc = ppr.find(W + "jc").get(W + "val", "") if ppr is not None and ppr.find(W + "jc") is not None else ""
                align = {"center": "center", "right": "right", "both": "justify"}.get(jc)
                level = 0
                m = re.search(r"^(?:Heading|标题)(\d)$", pstyle, re.I)
                if m:
                    level = int(m.group(1))
                runs = _docx_runs(block)
                if runs or value:
                    if "".join(run[0] for run in runs) != value:
                        runs = [[value]]
                    item = {"type": "p", "runs": runs}
                    if level:
                        item["h"] = level
                    if align:
                        item["a"] = align
                    rich_blocks.append(item)
            elif value:
                rich_complete = False
        else:
            value = paragraph_text(block)
            if value:
                rich_complete = False
        if length + len(value) + 1 > MAX_CHARS:
            parts.append(value[:max(0, MAX_CHARS - length)])
            truncated = True
            break
        parts.append(value)
        length += len(value) + 1
    result = dict(kind="text", text="\n".join(parts), format="plain", truncated=truncated, notice="文档正文预览；不还原分页、图表和复杂排版。")
    # Never let the optional styled view hide text available in the plain view.
    if rich_blocks and rich_complete and not truncated:
        result["richDoc"] = rich_blocks
    return result


def slide_preview(page, count, paragraphs):
    parts = []
    remaining = MAX_CHARS
    truncated = count > 10000
    for paragraph in paragraphs:
        paragraph = paragraph.strip()
        if not paragraph:
            continue
        remaining -= 2 if parts else 0
        if len(paragraph) > remaining:
            if remaining > 0:
                parts.append(paragraph[:remaining])
            truncated = True
            break
        parts.append(paragraph)
        remaining -= len(paragraph)
    return dict(kind="text", text="\n\n".join(parts), format="plain", page=page, pageCount=min(count, 10000),
                truncated=truncated, notice="仅显示幻灯片文字；图片、图表与原排版请用原程序查看。")


def pptx_preview(path, page):
    try:
        with zipfile.ZipFile(path) as archive:
            presentation = xml_part(archive, "ppt/presentation.xml")
            if presentation.tag not in {P + "presentation", STRICT_P + "presentation"}:
                raise ValueError("演示文稿内容无效")
            slide_list = next((node for node in presentation if node.tag in {P + "sldIdLst", STRICT_P + "sldIdLst"}), ())
            slides = [node.get(R + "id") or node.get(STRICT_R + "id") for node in slide_list
                      if node.tag in {P + "sldId", STRICT_P + "sldId"}]
            if not slides:
                return slide_preview(page, 0, ())
            if not 1 <= page <= min(10000, len(slides)):
                raise ValueError("幻灯片不存在或超出预览范围")
            rel = next((node for node in xml_part(archive, "ppt/_rels/presentation.xml.rels")
                        if slides[page - 1] and node.get("Id") == slides[page - 1]), None)
            if rel is None or rel.get("TargetMode") == "External" or not rel.get("Type", "").endswith("/slide"):
                raise ValueError("无法读取演示文稿内的幻灯片；不会加载外部内容")
            target = rel.get("Target", "")
            target = posixpath.normpath(target.lstrip("/") if target.startswith("/") else "ppt/" + target)
            if not target.startswith("ppt/") or "\\" in target:
                raise ValueError("幻灯片路径无效")
            slide = xml_part(archive, target)
            if slide.tag not in {P + "sld", STRICT_P + "sld"}:
                raise ValueError("幻灯片内容无效")
    except (zipfile.BadZipFile, KeyError, ET.ParseError) as error:
        raise ValueError("PPTX 文件无法读取，可能已加密或损坏，请用原程序打开") from error
    text = ("".join(node.text or "" if node.tag in {A + "t", STRICT_A + "t"} else
                    "\n" if node.tag in {A + "br", STRICT_A + "br"} else "" for node in paragraph.iter())
            for paragraph in slide.iter() if paragraph.tag in {A + "p", STRICT_A + "p"})
    return slide_preview(page, len(slides), text)


def _xls_colour(book, index):
    if index is None or index in (0x40, 0x41, 0x7FFF):
        return None
    rgb = book.colour_map.get(index)
    if not rgb:
        return None
    return f"#{rgb[0]:02x}{rgb[1]:02x}{rgb[2]:02x}"


_XLS_BORDERS = {
    1: (1, "solid"),
    2: (2, "solid"),
    3: (1, "dashed"),
    4: (1, "dotted"),
    5: (3, "solid"),
    6: (3, "double"),
    7: (1, "dotted"),
    8: (2, "dashed"),
    9: (1, "dashed"),
    10: (2, "dashed"),
    11: (1, "dashed"),
    12: (2, "dashed"),
    13: (2, "dashed"),
}


def xls_preview(path, sheet, max_rows=MAX_ROWS, max_cols=MAX_COLS):
    import xlrd

    def value_of(cell, datemode, fmt_str=None):
        if cell.ctype == xlrd.XL_CELL_DATE:
            if fmt_str and fmt_str.lower() != "general":
                text, tint = format_value(repr(cell.value), fmt_str, datemode == 1)
                return text, tint
            try:
                date = xlrd.xldate_as_datetime(cell.value, datemode)
                if 0 <= cell.value < 1:
                    return date.time().isoformat(), None
                return (date.isoformat(sep=" ") if date != date.replace(hour=0, minute=0, second=0, microsecond=0) else date.date().isoformat()), None
            except (OverflowError, ValueError):
                return format(cell.value, ".15g"), None
        if cell.ctype == xlrd.XL_CELL_NUMBER:
            if fmt_str and fmt_str.lower() != "general":
                return format_value(repr(cell.value), fmt_str, datemode == 1)
            return format(cell.value, ".15g"), None
        if cell.ctype == xlrd.XL_CELL_BOOLEAN:
            return ("TRUE" if cell.value else "FALSE"), None
        if cell.ctype == xlrd.XL_CELL_ERROR:
            return xlrd.error_text_from_code.get(cell.value, "#ERROR!"), None
        return str(cell.value), None

    formatted = True
    try:
        book = xlrd.open_workbook(str(path), on_demand=True, ragged_rows=True, use_mmap=False, formatting_info=True)
    except (xlrd.XLRDError, NotImplementedError, ValueError):
        formatted = False
        try:
            book = xlrd.open_workbook(str(path), on_demand=True, ragged_rows=True, use_mmap=False)
        except xlrd.XLRDError as error:
            raise ValueError("XLS 文件无法读取，可能已加密或损坏，请用原程序打开") from error

    try:
        names = book.sheet_names()
        if not 0 <= sheet < min(32, len(names)):
            raise ValueError("工作表不存在或超过预览范围")
        worksheet = book.sheet_by_index(sheet)
        truncated = len(names) > 32 or worksheet.nrows > max_rows or worksheet.ncols > max_cols
        rows, ids, heights = [], [], []
        style_list, style_index, style_cache = [{}], {"{}": 0}, {}
        remaining = max(MAX_CHARS, max_rows * 200)
        base_size = 11.0
        base_font = None
        if formatted and book.font_list:
            f0 = book.font_list[0]
            base_size = round(f0.height / 20.0, 1) if f0.height else 11.0
            if f0.name and SAFE_FONT.fullmatch(f0.name.strip()):
                base_font = f0.name.strip()

        def xls_style_id(xf_index, ctype, override):
            if not formatted or xf_index is None or not (0 <= xf_index < len(book.xf_list)):
                return 0
            key = (xf_index, ctype, override)
            if key in style_cache:
                return style_cache[key]
            xf = book.xf_list[xf_index]
            css = {}
            font = book.font_list[xf.font_index] if 0 <= xf.font_index < len(book.font_list) else None
            if font is not None:
                if font.bold or font.weight >= 700:
                    css["b"] = 1
                if font.italic:
                    css["i"] = 1
                if font.underlined:
                    css["u"] = 1
                if font.struck_out:
                    css["s"] = 1
                pt = round(font.height / 20.0, 1) if font.height else base_size
                if 1 <= pt <= 72 and pt != base_size:
                    css["sz"] = pt
                if font.name and SAFE_FONT.fullmatch(font.name.strip()) and font.name.strip() != base_font:
                    css["ff"] = font.name.strip()
                fc = _xls_colour(book, font.colour_index)
                if fc and fc != "#000000":
                    css["c"] = fc
            if xf.background.fill_pattern == 1:
                bg = _xls_colour(book, xf.background.pattern_colour_index)
                if bg and bg != "#ffffff":
                    css["bg"] = bg
            for side, line_style, col_idx in (
                ("bl", xf.border.left_line_style, xf.border.left_colour_index),
                ("br", xf.border.right_line_style, xf.border.right_colour_index),
                ("bt", xf.border.top_line_style, xf.border.top_colour_index),
                ("bb", xf.border.bottom_line_style, xf.border.bottom_colour_index),
            ):
                b = _XLS_BORDERS.get(line_style)
                if b:
                    css[side] = [b[0], b[1], _xls_colour(book, col_idx) or "#000000"]
            h_map = {1: "left", 2: "center", 3: "right", 5: "justify", 6: "center", 7: "center"}
            h = h_map.get(xf.alignment.hor_align)
            if h is None:
                if ctype in (xlrd.XL_CELL_NUMBER, xlrd.XL_CELL_DATE):
                    h = "right"
                elif ctype in (xlrd.XL_CELL_BOOLEAN, xlrd.XL_CELL_ERROR):
                    h = "center"
            if h:
                css["h"] = h
            v_map = {0: "top", 1: "middle", 2: "bottom"}
            v = v_map.get(xf.alignment.vert_align)
            if v:
                css["v"] = v
            if xf.alignment.text_wrapped:
                css["w"] = 1
            if xf.alignment.shrink_to_fit:
                css["sh"] = 1
            if 0 < xf.alignment.indent_level <= 15:
                css["ind"] = xf.alignment.indent_level
            if override:
                css["c"] = override
            token = json.dumps(css, sort_keys=True, separators=(",", ":"))
            if token not in style_index:
                style_index[token] = len(style_list)
                style_list.append(css)
            style_cache[key] = style_index[token]
            return style_cache[key]

        row_limit = min(max_rows, worksheet.nrows)
        for row_index in range(row_limit):
            row, styled = [], []
            col_limit = min(max_cols, worksheet.row_len(row_index))
            for column in range(col_limit):
                cell = worksheet.cell(row_index, column)
                fmt_str = None
                if formatted and cell.xf_index is not None and 0 <= cell.xf_index < len(book.xf_list):
                    fmt = book.format_map.get(book.xf_list[cell.xf_index].format_key)
                    if fmt is not None:
                        fmt_str = fmt.format_str
                value, override = value_of(cell, book.datemode, fmt_str)
                limit = min(400, remaining)
                truncated |= len(value) > limit
                row.append(value[:limit])
                styled.append(xls_style_id(cell.xf_index, cell.ctype, override))
                remaining -= len(row[-1])
            rows.append(row)
            ids.append(styled)
            if formatted and row_index in worksheet.rowinfo_map:
                ri = worksheet.rowinfo_map[row_index]
                if ri.hidden:
                    heights.append(-1)
                elif ri.height and ri.height > 0:
                    heights.append(min(800, round(ri.height / 20.0 * 4 / 3, 1)))
                else:
                    heights.append(0)
            else:
                heights.append(0)
            if not remaining and row_index + 1 < worksheet.nrows:
                truncated = True
                break

        result = dict(
            kind="table",
            rows=rows,
            sheets=names[:32],
            sheet=sheet,
            truncated=truncated,
            supportsLayoutMode=True,
            notice=f"最多显示 {max_rows} 行、{max_cols} 列；已按 XLS 原单元格样式与数字格式还原。",
        )
        if formatted and rows:
            merges = []
            for rlo, rhi, clo, chi in getattr(worksheet, "merged_cells", [])[:2000]:
                if rlo >= max_rows or clo >= max_cols:
                    continue
                bottom = min(rhi - 1, max_rows - 1)
                right = min(chi - 1, max_cols - 1)
                if (bottom, right) != (rlo, clo) and bottom >= rlo and right >= clo:
                    merges.append([rlo, clo, bottom, right])
            row_count = max(len(rows), max((m[2] + 1 for m in merges), default=0))
            columns = max(max((len(r) for r in rows), default=0), max((m[3] + 1 for m in merges), default=0))
            while len(rows) < row_count:
                rows.append([])
                ids.append([])
                heights.append(0)
            for row, styled in zip(rows, ids):
                row.extend([""] * (columns - len(row)))
                styled.extend([0] * (columns - len(styled)))
            default_col = round((getattr(worksheet, "standardwidth", None) or 8.43) * 7)
            col_widths = [default_col] * columns
            for idx in range(columns):
                ci = worksheet.colinfo_map.get(idx)
                if ci is not None:
                    if ci.hidden or ci.width <= 0:
                        col_widths[idx] = 0
                    else:
                        col_widths[idx] = min(600, max(8, round(ci.width / 256.0 * 7)))
            default_height = round((getattr(worksheet, "default_row_height", 300) or 300) / 20.0 * 4 / 3, 1)
            freeze_rows = getattr(worksheet, "horz_split_pos", 0) or 0
            freeze_cols = getattr(worksheet, "vert_split_pos", 0) or 0
            grid = dict(
                styles=style_list,
                cells=ids,
                cols=col_widths,
                rowHeights=heights,
                rowHeight=default_height if default_height > 0 else 20,
                merges=merges,
                gridlines=bool(getattr(worksheet, "show_grid_lines", 1)),
                baseSize=base_size,
            )
            if base_font:
                grid["baseFont"] = base_font
            if freeze_rows > 0 or freeze_cols > 0:
                grid["freeze"] = [min(freeze_rows, 20), min(freeze_cols, 10)]
            result["grid"] = grid
        return result
    finally:
        book.release_resources()


def column_index(reference):
    value = 0
    for character in reference.upper():
        if not "A" <= character <= "Z":
            break
        value = value * 26 + ord(character) - ord("A") + 1
    return value - 1


def shared_string(node):
    # 只取正文与富文本片段；拼音注音（rPh）不属于单元格显示内容。
    parts = []
    for child in node:
        if child.tag == S + "t":
            parts.append(child.text or "")
        elif child.tag == S + "r":
            parts.extend(text.text or "" for text in child.findall(S + "t"))
    return "".join(parts)


def shared_string_runs(node, theme):
    """If an <si> contains multiple styled <r> runs, return compact [[text, style], ...], else None."""
    r_nodes = [child for child in node if child.tag == S + "r"]
    if len(r_nodes) < 2:
        return None
    runs = []
    has_style = False
    for r_node in r_nodes[:24]:
        text = "".join(t.text or "" for t in r_node.findall(S + "t"))
        if not text:
            continue
        rpr = r_node.find(S + "rPr")
        style = {}
        if rpr is not None:
            if xml_on(rpr.find(S + "b")):
                style["b"] = 1
            if xml_on(rpr.find(S + "i")):
                style["i"] = 1
            u = rpr.find(S + "u")
            if u is not None and u.get("val", "single") != "none":
                style["u"] = 1
            if xml_on(rpr.find(S + "strike")):
                style["s"] = 1
            c = parse_color(rpr.find(S + "color"), theme)
            if c:
                style["c"] = c
            sz = rpr.find(S + "sz")
            if sz is not None:
                try:
                    pt = float(sz.get("val", "0"))
                    if 1 <= pt <= 72:
                        style["sz"] = pt
                except ValueError:
                    pass
        if style:
            has_style = True
            runs.append([text, style])
        else:
            runs.append([text])
    return runs if has_style else None


def load_styles(archive, names):
    """样式损坏时退回无样式预览，不影响取值。"""
    if "xl/styles.xml" not in names:
        return dict(xfs=[], formats={}, size=11.0, font=None), []
    theme = []
    try:
        if "xl/theme/theme1.xml" in names:
            theme = theme_colors(xml_part(archive, "xl/theme/theme1.xml"))
        return parse_styles(xml_part(archive, "xl/styles.xml"), theme), theme
    except (ET.ParseError, ValueError, KeyError):
        return dict(xfs=[], formats={}, size=11.0, font=None), []


def cell_reference(reference):
    match = re.fullmatch(r"([A-Za-z]{1,3})(\d{1,7})", reference or "")
    return (int(match.group(2)) - 1, column_index(match.group(1))) if match else None


def column_widths(worksheet, count):
    """Excel 列宽（字符）换算成像素：width * 7；默认 64px。"""
    properties = worksheet.find(S + "sheetFormatPr")
    try:
        default = float(properties.get("defaultColWidth")) * 7 if properties is not None and properties.get("defaultColWidth") else 64
    except ValueError:
        default = 64
    widths = [round(default)] * count
    for node in worksheet.iterfind(f"{S}cols/{S}col"):
        try:
            first, last, width = int(node.get("min")) - 1, int(node.get("max")) - 1, float(node.get("width", "0"))
        except (TypeError, ValueError):
            continue
        pixels = 0 if node.get("hidden") in {"1", "true"} or width <= 0 else min(600, max(8, round(width * 7)))
        for index in range(max(first, 0), min(last, count - 1) + 1):
            widths[index] = pixels
    return widths


def merged_ranges(worksheet, row_count, column_count):
    merges = []
    for node in list(worksheet.iterfind(f"{S}mergeCells/{S}mergeCell"))[:2000]:
        start, _, end = node.get("ref", "").partition(":")
        first, last = cell_reference(start), cell_reference(end)
        if not first or not last or first[0] >= row_count or first[1] >= column_count:
            continue
        top, left = min(first[0], last[0]), min(first[1], last[1])
        bottom, right = min(max(first[0], last[0]), row_count - 1), min(max(first[1], last[1]), column_count - 1)
        if (bottom, right) != (top, left):
            merges.append([top, left, bottom, right])
    return merges


def xlsx_preview(path, sheet, max_rows=MAX_ROWS, max_cols=MAX_COLS):
    with zipfile.ZipFile(path) as archive:
        book = xml_part(archive, "xl/workbook.xml")
        sheet_list = book.find(S + "sheets")
        sheets = list(sheet_list) if sheet_list is not None else []
        if not sheets or not 0 <= sheet < min(32, len(sheets)):
            raise ValueError("工作表不存在或超过预览范围")
        relationships = {node.get("Id"): node for node in xml_part(archive, "xl/_rels/workbook.xml.rels")}
        relationship = relationships.get(sheets[sheet].get(R + "id"))
        if relationship is None or relationship.get("TargetMode") == "External":
            raise ValueError("不加载外部工作表")
        target = relationship.get("Target", "")
        target = posixpath.normpath(target.lstrip("/") if target.startswith("/") else "xl/" + target)
        if not target.startswith("xl/") or "\\" in target:
            raise ValueError("工作表路径无效")
        names = set(archive.namelist())
        styles, theme = load_styles(archive, names)
        strings = []
        rich_strings = {}
        if "xl/sharedStrings.xml" in names:
            for idx, node in enumerate(xml_part(archive, "xl/sharedStrings.xml")):
                strings.append(shared_string(node))
                runs = shared_string_runs(node, theme)
                if runs:
                    rich_strings[idx] = runs
        properties = book.find(S + "workbookPr")
        date1904 = properties is not None and properties.get("date1904") in {"1", "true"}
        worksheet = xml_part(archive, target)
        has_visuals = (
            worksheet.find(S + "drawing") is not None
            or worksheet.find(S + "conditionalFormatting") is not None
            or any(n.startswith(("xl/charts/", "xl/drawings/")) for n in names)
        )
    rows, ids, heights = [], [], []
    formulas = {}
    rich_cells = {}
    style_list, style_index, style_cache = [{}], {"{}": 0}, {}

    def style_id(xf, cls, override):
        key = (xf, cls, override)
        if key not in style_cache:
            token = json.dumps(cell_style(styles, xf, cls, override), sort_keys=True, separators=(",", ":"))
            if token not in style_index:
                style_index[token] = len(style_list)
                style_list.append(json.loads(token))
            style_cache[key] = style_index[token]
        return style_cache[key]

    char_budget = max(MAX_CHARS, max_rows * 240)
    length = 0
    truncated = len(sheets) > 32
    for row in worksheet.iter(S + "row"):
        number = int(row.get("r")) if row.get("r", "").isdigit() else len(rows) + 1
        if number > max_rows or length >= char_budget:
            truncated = True
            break
        if number <= len(rows):
            continue
        while len(rows) < number - 1:
            rows.append([])
            ids.append([])
            heights.append(0)
        values, styled = [], []
        row_idx = number - 1
        for cell in row.findall(S + "c"):
            column = column_index(cell.get("r", ""))
            if column < 0:
                column = len(values)
            if column >= max_cols:
                truncated = True
                continue
            while len(values) <= column:
                values.append("")
                styled.append(0)
            kind = cell.get("t")
            value = cell.findtext(S + "v", "")
            has_cached_value = bool(value) or (kind == "str" and cell.find(S + "v") is not None)
            try:
                xf = int(cell.get("s", "0"))
            except ValueError:
                xf = 0
            override = None
            if kind == "s":
                index = int(value) if value else -1
                value = strings[index] if 0 <= index < len(strings) else ""
                if index in rich_strings and len(rich_cells) < 1000:
                    rich_cells[f"{row_idx},{column}"] = rich_strings[index]
            elif kind == "inlineStr":
                value = "".join(node.text or "" for node in cell.iter(S + "t"))
            elif kind == "b":
                value = "TRUE" if value == "1" else "FALSE"
            elif kind in {None, "n"} and value:
                value, override = format_value(value, cell_format(styles, xf), date1904)
            f_node = cell.find(S + "f")
            if f_node is not None:
                f_text = f_node.text or ""
                if f_text and len(formulas) < 2000:
                    formulas[f"{row_idx},{column}"] = "=" + f_text[:300]
                if not has_cached_value and not value:
                    value = "=" + f_text
            limit = min(400, max(0, char_budget - length))
            truncated |= len(value) > limit
            values[column] = value[:limit]
            styled[column] = style_id(xf, "c" if kind in {"b", "e"} else "t" if kind in {"s", "str", "inlineStr", "d"} else "n", override)
            length += len(values[column])
        rows.append(values)
        ids.append(styled)
        try:
            height = round(float(row.get("ht", "0")) * 4 / 3, 1)
        except ValueError:
            height = 0
        heights.append(-1 if row.get("hidden") in {"1", "true"} else min(height, 800) if height > 0 else 0)
    result = dict(
        kind="table",
        rows=rows,
        sheets=[node.get("name", "工作表") for node in sheets[:32]],
        sheet=sheet,
        truncated=truncated,
        supportsLayoutMode=True,
        hasVisuals=has_visuals,
        notice=f"最多显示 {max_rows} 行、{max_cols} 列；按单元格样式与数字格式还原，可切换“原样版式”查看图表与打印分页。",
    )
    if rows:
        merges = merged_ranges(worksheet, max_rows, max_cols)
        row_count = max(len(rows), max((merge[2] + 1 for merge in merges), default=0))
        columns = max(max(len(row) for row in rows), max((merge[3] + 1 for merge in merges), default=0))
        while len(rows) < row_count:
            rows.append([])
            ids.append([])
            heights.append(0)
        for row, styled in zip(rows, ids):
            row.extend([""] * (columns - len(row)))
            styled.extend([0] * (columns - len(styled)))
        view = worksheet.find(f"{S}sheetViews/{S}sheetView")
        pane = view.find(S + "pane") if view is not None else None
        freeze = None
        if pane is not None and pane.get("state") in {"frozen", "frozenSplit"}:
            try:
                fy = int(float(pane.get("ySplit", "0")))
                fx = int(float(pane.get("xSplit", "0")))
                if fy > 0 or fx > 0:
                    freeze = [min(fy, 20), min(fx, 10)]
            except ValueError:
                pass
        properties = worksheet.find(S + "sheetFormatPr")
        try:
            default_height = round(float(properties.get("defaultRowHeight")) * 4 / 3, 1) if properties is not None and properties.get("defaultRowHeight") else 20
        except ValueError:
            default_height = 20
        grid = dict(
            styles=style_list, cells=ids, cols=column_widths(worksheet, columns), rowHeights=heights, rowHeight=default_height,
            merges=merges, gridlines=not (view is not None and view.get("showGridLines") in {"0", "false"}),
            baseSize=styles["size"],
        )
        if styles.get("font"):
            grid["baseFont"] = styles["font"]
        if freeze:
            grid["freeze"] = freeze
        if formulas:
            grid["formulas"] = formulas
        if rich_cells:
            grid["richCells"] = rich_cells
        result["grid"] = grid
    return result


def _extract_pdf_text_spans(page, width_px, height_px):
    """Extract normalized [x, y, w, h, text] spans from a pypdfium2 page for 1:1 text selection."""
    import pypdfium2.raw as raw

    spans = []
    textpage = None
    try:
        textpage = page.get_textpage()
        chars = textpage.count_chars()
        if not 0 < chars <= 30_000:
            return spans
        rect_count = min(raw.FPDFText_CountRects(textpage, 0, chars), 1200)
        w_f, h_f = float(max(1, width_px)), float(max(1, height_px))
        l, t, r, b = ctypes.c_double(), ctypes.c_double(), ctypes.c_double(), ctypes.c_double()
        dx0, dy0, dx1, dy1 = ctypes.c_int(), ctypes.c_int(), ctypes.c_int(), ctypes.c_int()
        for i in range(rect_count):
            if not raw.FPDFText_GetRect(textpage, i, ctypes.byref(l), ctypes.byref(t), ctypes.byref(r), ctypes.byref(b)):
                continue
            needed = raw.FPDFText_GetBoundedText(textpage, l.value, t.value, r.value, b.value, None, 0)
            if needed <= 0 or needed > 4096:
                continue
            buf = (ctypes.c_ushort * needed)()
            written = raw.FPDFText_GetBoundedText(textpage, l.value, t.value, r.value, b.value, buf, needed)
            if written <= 0:
                continue
            text = ctypes.wstring_at(buf, written).rstrip("\x00")
            if not text.strip():
                continue
            raw.FPDF_PageToDevice(page, 0, 0, width_px, height_px, 0, l.value, t.value, ctypes.byref(dx0), ctypes.byref(dy0))
            raw.FPDF_PageToDevice(page, 0, 0, width_px, height_px, 0, r.value, b.value, ctypes.byref(dx1), ctypes.byref(dy1))
            x0 = max(0.0, min(1.0, min(dx0.value, dx1.value) / w_f))
            y0 = max(0.0, min(1.0, min(dy0.value, dy1.value) / h_f))
            x1 = max(0.0, min(1.0, max(dx0.value, dx1.value) / w_f))
            y1 = max(0.0, min(1.0, max(dy0.value, dy1.value) / h_f))
            sw, sh = x1 - x0, y1 - y0
            if sw >= 0.001 and sh >= 0.001:
                spans.append([round(x0, 4), round(y0, 4), round(sw, 4), round(sh, 4), text])
    except Exception:
        pass
    finally:
        if textpage is not None:
            try:
                textpage.close()
            except Exception:
                pass
    return spans


def _open_cached_pdf(source):
    import pypdfium2 as pdfium

    if isinstance(source, bytes):
        key = ("bytes", id(source), len(source))
    else:
        st = source.stat()
        key = ("path", str(source.resolve()), st.st_size, st.st_mtime_ns)
    if key in _pdf_docs:
        doc, _holder = _pdf_docs.pop(key)
        _pdf_docs[key] = (doc, _holder)
        return doc
    if isinstance(source, bytes):
        holder = source
    else:
        holder = source.read_bytes()
    doc = pdfium.PdfDocument(holder)
    while len(_pdf_docs) >= 4:
        _, (old_doc, _) = _pdf_docs.popitem(last=False)
        try:
            old_doc.close()
        except Exception:
            pass
    _pdf_docs[key] = (doc, holder)
    return doc


def _preview_image_url(image):
    # Rust reads at most 8,000,000 bytes per JSON line, including Base64 and text.
    # Keep lossless output whenever possible and compress only oversized pages.
    output = io.BytesIO()
    image.save(output, format="PNG", compress_level=1)
    mime = "png"
    byte_limit = 5_500_000
    if output.tell() > byte_limit:
        mime = "jpeg"
        for quality in (92, 80, 65, 45):
            output = io.BytesIO()
            image.save(output, format="JPEG", quality=quality)
            if output.tell() <= byte_limit:
                break
        else:
            # Even incompressible RGB data fits the budget at the old thumbnail size.
            image.thumbnail((1280, 1280))
            mime = "png"
            output = io.BytesIO()
            image.save(output, format="PNG", compress_level=1)
    return f"data:image/{mime};base64," + base64.b64encode(output.getbuffer()).decode("ascii")


def image_preview(path, page, images, dpi=160):
    dpi = max(96, min(300, int(dpi or 160)))
    is_pdf = isinstance(path, bytes) or path.suffix.lower() == ".pdf"
    if is_pdf:
        doc = _open_cached_pdf(path)
        count = len(doc)
        if not 1 <= page <= count:
            raise ValueError("所选页不在文件中")
        pdf_page = doc.get_page(page - 1)
        try:
            pt_w = max(1.0, float(pdf_page.get_width()))
            pt_h = max(1.0, float(pdf_page.get_height()))
            scale = dpi / 72.0
            max_dim = 2600.0
            if pt_w * scale > max_dim or pt_h * scale > max_dim:
                scale = min(scale, max_dim / max(pt_w, pt_h))
            max_pixels = 9_000_000.0
            if pt_w * pt_h * scale * scale > max_pixels:
                scale = min(scale, (max_pixels / (pt_w * pt_h)) ** 0.5)
            bitmap = pdf_page.render(scale=scale)
            try:
                pil_img = bitmap.to_pil()
                if pil_img.mode != "RGB":
                    converted = pil_img.convert("RGB")
                    pil_img.close()
                    pil_img = converted
                try:
                    image_url = _preview_image_url(pil_img)
                    width_px, height_px = pil_img.size
                    spans = _extract_pdf_text_spans(pdf_page, width_px, height_px)
                    if len(image_url) + len(json.dumps(spans, ensure_ascii=False).encode("utf-8")) > 7_990_000:
                        spans = []
                finally:
                    pil_img.close()
            finally:
                bitmap.close()
            return dict(
                kind="image",
                image=image_url,
                page=page,
                pageCount=count,
                width=width_px,
                height=height_px,
                dpi=width_px * 72 / pt_w,
                textSpans=spans,
                truncated=False,
                notice="本机高清 1:1 渲染 · 支持缩放与划词复制。",
            )
        finally:
            pdf_page.close()

    metadata = {}
    pages = images(path, str(page), dpi, set(), metadata=metadata)
    try:
        number, image = next(pages)
        try:
            image.thumbnail((2400, 2400))
            image_url = _preview_image_url(image)
            width_px, height_px = image.size
            return dict(
                kind="image",
                image=image_url,
                page=number,
                pageCount=metadata["pageCount"],
                width=width_px,
                height=height_px,
                truncated=False,
                notice="仅在本机渲染当前页面。",
            )
        finally:
            image.close()
    finally:
        pages.close()


def preview_file(path, page, sheet, images, *, dpi=160, mode="default", max_rows=MAX_ROWS, max_cols=MAX_COLS):
    if not path.is_file() or path.stat().st_size > MAX_FILE:
        raise ValueError("文件不存在或超过 100 MB 预览限制，请用原程序打开")
    extension = path.suffix.lower()
    if extension in TEXT_TYPES:
        return text_preview(path)
    if extension in {".docx", ".ppt", ".pptx"}:
        from office_render import RenderUnavailable, rendered_preview
        try:
            return rendered_preview(path, page, images, dpi=dpi)
        except RenderUnavailable as error:
            notice = str(error)
        if extension == ".docx":
            result = docx_preview(path)
        elif extension == ".pptx":
            result = pptx_preview(path, page)
        else:
            from ppt_text import slide_text
            count, text = slide_text(path, page, MAX_FILE, MAX_CHARS + 1)
            result = slide_preview(page, count, text)
        result["notice"] = notice + "；可用原程序查看完整排版。"
        return result
    if extension in {".xlsx", ".xls"}:
        if mode == "layout":
            from office_render import RenderUnavailable, rendered_preview
            try:
                res = rendered_preview(path, page, images, dpi=dpi)
                res["supportsLayoutMode"] = True
                res["notice"] = "本机 1:1 Excel 打印版式 · 保留图表、条件格式与分页。"
                return res
            except RenderUnavailable as error:
                fallback = xlsx_preview(path, sheet, max_rows=max_rows, max_cols=max_cols) if extension == ".xlsx" else xls_preview(path, sheet, max_rows=max_rows, max_cols=max_cols)
                fallback["notice"] = str(error) + "；已回退表格视图。"
                return fallback
        if extension == ".xlsx":
            return xlsx_preview(path, sheet, max_rows=max_rows, max_cols=max_cols)
        return xls_preview(path, sheet, max_rows=max_rows, max_cols=max_cols)
    if extension in IMAGE_TYPES:
        return image_preview(path, page, images, dpi=dpi)
    raise ValueError("此格式暂不支持内容预览，请用原程序打开")
