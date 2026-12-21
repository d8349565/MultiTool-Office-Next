"""Real offline worker regression, using only temporary synthetic scan pages.

Run: .tools/ocr-venv/Scripts/python.exe scripts/test_ocr_worker.py
"""
import ctypes
import io
import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ocr-worker"))
from worker import create_engine, images, preferred_cpu_sets, rgb_image, worker_options
from pdf_ocr import TextPage, text_layout, read_text


class WorkerRecognitionTest(unittest.TestCase):
    def test_saved_copy_composes_existing_pdf_rotations_without_rasterizing(self):
        import pypdfium2 as pdf
        import pypdfium2.raw as raw
        from pdf_ocr import save_upright
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder)/"source.pdf"
            output = Path(folder)/"upright.pdf"
            doc = pdf.PdfDocument.new()
            for angle in (90, 270, 180, 0, 90):
                p = doc.new_page(480, 650)
                text = raw.FPDFPageObj_NewTextObj(doc, b"Helvetica", 16)
                buf = ctypes.create_string_buffer("Reference: A112".encode("utf-16-le") + b"\0\0")
                self.assertTrue(raw.FPDFText_SetText(text, ctypes.cast(buf, raw.FPDF_WIDESTRING)))
                raw.FPDFPageObj_Transform(text, 1, 0, 0, 1, 80, 560)
                raw.FPDFPage_InsertObject(p, text)
                p.set_rotation(angle)
                p.gen_content()
                p.close()
            doc.save(source)
            doc.close()
            original = source.read_bytes()
            turns = {"1":270, "2":90, "3":180}
            save_upright(source, output, turns)
            saved = pdf.PdfDocument(output)
            try:
                self.assertEqual([page.get_rotation() for page in saved], [0, 0, 0, 0, 90])
                self.assertEqual(saved[0].get_textpage().get_text_range(), "Reference: A112")
            finally:
                saved.close()
            with self.assertRaises(FileExistsError):
                save_upright(source, output, turns)
            for bad in ({"0":90}, {"6":90}, {"1":45}, {"1":0}):
                with self.assertRaises(ValueError):
                    save_upright(source, Path(folder)/"invalid.pdf", bad)
            self.assertEqual(source.read_bytes(), original)

    def test_cpu_set_hint_requires_a_single_unrestricted_hybrid_group(self):
        import struct
        def cpu(i, level, group=0, flags=0):
            return struct.pack("<IIIH6B12x", 32, 0, 100+i, group, i, i, 0, 0, level, flags)
        fast = b"".join(cpu(i, 1) for i in range(4))
        self.assertEqual(preferred_cpu_sets(fast + cpu(4, 0)), [100, 101, 102, 103])
        for data in (fast, fast[:-1], fast[:-32]+cpu(4, 0), fast+cpu(4, 0, group=1),
                     fast+cpu(4, 0, flags=2), fast+cpu(4, 0)+bytes(8)):
            self.assertEqual(preferred_cpu_sets(data), [])

    def test_clean_rows_keep_coordinates_and_reject_columns_and_ruling(self):
        import numpy as np
        from pdf_ocr import read_rows, separated_rows
        image = Image.new("RGB", (1000, 500), "white")
        draw = ImageDraw.Draw(image)
        font = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", 32)
        draw.text((70, 52), "设备巡检与交接记录", font=font, fill="black")
        draw.text((70, 145), "项目名称：设备维修", font=font, fill="black")
        timings = dict.fromkeys(("detectMs", "classifyMs", "recognizeMs"), 0)
        results = read_rows(create_engine(True, 2), np.asarray(image), timings)
        self.assertEqual([line[1] for line in results], ["设备巡检与交接记录", "项目名称：设备维修"])
        self.assertTrue(145 <= results[1][0][0][1] < 180)
        draw.text((680, 145), "附加列", font=font, fill="black")
        self.assertFalse(separated_rows(np.asarray(image)))
        draw.rectangle((0, 0, 999, 499), fill="white")
        draw.rectangle((40, 40, 920, 100), outline="black", width=2)
        self.assertFalse(separated_rows(np.asarray(image)))
        image.close()

    def test_text_pdf_rotation_scope_and_hidden_text_guard(self):
        import pypdfium2 as pdf
        import pypdfium2.raw as raw

        document = pdf.PdfDocument.new()
        for angle in (0, 90, 180, 270):
            page = document.new_page(500, 720)
            for y, value in ((654, "Project: A-2567"), (400, "Outside: B-1234")):
                obj = raw.FPDFPageObj_NewTextObj(document, b"Helvetica", 18)
                buf = ctypes.create_string_buffer(value.encode("utf-16-le") + b"\0\0")
                self.assertTrue(raw.FPDFText_SetText(obj, ctypes.cast(buf, raw.FPDF_WIDESTRING)))
                raw.FPDFPageObj_Transform(obj, 1, 0, 0, 1, 45, y)
                raw.FPDFPage_InsertObject(page, obj)
            page.set_rotation(angle)
            page.gen_content()
            page.close()
        buf = io.BytesIO()
        document.save(buf)
        document.close()
        region = dict(x=0, y=0, width=0.65, height=0.18, page=0, fieldKey="Project")
        prepared = list(images(buf.getvalue(), "all", 160, set(), [region],
                               get_engine=lambda: self.fail("Model loaded for text PDF"), prefer_text=True))
        self.assertEqual([p.rotation for _, p in prepared], [0, 90, 180, 270])
        for number, result in prepared:
            self.assertIsInstance(result, TextPage)
            self.assertEqual([l["text"] for l in result.lines], ["Project: A-2567"])
            self.assertTrue(result.lines[0]["pdf_text"])
            self.assertEqual(result.lines[0]["page"], number)
            self.assertEqual(result.lines[0]["box"], prepared[0][1].lines[0]["box"])
            self.assertEqual(result.lines[0]["page_size"], [1112, 1600])
        doc = pdf.PdfDocument(buf.getvalue())
        try:
            page = doc[0]
            self.assertTrue(raw.FPDFTextObj_SetTextRenderMode(next(page.get_objects()), 3))
            self.assertIsNone(text_layout(page, 1))
        finally:
            doc.close()

    def test_split_runs_and_strokes_cannot_supply_a_partial_or_hidden_name(self):
        import pypdfium2 as pdf
        import pypdfium2.raw as raw
        from worker import region_boxes
        doc = pdf.PdfDocument.new()
        try:
            for runs in ([(30, "Project: Northern"), (175, "Works")],
                         [(30, "Project: Northern    Customer: B")]):
                page = doc.new_page(500, 720)
                for x, text in runs:
                    obj = raw.FPDFPageObj_NewTextObj(doc, b"Helvetica", 18)
                    buf = ctypes.create_string_buffer(text.encode("utf-16-le") + b"\0\0")
                    self.assertTrue(raw.FPDFText_SetText(obj, ctypes.cast(buf, raw.FPDF_WIDESTRING)))
                    raw.FPDFPageObj_Transform(obj, 1, 0, 0, 1, x, 650)
                    raw.FPDFPage_InsertObject(page, obj)
                page.gen_content()
                layout = text_layout(page, 1)
                self.assertIsNotNone(layout)
                self.assertIsNone(read_text(page, 1, layout, [], region_boxes))
                stroke = raw.FPDFPageObj_CreateNewPath(20, 657)
                raw.FPDFPath_LineTo(stroke, 400, 657)
                raw.FPDFPageObj_SetStrokeWidth(stroke, 40)
                raw.FPDFPath_SetDrawMode(stroke, 0, 1)
                raw.FPDFPage_InsertObject(page, stroke)
                page.gen_content()
                self.assertIsNone(text_layout(page, 1))
                page.close()
        finally:
            doc.close()

    def test_blank_page_is_not_confirmed_upright(self):
        buf = io.BytesIO()
        with Image.new("RGB", (450, 700), "white") as blank:
            blank.save(buf, format="PDF", resolution=150)
        for _, page in images(buf.getvalue(), "1", 160, set(), get_engine=lambda: self.fail("blank page")):
            with page:
                self.assertTrue(page.info["orientationUncertain"])
                self.assertEqual(page.info["rotation"], 0)

    def test_sideways_pages_with_upright_scanner_marks_use_the_correct_field(self):
        from unittest.mock import patch
        from worker import recognize_images
        font = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", 32)
        pages = []
        for turn in (90, 270):
            with Image.new("RGB", (1100, 1600), "white") as upright:
                draw = ImageDraw.Draw(upright)
                draw.text((80, 130), "项目名称：设备维修", font=font, fill="black")
                draw.text((550, 1320), "签收单位：仓储中心", font=font, fill="black")
                page = upright.rotate(turn, expand=True)
            ImageDraw.Draw(page).text((95, 92), "归档编号：扫描存档记录 2026-12-20", font=font, fill="black")
            pages.append(page)
        buf = io.BytesIO()
        pages[0].save(buf, format="PDF", save_all=True, append_images=pages[1:], resolution=150, quality=93)
        for page in pages:
            page.close()
        engine = create_engine(True, 4)
        region = dict(page=0, x=.04, y=.066, width=.42, height=.07, fieldKey="事项")
        def read(fast, probe=False, full=False):
            box = dict(page=1, x=0., y=0., width=1., height=.25) if probe else region
            boxes = [] if full else [box]
            iterator = images(buf.getvalue(), "1" if probe else "all", 160, set(), boxes, get_engine=lambda: engine)
            times = dict.fromkeys(("detectMs", "classifyMs", "recognizeMs", "inferenceMs",
                                   "rotatedPages", "pagesProcessed", "fastPages"), 0)
            with patch("worker.emit") as emit:
                recognize_images(lambda: engine, iterator, boxes, "test", times, fast, full,
                                 {} if probe else {"事项": ["项目名称"]}, ["项目名称"] if probe else [])
            self.assertEqual(emit.call_count, 1 if probe else 2)
            for call, expected in zip(emit.call_args_list, [270, 90]):
                data = call.kwargs
                texts = "".join(line["text"] for line in data["lines"])
                self.assertIn("设备维修", texts, (expected, data["rotation"]))
                if not probe and not full:
                    self.assertNotIn("归档编号", texts)
                    self.assertNotIn("仓储中心", texts)
                self.assertEqual(data["rotation"], expected)
                for line in data["lines"]:
                    width, height = line["page_size"]
                    self.assertLess(width, height)
                    if "设备维修" in line["text"]:
                        self.assertTrue(.066 <= sum(y for _, y in line["box"])/4/height <= .136)
            self.assertEqual(times["rotatedPages"], emit.call_count)
            return times.get("orientationRetries", 0)
        read(True)
        for _, preview in images(buf.getvalue(), "all", 100, set(), get_engine=lambda: engine):
            with preview:
                self.assertLess(preview.width, preview.height)
        # A misleading *confident* initial guess must not survive the second check.
        with patch("worker.scan_angle", return_value=(0, True, True)):
            self.assertEqual(read(True, full=True), 2)
            self.assertEqual(read(True), 2)
            self.assertEqual(read(False), 2)
            self.assertEqual(read(False, probe=True), 1)

    def test_mixed_scan_orientations_before_region_crop_and_preview(self):
        from worker import recognize_page
        engine = create_engine(True, 2)
        font = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", 28)
        angles = (90, 180, 270, 4, 0)
        pages = []
        for number, angle in enumerate(angles, 1):
            image = Image.new("RGB", (1100, 1600), "white")
            draw = ImageDraw.Draw(image)
            for i, row in enumerate((f"记录编号：WX-{number:04d}", "项目名称：设备维修", "检查范围：仓储和生产区域", "巡检组签收：设备维护班组")):
                draw.text((75, 140+i*44), row, font=font, fill="black")
            pages.append(image.rotate(angle, expand=True, resample=Image.Resampling.BICUBIC, fillcolor="white"))
            image.close()
        buf = io.BytesIO()
        pages[0].save(buf, format="PDF", save_all=True, append_images=pages[1:], quality=92, resolution=150)
        for page in pages:
            page.close()
        region = dict(x=0.03, y=0.07, width=0.5, height=0.065, page=0, fieldKey="编号")
        times = dict.fromkeys(("detectMs", "classifyMs", "recognizeMs", "inferenceMs"), 0)
        for dpi in (100, 160):
            seen = []
            for n, page in images(buf.getvalue(), "all", dpi, set(), [region], get_engine=lambda: engine, prefer_text=True):
                with page:
                    seen.append(n)
                    error = (page.info["rotation"] + angles[n-1] + 180) % 360 - 180
                    self.assertLess(abs(error), 1, (n, dpi))
                    self.assertFalse(page.info["orientationUncertain"])
                    self.assertLess(page.width, page.height)
                    if dpi == 160:
                        lines = recognize_page(engine, n, page, [region], times, 576)
                        text = "".join(line["text"] for line in lines)
                        self.assertIn(f"{n:04d}", text)
                        self.assertNotIn("巡检组", text)
            self.assertEqual(seen, [1, 2, 3, 4, 5])

    def test_explicit_thread_counts_and_legacy_switch(self):
        for count in (1, 2, 3, 4):
            opts = worker_options(["--inference-threads", str(count), "--reuse-rec-memory"])
            self.assertEqual(opts.inference_threads, count)
            self.assertTrue(opts.reuse_rec_memory)
        self.assertEqual(worker_options(["--shared-cpu"]).inference_threads, 1)
        self.assertFalse(worker_options([]).parallel_batch)
        self.assertTrue(worker_options(["--parallel-batch"]).parallel_batch)

    def test_memory_reuse_only_changes_the_recognizer_session(self):
        from rapidocr_onnxruntime.ch_ppocr_rec import text_recognize
        original = text_recognize.OrtInferSession
        for reuse in (True, False):
            threads = min(4 if reuse else 2, os.cpu_count() or 1)
            engine = create_engine(reuse, threads)
            self.assertIs(text_recognize.OrtInferSession, original)
            options = engine.text_rec.session.session.get_session_options()
            self.assertEqual(options.intra_op_num_threads, threads)
            self.assertEqual(options.enable_cpu_mem_arena, reuse)
            self.assertFalse(engine.text_det.infer.session.get_session_options().enable_cpu_mem_arena)
            self.assertFalse(engine.text_cls.infer.session.get_session_options().enable_cpu_mem_arena)
            del engine

    def test_rgb_reuse_preserves_pixels_and_other_modes_still_convert(self):
        image = Image.new("RGB", (3, 2), (20, 40, 60))
        self.assertIs(rgb_image(image), image)
        self.assertEqual(image.getpixel((1, 1)), (20, 40, 60))
        image.close()
        for mode, color in (("RGBA", (20, 40, 60, 80)), ("L", 90)):
            image = Image.new(mode, (3, 2), color)
            expected = image.convert("RGB")
            converted = rgb_image(image)
            self.assertEqual(converted.tobytes(), expected.tobytes())
            converted.close()
            expected.close()

    def test_page_reuse_preserves_text_boxes_scores_and_reports_work(self):
        base = ROOT / "test-results" / "ocr-performance"
        base.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=base) as folder:
            folder = Path(folder).resolve()
            self.assertTrue(folder.is_relative_to(base.resolve()))
            font = ImageFont.truetype("C:/Windows/Fonts/arial.ttf", 48)
            pages = []
            expected_text = []
            for number in (1, 2):
                page = Image.new("RGB", (1200, 1600), "white")
                draw = ImageDraw.Draw(page)
                rows = ("SYNTHETIC OCR CHECK", f"Page {number}", "Reference: TEST-2026", "Date: 2026-11-01")
                expected_text.extend(rows)
                for row, text in enumerate(rows):
                    draw.text((70, 100 + row * 100), text, font=font, fill="black")
                pages.append(page)
            path = folder / "synthetic.pdf"
            pages[0].save(path, save_all=True, append_images=pages[1:], resolution=200)
            for page in pages:
                page.close()
            command = [os.environ["OFFICE_OCR_TEST_WORKER"]] if os.environ.get("OFFICE_OCR_TEST_WORKER") else [sys.executable, str(ROOT / "ocr-worker" / "worker.py")]
            with subprocess.Popen(command,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  text=True, encoding="utf-8") as process:
                messages = queue.Queue()
                def read():
                    for line in process.stdout:
                        messages.put(json.loads(line))
                threading.Thread(target=read, daemon=True).start()
                def recognize(request_id, pages, skip=(), regions=None, fast_regions=False):
                    request = dict(version=1, id=request_id, op="recognize", path=str(path), pages=pages, dpi=200, skip=list(skip), regions=regions or [], fastRegions=fast_regions)
                    process.stdin.write(json.dumps(request) + "\n")
                    process.stdin.flush()
                    lines = []
                    while True:
                        event = messages.get(timeout=60)
                        self.assertEqual(event["id"], request_id)
                        self.assertNotEqual(event["kind"], "error", event.get("error"))
                        if event["kind"] == "page":
                            lines.extend(event["lines"])
                        if event["kind"] == "done":
                            return lines, event
                try:
                    first, event = recognize("first", "1")
                    self.assertTrue(first, "Synthetic text must actually be recognized")
                    self.assertIn("timings", event)
                    self.assertEqual(event["timings"]["pagesProcessed"], 1)
                    self.assertGreater(event["timings"]["renderMs"], 0)
                    self.assertGreater(event["timings"]["detectMs"], 0)
                    self.assertGreater(event["timings"]["recognizeMs"], 0)
                    self.assertGreater(event["timings"]["workerCpuMs"], 0)
                    full, _ = recognize("full", "all")
                    remaining, event = recognize("remaining", "all", [1])
                    self.assertEqual(first + remaining, full)
                    self.assertEqual(event["timings"]["pagesProcessed"], 1)
                    empty, event = recognize("skip-first", "1", [1])
                    self.assertEqual(empty, [])
                    self.assertEqual(event["timings"]["pagesProcessed"], 0)
                    self.assertEqual(event["timings"]["inferenceMs"], 0)
                    fast, _ = recognize("fast-regions", "all", regions=[dict(page=0, x=0, y=0, width=1, height=1)], fast_regions=True)
                    # Compare to authored truth: the precise baseline can itself
                    # omit spaces. Do not require the fast path to repeat that error.
                    self.assertEqual([line["text"] for line in fast], expected_text)
                    restored, _ = recognize("precise-after-fast", "all")
                    self.assertEqual(restored, full, "Fast region settings must not affect the next precise request")
                finally:
                    process.stdin.close()
                    process.wait(timeout=10)


if __name__ == "__main__":
    unittest.main()
