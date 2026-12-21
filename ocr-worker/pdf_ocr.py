"""Page preparation for OCR and its region editor. No source PDF is rewritten."""
import ctypes
import math
import time
import unicodedata
from typing import NamedTuple


class TextPage(NamedTuple):
    lines: list
    rotation: int  # Additional counterclockwise correction after the PDF's /Rotate.


def text_layout(page, scale):
    """Accept simple visible text only. Scans, overlays and complex layouts use pixels."""
    import pypdfium2.raw as pdf
    if pdf.FPDFPage_GetAnnotCount(page) or not 0 < pdf.FPDFPage_CountObjects(page) <= 3000:
        return None
    left, bottom, right, top = page.get_bbox()
    width, height = right - left, top - bottom
    angle = None
    items = []
    for obj in page.get_objects(max_depth=1):
        # Even an unfilled path can mask text with a wide stroke.
        if obj.type != pdf.FPDF_PAGEOBJ_TEXT or pdf.FPDFTextObj_GetTextRenderMode(obj) != 0:
            return None
        rgba = [ctypes.c_uint() for _ in range(4)]
        if not pdf.FPDFPageObj_GetFillColor(obj, *rgba) or rgba[3].value != 255 or min(c.value for c in rgba[:3]) > 200:
            return None
        clip = pdf.FPDFPageObj_GetClipPath(obj)
        if clip and pdf.FPDFClipPath_CountPaths(clip) > 0:
            return None
        m = obj.get_matrix()
        direction = math.degrees(math.atan2(m.b, m.a))
        quarter = round(direction / 90)
        if (abs(direction - 90*quarter) > 0.1 or m.a*m.d <= m.b*m.c
                or abs(m.a*m.c + m.b*m.d) > 0.001):
            return None
        if angle is None:
            angle = quarter % 4
        if angle != quarter % 4:
            return None
        x0, y0, x1, y1 = obj.get_bounds()
        if not (left <= x0 < x1 <= right and bottom <= y0 < y1 <= top):
            return None
        # Convert bottom-left PDF coordinates directly to the upright top-left frame.
        x0, x1, y0, y1 = x0-left, x1-left, top-y1, top-y0
        if angle == 1:
            x0, y0, x1, y1 = height-y1, x0, height-y0, x1
        elif angle == 2:
            x0, y0, x1, y1 = width-x1, height-y1, width-x0, height-y0
        elif angle == 3:
            x0, y0, x1, y1 = y0, width-x1, y1, width-x0
        if y1-y0 < 3:
            return None
        items.append((obj, tuple(round(v*scale, 2) for v in (x0, y0, x1, y1))))
    if not items:
        return None
    if angle % 2:
        width, height = height, width
    size = [math.ceil(width*scale), math.ceil(height*scale)]
    return (page.get_rotation() - 90*angle) % 360, size, items


def read_text(page, number, layout, regions, region_boxes):
    rotation, size, items = layout
    boxes = region_boxes(regions, number, *size)
    # A run can be just part of a value (font switch), or a neighbouring column.
    # Resolve their visual boundaries from pixels, even if a crop cuts through them.
    previous_bottom = 0
    for _, (_, top, _, bottom) in sorted(items, key=lambda item: item[1][1]):
        if top < previous_bottom:
            return None
        previous_bottom = bottom
    bound = regions and all(r.get("fieldKey") for r in regions)
    lines = []
    textpage = page.get_textpage()
    try:
        if not 0 < textpage.count_chars() <= 50000:
            return None
        for obj, (x, y, r, b) in items:
            if not any(l <= x and t <= y and r <= right and b <= bottom for l, t, right, bottom in boxes):
                if bound and not any(a["page"] in (0, number) and a["y"] <= (y+b)/2/size[1] <= a["y"]+a["height"]
                                     for a in regions):
                    # The adjoining row just grazes the crop padding, outside all bound fields.
                    continue
                if any(l < r and t < b and x < right and y < bottom for l, t, right, bottom in boxes):
                    return None  # A clipped text run must be physically cropped before OCR.
                continue
            obj.textpage = textpage
            text = obj.extract().strip()
            if (not text or text.count(":")+text.count("：") > 1
                    or any(c == "\ufffd" or unicodedata.category(c).startswith("C") for c in text)):
                return None
            lines.append(dict(text=text, page=number, score=1.0, pdf_text=True, page_size=size,
                              box=[[x, y], [r, y], [r, b], [x, b]]))
    finally:
        textpage.close()
    # Fragmented glyphs and broken encodings are poor substitutes for visual lines.
    if not lines or sum(len(l["text"]) == 1 for l in lines) > len(lines) / 3:
        return None
    if sum(c.isalnum() for l in lines for c in l["text"]) < 4:
        return None
    return TextPage(lines, rotation)


