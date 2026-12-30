"""Offline OCR/preview worker. Protocol v1: one JSON request per line.

No service credentials or HTTP clients belong here. Office layout conversion
uses isolated local applications and disposable copies, never source writes.
"""
import argparse
import contextlib
import json
import os
from pathlib import Path
import sys
import time
import io
import base64
import math
import hashlib
from collections import OrderedDict
from pdf_ocr import TextPage, label_evidence, read_rows, read_text, scan_angle, text_layout, vertical_turn

PROTOCOL = 1
MAX_PIXELS = 24_000_000
_protocol_output = None


def preferred_cpu_sets(records):
    """Return soft CPU set IDs only for an unreserved hybrid processor group."""
    import struct
    entries = []
    position = 0
    while position < len(records):
        if len(records)-position < 8:
            return []
        size, kind = struct.unpack_from("<II", records, position)
        if not 8 <= size <= len(records)-position:
            return []
        if kind == 0:  # SYSTEM_CPU_SET_INFORMATION.CpuSet
            if size < 20:
                return []
            cpu_id, group, core, performance, flags = struct.unpack_from("<IHxB2xBB", records, position+8)
            if group != 0 or flags & 2:
                return []
            entries.append((performance, core, cpu_id))
        position += size
    levels = {level for level, _, _ in entries}
    if len(levels) < 2:
        return []
    top = max(levels)
    if len({core for level, core, _ in entries if level == top}) < 4:
        return []
    return [cpu for level, _, cpu in entries if level == top]


def prefer_fast_cores():
    """Hint only the OCR child. Keep user affinity and existing CPU sets intact."""
    if sys.platform != "win32":
        return
    import ctypes as c
    try:
        kernel = c.WinDLL("kernel32", use_last_error=True)
        process = c.c_void_p(-1)  # GetCurrentProcess pseudo-handle
        allowed, system = c.c_size_t(), c.c_size_t()
        if (not kernel.GetProcessAffinityMask(process, c.byref(allowed), c.byref(system))
                or allowed.value != system.value):
            return
        count = c.c_uint32()
        if not kernel.GetProcessDefaultCpuSets(process, None, 0, c.byref(count)) or count.value:
            return
        length = c.c_uint32()
        query = kernel.GetSystemCpuSetInformation
        query(None, 0, c.byref(length), process, 0)
        if not 0 < length.value <= 1024*1024:
            return
        data = c.create_string_buffer(length.value)
        if not query(data, len(data), c.byref(length), process, 0):
            return
        ids = preferred_cpu_sets(data.raw[:length.value])
        if ids:
            kernel.SetProcessDefaultCpuSets(process, (c.c_uint32 * len(ids))(*ids), len(ids))
    except (AttributeError, OSError):
        pass  # Older Windows versions retain the default scheduler.


def worker_options(arguments):
    parser = argparse.ArgumentParser()
    threads = parser.add_mutually_exclusive_group()
    threads.add_argument("--inference-threads", type=int, choices=range(1, 5))
    threads.add_argument("--shared-cpu", dest="inference_threads", action="store_const",
                         const=1, help=argparse.SUPPRESS)  # Older desktop builds.
    parser.add_argument("--reuse-rec-memory", action="store_true")
    parser.add_argument("--parallel-batch", action="store_true")
    return parser.parse_args(arguments)


def isolate_protocol_output():
    """Keep native library stdout writes away from the JSON protocol pipe."""
    global _protocol_output
    protocol_fd = os.dup(sys.stdout.fileno())
    os.dup2(sys.stderr.fileno(), sys.stdout.fileno())
    if os.name == "nt":
        import ctypes
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.GetStdHandle.argtypes = [ctypes.c_uint32]
        kernel32.GetStdHandle.restype = ctypes.c_void_p
        kernel32.SetStdHandle.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
        kernel32.SetStdHandle.restype = ctypes.c_int
        kernel32.SetStdHandle(0xFFFFFFF5, kernel32.GetStdHandle(0xFFFFFFF4))
    _protocol_output = os.fdopen(protocol_fd, "w", encoding="utf-8", buffering=1)


def pages_for(spec, count):
    if spec == "all":
        return range(count)
    result = set()
    for part in spec.split(","):
        bounds = [int(x) for x in part.strip().split("-")]
        if len(bounds) not in (1, 2) or bounds[0] < 1:
            raise ValueError("页范围无效")
        end = bounds[-1]
        if end < bounds[0] or end > 10000:
            raise ValueError("页范围无效")
        result.update(range(bounds[0] - 1, min(end, count)))
    if not result:
        raise ValueError("所选页不在文件中")
    return sorted(result)


def emit(request_id, kind, **values):
    _protocol_output.write(json.dumps(dict(version=PROTOCOL, id=request_id, kind=kind, **values), ensure_ascii=False) + "\n")


def region_boxes(regions, page, width, height):
    if not isinstance(regions, list) or len(regions) > 20:
        raise ValueError("识别区域无效，最多 20 个区域")
    boxes = []
    for r in regions:
        x, y, w, h = (r[k] for k in ("x", "y", "width", "height"))
        if not all(math.isfinite(v) for v in (x, y, w, h)) or min(x, y) < 0 or min(w, h) <= 0 or x+w > 1.000001 or y+h > 1.000001:
            raise ValueError("识别区域必须在页面内")
        if r["page"] in (0, page):
            pad_x = int(width * 0.03)  # 水平左右各外扩 3% 安全冗余，防止框选切掉首字母
            pad_y = int(height * 0.02) # 垂直上下各外扩 2% 安全冗余
            left = max(0, int(x * width) - pad_x)
            top = max(0, int(y * height) - pad_y)
            right = min(width, math.ceil((x + w) * width) + pad_x)
            bottom = min(height, math.ceil((y + h) * height) + pad_y)
            if right <= left or bottom <= top:
                raise ValueError("识别区域过小")
            boxes.append((left, top, right, bottom))
    return boxes if regions else [(0, 0, width, height)]


def rgb_image(image):
    if image.mode == "RGB":
        return image
    try:
        return image.convert("RGB")
    finally:
        image.close()


def prepare_pdf(page, number, scale, regions, get_engine, prefer_text):
    import pypdfium2 as pdfium

    layout = None
    try:
        layout = text_layout(page, scale)
        if layout and prefer_text:
            text = read_text(page, number, layout, regions, region_boxes)
            if text:
                return text
    except (pdfium.PdfiumError, UnicodeError, ValueError, OverflowError):
        # Text decoding is an optimization. Malformed runs must still have a pixel path.
        pass
    bitmap = page.render(scale=scale, rotation=(-layout[0]) % 360 if layout else 0)
    try:
        angle, fast_detection, certain = (layout[0], False, True) if layout else scan_angle(bitmap, scale, get_engine)
        quarter = round(angle / 90) * 90
        image = rgb_image(bitmap.to_pil())
    finally:
        bitmap.close()
    if not layout and quarter % 360:
        try:
            corrected = image.rotate(quarter, expand=True)
        finally:
            image.close()
        image = corrected
    if angle != quarter:
        try:
            from pdf_ocr import deskew
            corrected = deskew(image, angle-quarter, MAX_PIXELS)
        finally:
            image.close()
        image = corrected
    image.info["rotation"] = angle
    image.info["fastDetection"] = fast_detection
    image.info["orientationUncertain"] = not certain
    image.info["scan"] = layout is None
    return image


def images(path, spec, dpi, skip, regions=None, metadata=None, *, get_engine=None, prefer_text=False):
    if isinstance(path, bytes) or path.suffix.lower() == ".pdf":
        import pypdfium2 as pdfium
        doc = pdfium.PdfDocument(path if isinstance(path, bytes) else str(path))
        try:
            if metadata is not None:
                metadata["pageCount"] = len(doc)
            for index in pages_for(spec, len(doc)):
                if index + 1 in skip or regions and not any(r["page"] in (0, index+1) for r in regions):
                    continue
                page = doc.get_page(index)
                try:
                    scale = dpi / 72
                    if page.get_width() * page.get_height() * scale * scale > MAX_PIXELS:
                        raise ValueError("页面过大，请降低渲染 DPI")
                    if get_engine is not None:
                        yield index + 1, prepare_pdf(page, index + 1, scale, regions or [], get_engine, prefer_text)
                        continue
                    bitmap = page.render(scale=scale)
                    try:
                        yield index + 1, rgb_image(bitmap.to_pil())
                    finally:
                        bitmap.close()
                finally:
                    page.close()
        finally:
            doc.close()
    else:
        from PIL import Image, ImageOps
        with Image.open(path) as source:
            if metadata is not None:
                metadata["pageCount"] = getattr(source, "n_frames", 1)
            for index in pages_for(spec, getattr(source, "n_frames", 1)):
                if index + 1 in skip or regions and not any(r["page"] in (0, index+1) for r in regions):
                    continue
                source.seek(index)
                if source.width * source.height > MAX_PIXELS:
                    raise ValueError("图片超过 2400 万像素，请先缩小图片")
                yield index + 1, rgb_image(ImageOps.exif_transpose(source))