def scan_angle(bitmap, scale, get_engine):
    """Estimate the dominant line axis, then vote on 0/180 using only the angle model."""
    import cv2
    import numpy as np

    # A bounded thumbnail of the same render avoids decoding a scanned page twice.
    frame = bitmap.to_numpy()
    factor = min(100/72/scale, 1152/max(frame.shape[:2]))
    size = (max(1, round(frame.shape[1]*factor)), max(1, round(frame.shape[0]*factor)))
    gray = cv2.cvtColor(cv2.resize(frame, size, interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2GRAY)
    _, ink = cv2.threshold(gray, 0, 255, cv2.THRESH_BINARY_INV | cv2.THRESH_OTSU)
    # Discard rules and borders before joining neighbouring glyphs.
    _, labels, stats, _ = cv2.connectedComponentsWithStats(ink, connectivity=8)
    w, h, area = stats[:, 2], stats[:, 3], stats[:, 4]
    small = (w <= 85) & (h <= 85) & (area >= 4) & (area < 2600)
    small[0] = False
    if not small.any():
        return 0, False, False
    mask = small.astype("uint8")[labels]
    lines = []
    for span in (7, 5, 11):
        kernel = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (span, span))
        groups = cv2.findContours(cv2.dilate(mask, kernel), cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)[0]
        for contour in groups:
            center, (width, height), angle = cv2.minAreaRect(contour)
            if width < height:
                width, height, angle = height, width, angle - 90
            if width >= 52 and span+5 <= height <= 74 and width >= 2.6 * height:
                lines.append((angle, center, width, height))
        if lines:
            break
    if not lines:
        return 0, False, False

    # Orientations wrap at 180°. Use the longest consistent group, not the paper aspect ratio.
    def distance(a, b):
        return (a - b + 90) % 180 - 90

    lines.sort(key=lambda l: -l[2])
    lines = lines[:40]
    axis = max((l[0] for l in lines), key=lambda a: sum(l[2] for l in lines if abs(distance(l[0], a)) < 3))
    inliers = [l for l in lines if abs(distance(l[0], axis)) < 3]
    if sum(l[2] for l in inliers) < 0.6 * sum(l[2] for l in lines):
        return 0, False, False
    angle = axis + float(np.median([distance(l[0], axis) for l in inliers]))
    if abs(angle - round(angle/90)*90) < 0.6:
        angle = round(angle/90)*90
    strips = []
    for _, center, width, height in inliers[:6]:
        size = (round(width-span+5), round(height-span+5))
        matrix = cv2.getRotationMatrix2D(center, angle, 1)
        matrix[:, 2] += np.array(size)/2 - np.array(center)
        strip = cv2.warpAffine(gray, matrix, size, borderValue=255)
        strips.append(cv2.cvtColor(strip, cv2.COLOR_GRAY2BGR))
    _, votes, _ = get_engine().text_cls(strips)
    signed = [float(score) * (1 if label == "180" else -1) for label, score in votes if score >= 0.9]
    if len(signed)*2 < len(strips):
        signed = []
    certain = abs(sum(signed)) > len(signed)*0.35
    if certain and sum(signed) > 0:
        angle += 180
    elif not certain:
        # Preserve the input when there is too little evidence to change orientation.
        angle = distance(angle, 0)
        if abs(angle) > 15:
            return 0, False, False
    # Do not shrink a dense or uncertain page just because its file has a high DPI.
    heights = [line[3] - span + 1 for line in inliers]
    legible = certain and min(heights) * 960 / max(gray.shape) >= 12
    return round(angle % 360, 2), legible, certain


def deskew(image, angle, max_pixels):
    """Retain the canvas for ordinary skew, expanding only to protect edge content."""
    import cv2
    import numpy as np
    from PIL import Image

    w, h = image.size
    factor = min(1, 640/max(w, h))
    frame = np.asarray(image)
    thumb = cv2.resize(frame, (max(1, round(w*factor)), max(1, round(h*factor))))
    ink = cv2.findNonZero((cv2.cvtColor(thumb, cv2.COLOR_RGB2GRAY) < 230).astype("uint8"))
    matrix = cv2.getRotationMatrix2D((w/2, h/2), angle, 1)
    width, height = w, h
    if ink is not None:
        points = cv2.transform(ink.astype("float32") / factor, matrix)
        rx, ry = np.max(np.abs(points - [w/2, h/2]), axis=(0, 1))
        width, height = max(w, math.ceil(2*rx+4/factor)), max(h, math.ceil(2*ry+4/factor))
    matrix[:, 2] += [(width-w)/2, (height-h)/2]
    if width*height > max_pixels:
        shrink = math.sqrt(max_pixels / (width*height))
        matrix *= shrink
        width, height = max(1, int(width*shrink)), max(1, int(height*shrink))
    out = cv2.warpAffine(frame, matrix, (width, height), flags=cv2.INTER_CUBIC, borderValue=(255, 255, 255))
    return Image.fromarray(out)


def separated_rows(pixels):
    """Find isolated lines on an upright, light page. Never join distant columns."""
    import cv2
    import numpy as np

    gray = cv2.cvtColor(pixels, cv2.COLOR_RGB2GRAY)
    if cv2.mean(gray)[0] < 210:
        return []
    ink = gray < 185
    active = np.flatnonzero(ink.any(axis=1))
    if not active.size:
        return []
    starts = np.flatnonzero(np.diff(active) > 5) + 1
    if len(starts) >= 48:
        return []
    boxes = []
    for band in np.split(active, starts):
        top, bottom = int(band[0]), int(band[-1])+1
        h = bottom - top
        if h < 12 or top == 0 or bottom == len(gray):
            return []
        columns = np.flatnonzero(ink[top:bottom].any(axis=0))
        left, right = int(columns[0]), int(columns[-1])+1
        if (not 2*h <= right-left <= 35*h or left == 0 or right == gray.shape[1]
                or np.diff(columns).max() > h*1.4):
            return []
        line = ink[top:bottom, left:right]
        if not 0.06 <= line.mean() <= 0.64 or line.all(axis=1).any():
            return []
        boxes.append((left, top, right, bottom))
    return boxes


def read_rows(engine, pixels, timings):
    """Skip neural detection only on clean scans; still classify and OCR every line."""
    started = time.perf_counter()
    boxes = separated_rows(pixels)
    timings["detectMs"] += (time.perf_counter()-started)*1000
    if not boxes:
        return None
    crops = []
    for i, (left, top, right, bottom) in enumerate(boxes):
        pad = round((bottom-top)*0.22)
        y0 = max(top-pad, boxes[i-1][3] if i else 0)
        y1 = min(bottom+pad, boxes[i+1][1] if i+1 < len(boxes) else len(pixels))
        crops.append(pixels[y0:y1, max(0, left-pad):right+pad])
    aligned, _, cls_time = engine.text_cls(crops)
    values, rec_time = engine.text_rec(aligned)
    timings["classifyMs"] += cls_time*1000
    timings["recognizeMs"] += rec_time*1000
    if len(values) != len(boxes):
        return None
    results = []
    for (l, t, r, b), (text, score) in zip(boxes, values):
        if not text.strip() or not 0.85 <= score <= 1 or text.count("：")+text.count(":") > 1:
            return None
        # Tight crops can swallow the space between a Latin label and its value.
        if ":" in text and text.partition(":")[0].isascii():
            return None
        results.append(([[l, t], [r, t], [r, b], [l, b]], text, score))
    return results