def timed_images(iterator, timings):
    # PDF rendering happens in next(), before the image is yielded to OCR.
    with contextlib.closing(iterator):
        while True:
            started = time.monotonic()
            previous_load = timings["modelLoadMs"]
            try:
                item = next(iterator)
            except StopIteration:
                return
            finally:
                timings["renderMs"] += (time.monotonic() - started) * 1000 - (timings["modelLoadMs"] - previous_load)
            yield item


def check_scan_direction(engine, number, image, regions, timings, limit, lines, anchors, keywords):
    """Only publish text, coordinates and dimensions from one verified orientation."""
    angle = image.info["rotation"]
    uncertain = image.info["orientationUncertain"]
    hits, has_labels, other_label, vertical = label_evidence(lines, regions, number, anchors, keywords)
    if hits:
        return lines, angle, uncertain
    turn = vertical_turn(engine, image, vertical or lines)
    sideways = round(angle/90) % 2
    suspect_box = regions and (not lines or other_label or all(l["score"] < .85 for l in lines))
    # The aspect ratio may justify checking a missed label, never rotating by itself.
    check_box = regions and (image.width > image.height or sideways)
    if not turn and not (has_labels and (uncertain or suspect_box or check_box)):
        return lines, angle, uncertain

    # Check the same normalized regions on upright candidate pages. Never search
    # the whole document to fill a box. Never combine results from different turns.
    def reread(delta, detection_limit):
        with image.rotate(delta, expand=True) as corrected:
            return recognize_page(engine, number, corrected, regions, timings, detection_limit)

    def readable(rows):
        for row in rows:
            xs, ys = zip(*row["box"])
            if row["score"] >= .85 and len(row["text"]) >= 2 and max(xs)-min(xs) > 1.6*(max(ys)-min(ys)):
                return True
        return False

    # On full pages line OCR also decodes upside-down text. Use the classifier
    # on vertical labels to disambiguate the two turns before re-reading.
    candidates = [turn] if turn and (not regions or not has_labels) else [90, 270]
    if sideways and has_labels and regions:
        candidates.append(180)  # Original 90 vs. 270 decision may have been reversed.
    probe_limit = 576 if regions else 960
    choices = []
    for delta in candidates:
        trial = reread(delta, probe_limit)
        found = label_evidence(trial, regions, number, anchors, keywords)[0]
        if found or (turn == delta and not has_labels and readable(trial)):
            choices.append((len(found), delta, trial))
    choices.sort(reverse=True, key=lambda choice: choice[0])
    if choices and (len(choices) == 1 or choices[0][0] > choices[1][0]):
        _, delta, result = choices[0]
        if probe_limit != limit:
            result = reread(delta, limit)
        valid = bool(label_evidence(result, regions, number, anchors, keywords)[0]) if has_labels else readable(result)
        if valid:
            timings["orientationRetries"] = timings.get("orientationRetries", 0) + 1
            return result, (angle+delta) % 360, False
    return lines, angle, bool(uncertain or turn or suspect_box or choices)


def recognize_images(get_engine, iterator, regions, request_id, timings, fast_regions, fast_pages,
                     anchors=None, keywords=()):
    for number, image in iterator:
        started = time.monotonic()
        native = isinstance(image, TextPage)
        angle = image.rotation if native else image.info.get("rotation", 0)
        uncertain = False
        if native:
            timings["textPages"] += 1
            lines = image.lines
        else:
            try:
                limit = None
                uncertain = image.info.get("orientationUncertain", False)
                if regions and fast_regions and not uncertain:
                    limit = 576
                elif not regions and fast_pages and image.info.get("fastDetection") and max(image.size) > 960:
                    limit = 960
                    timings["fastPages"] += 1
                engine = get_engine()
                lines = recognize_page(engine, number, image, regions, timings, limit)
                if image.info.get("scan"):
                    lines, angle, uncertain = check_scan_direction(
                        engine, number, image, regions, timings, limit, lines, anchors or {}, keywords)
                if uncertain:
                    for line in lines:
                        line["orientation_uncertain"] = True
            finally:
                image.close()
        if angle:
            timings["rotatedPages"] += 1
        lines.sort(key=lambda line: (sum(p[1] for p in line["box"]) // 60, sum(p[0] for p in line["box"])))
        # PDF /Rotate is clockwise. Do not encode a small deskew as a page turn.
        turn = 0 if uncertain else (-round(angle/90)*90) % 360
        emit(request_id, "page", lines=lines, page=number, rotation=angle, pdfTurn=turn, source="text" if native else "ocr",
             elapsedMs=round((time.monotonic() - started) * 1000))
        timings["pagesProcessed"] += 1


def infer_crop(engine, crop, timings, limit, try_rows):
    import numpy as np
    pixels = np.asarray(crop)
    # Identical pixels only, never cache by file name or OCR confidence.
    key = (pixels.shape, limit, try_rows, hashlib.sha256(pixels).digest())
    cache = engine.crop_cache
    if key in cache:
        cache.move_to_end(key)
        return cache[key]
    with contextlib.redirect_stdout(sys.stderr):
        infer_started = time.perf_counter()
        stages = None
        result = read_rows(engine, pixels, timings) if try_rows else None
        if result is None:
            result, stages = engine(pixels)
        timings["inferenceMs"] += (time.perf_counter() - infer_started) * 1000
    if stages is not None:
        for stage, seconds in zip(("detectMs", "classifyMs", "recognizeMs"), stages):
            timings[stage] += seconds * 1000
    if result and len(result) <= 128:
        if len(cache) >= 64:
            cache.popitem(last=False)
        cache[key] = result
    return result


def recognize_page(engine, number, image, regions, timings, limit):
    normal_preprocess = engine.text_det.get_preprocess
    try:
        if limit:
            # Only resize the locator input. Read the text from the original resolution.
            from rapidocr_onnxruntime.ch_ppocr_det.utils import DetPreProcess
            engine.text_det.get_preprocess = lambda _: DetPreProcess(limit, "max", engine.text_det.mean, engine.text_det.std)
        lines = []
        seen = set()
        # Freeform selection needs the detector's original spacing and boundaries.
        try_rows = (limit is not None and image.info.get("fastDetection", False)
                    and all(r.get("fieldKey") for r in regions))
        for left, top, right, bottom in region_boxes(regions, number, image.width, image.height):
            crop = image if (left, top, right, bottom) == (0, 0, image.width, image.height) else image.crop((left, top, right, bottom))
            try:
                result = infer_crop(engine, crop, timings, limit, try_rows)
                for box, text, score in result or []:
                    points = [[float(x)+left, float(y)+top] for x, y in box]
                    key = (str(text).strip(), tuple(round(v/5) for p in points for v in p))
                    if key[0] and key not in seen:
                        seen.add(key)
                        lines.append(dict(text=key[0], page=number, score=float(score), box=points, page_size=[image.width, image.height]))
            finally:
                if crop is not image:
                    crop.close()
        return lines
    finally:
        engine.text_det.get_preprocess = normal_preprocess


def create_engine(reuse_recognition_memory, inference_threads=2):
    import cv2
    from rapidocr_onnxruntime import RapidOCR

    cv2.setNumThreads(1)
    options = dict(intra_op_num_threads=inference_threads, inter_op_num_threads=1)
    if not reuse_recognition_memory:
        engine = RapidOCR(**options)
        engine.crop_cache = OrderedDict()
        return engine

    # The pinned RapidOCR 1.4.4 disables the CPU arena in all three stages.
    # Its recognizer constructs this session during initialization. Keep its
    # model, providers and numeric options, and recycle recognition tensors.
    from rapidocr_onnxruntime.ch_ppocr_rec import text_recognize
    original_session = text_recognize.OrtInferSession

    class RecognitionSession(original_session):
        @staticmethod
        def _init_sess_opts(config):
            session_options = original_session._init_sess_opts(config)
            session_options.enable_cpu_mem_arena = True
            return session_options

    # This process handles one request at a time. Scope the factory override
    # to construction so detection, previews and later engines keep their own settings.
    text_recognize.OrtInferSession = RecognitionSession
    try:
        engine = RapidOCR(**options)
        engine.crop_cache = OrderedDict()
        return engine
    finally:
        text_recognize.OrtInferSession = original_session


def main(inference_threads=2, reuse_recognition_memory=False, parallel_batch=False):
    os.environ["OMP_NUM_THREADS"] = str(inference_threads)
    os.environ["OPENBLAS_NUM_THREADS"] = str(inference_threads)
    # Imports/init can be noisy: keep stdout exclusively for the wire protocol.
    engine = None

    def get_engine():
        nonlocal engine
        if engine is None:
            start_load = time.monotonic()
            if parallel_batch:
                prefer_fast_cores()
            with contextlib.redirect_stdout(sys.stderr):
                engine = create_engine(reuse_recognition_memory, inference_threads)
            if timings is not None:
                timings["modelLoadMs"] += (time.monotonic() - start_load) * 1000
        return engine

    for raw in sys.stdin:
        request_id = ""
        timings = None
        try:
            request = json.loads(raw)
            request_id = request["id"]
            if request.get("version") != PROTOCOL:
                raise ValueError("OCR 协议版本不兼容")
            if request.get("op") == "shutdown":
                return
            if request.get("op") == "save_upright":
                from pdf_ocr import save_upright
                save_upright(Path(request["path"]), Path(request["destination"]), request["turns"])
                emit(request_id, "saved")
                continue
            if request.get("op") == "file_preview":
                from file_preview import MAX_COLS, MAX_ROWS, preview_file
                page = int(request.get("page", 1))
                sheet = int(request.get("sheet", 0))
                dpi = int(request.get("dpi", 160))
                mode = str(request.get("mode", "default"))
                max_rows = max(1, min(2000, int(request.get("maxRows", MAX_ROWS))))
                max_cols = max(1, min(100, int(request.get("maxCols", MAX_COLS))))
                if not 1 <= page <= 10000 or not 0 <= sheet < 32:
                    raise ValueError("预览页码或工作表无效")
                result = preview_file(
                    Path(request["path"]), page, sheet, images,
                    dpi=dpi, mode=mode, max_rows=max_rows, max_cols=max_cols,
                )
                emit(request_id, "file_preview", preview=result)
                continue
            if request.get("op") not in ("recognize", "preview"):
                raise ValueError("未知 OCR 操作")
            path = Path(request["path"])
            if path.suffix.lower() not in (".pdf", ".png", ".jpg", ".jpeg", ".bmp", ".tif", ".tiff"):
                raise ValueError("不支持的文件类型")
            dpi = int(request["dpi"])
            if not 100 <= dpi <= 400:
                raise ValueError("DPI 超出范围")
            if request["op"] == "preview":
                preview_pages = images(path, request["pages"], 100, set(), get_engine=get_engine)
                try:
                    number, image = next(preview_pages)
                    try:
                        image.thumbnail((1280, 1280))
                        output = io.BytesIO()
                        image.save(output, format="PNG", compress_level=1)
                        emit(request_id, "preview", image="data:image/png;base64," + base64.b64encode(output.getvalue()).decode("ascii"),
                             page=number, rotation=image.info.get("rotation", 0))
                    finally:
                        image.close()
                finally:
                    preview_pages.close()
                continue
            cpu_started = time.process_time()
            timings = dict(modelLoadMs=0, renderMs=0, inferenceMs=0, detectMs=0,
                           classifyMs=0, recognizeMs=0, workerCpuMs=0, pagesProcessed=0, requests=1,
                           rotatedPages=0, textPages=0, fastPages=0)
            emit(request_id, "ready", inferenceThreads=inference_threads, reuseRecognitionMemory=reuse_recognition_memory)
            regions = request.get("regions", [])
            pages = images(path, request["pages"], dpi, set(request.get("skip", [])), regions,
                           get_engine=get_engine, prefer_text=request.get("preferText", True))
            with contextlib.closing(timed_images(pages, timings)) as iterator:
                recognize_images(get_engine, iterator, regions, request_id, timings,
                                 request.get("fastRegions", False), request.get("fastPages", False),
                                 request.get("orientationAnchors"), request.get("orientationKeywords", ()))
            timings["workerCpuMs"] = (time.process_time() - cpu_started) * 1000
            emit(request_id, "done", timings={key: round(value) for key, value in timings.items()})
        except Exception as error:
            extra = {}
            if timings is not None:
                timings["workerCpuMs"] = (time.process_time() - cpu_started) * 1000
                extra["timings"] = {key: round(value) for key, value in timings.items()}
            emit(request_id, "error", error=f"{type(error).__name__}: {error}", **extra)


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "--office-helper":
        from office_render import helper_main
        helper_main(int(sys.argv[2]) if len(sys.argv) >= 3 else None)
        sys.exit(0)
    options = worker_options(sys.argv[1:])
    sys.stdin.reconfigure(encoding="utf-8")
    sys.stdout.reconfigure(encoding="utf-8")
    isolate_protocol_output()
    main(options.inference_threads or 2, options.reuse_rec_memory, options.parallel_batch)
