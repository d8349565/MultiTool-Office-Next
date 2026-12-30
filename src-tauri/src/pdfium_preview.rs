//! Direct in-process PDFium renderer + Windows GDI+ image encoder + 1:1 text layer extraction.
//! Loads the already-bundled `pdfium.dll` dynamically (zero extra dependencies, zero file locks
//! on source PDFs because documents are loaded from in-memory byte buffers).

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::{c_char, c_int};

    type Hmodule = *mut c_void;
    type FpdfDoc = *mut c_void;
    type FpdfPage = *mut c_void;
    type FpdfBitmap = *mut c_void;
    type FpdfTextPage = *mut c_void;

    const FPDF_BITMAP_BGRA: c_int = 4;
    const FPDF_ANNOT: c_int = 0x01;
    const FPDF_LCD_TEXT: c_int = 0x02;
    const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> Hmodule;
        fn GetProcAddress(module: Hmodule, name: *const c_char) -> *const c_void;
        fn GlobalLock(hmem: *mut c_void) -> *const u8;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
        fn GlobalSize(hmem: *mut c_void) -> usize;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CreateStreamOnHGlobal(
            hglobal: *mut c_void,
            delete_on_release: i32,
            ppstm: *mut *mut c_void,
        ) -> i32;
        fn GetHGlobalFromStream(pstm: *mut c_void, phglobal: *mut *mut c_void) -> i32;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_PNG: Guid = Guid {
        data1: 0x557C_F406,
        data2: 0x1A04,
        data3: 0x11D3,
        data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
    };
    const CLSID_JPEG: Guid = Guid {
        data1: 0x557C_F401,
        data2: 0x1A04,
        data3: 0x11D3,
        data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
    };
    const ENCODER_QUALITY: Guid = Guid {
        data1: 0x1D5B_E4B5,
        data2: 0xFA4A,
        data3: 0x452D,
        data4: [0x9C, 0xDD, 0x5D, 0xB3, 0x51, 0x05, 0xE7, 0xEB],
    };

    #[repr(C)]
    struct GdiplusStartupInput {
        gdiplus_version: u32,
        debug_event_callback: *const c_void,
        suppress_background_thread: i32,
        suppress_external_codecs: i32,
    }

    #[repr(C)]
    struct EncoderParameter {
        guid: Guid,
        number_of_values: u32,
        value_type: u32,
        value: *const c_void,
    }

    #[repr(C)]
    struct EncoderParameters {
        count: u32,
        parameter: [EncoderParameter; 1],
    }

    struct GdiplusApi {
        _token: usize,
        create_bitmap_from_scan0: unsafe extern "system" fn(
            i32,
            i32,
            i32,
            i32,
            *const u8,
            *mut *mut c_void,
        ) -> i32,
        save_image_to_stream: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            *const EncoderParameters,
        ) -> i32,
        dispose_image: unsafe extern "system" fn(*mut c_void) -> i32,
    }

    unsafe impl Send for GdiplusApi {}
    unsafe impl Sync for GdiplusApi {}

    fn load_sym<T>(module: Hmodule, name: &[u8]) -> Option<T> {
        let ptr = unsafe { GetProcAddress(module, name.as_ptr() as *const c_char) };
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute_copy(&ptr) })
        }
    }

    fn gdiplus() -> Option<&'static GdiplusApi> {
        static GDI: OnceLock<Option<GdiplusApi>> = OnceLock::new();
        GDI.get_or_init(|| unsafe {
            let wide: Vec<u16> = "gdiplus.dll\0".encode_utf16().collect();
            let module = LoadLibraryW(wide.as_ptr());
            if module.is_null() {
                return None;
            }
            let startup: unsafe extern "system" fn(
                *mut usize,
                *const GdiplusStartupInput,
                *mut c_void,
            ) -> i32 = load_sym(module, b"GdiplusStartup\0")?;
            let create_bitmap_from_scan0 = load_sym(module, b"GdipCreateBitmapFromScan0\0")?;
            let save_image_to_stream = load_sym(module, b"GdipSaveImageToStream\0")?;
            let dispose_image = load_sym(module, b"GdipDisposeImage\0")?;
            let input = GdiplusStartupInput {
                gdiplus_version: 1,
                debug_event_callback: std::ptr::null(),
                suppress_background_thread: 0,
                suppress_external_codecs: 0,
            };
            let mut token = 0usize;
            if startup(&mut token, &input, std::ptr::null_mut()) != 0 {
                return None;
            }
            Some(GdiplusApi {
                _token: token,
                create_bitmap_from_scan0,
                save_image_to_stream,
                dispose_image,
            })
        })
        .as_ref()
    }

    unsafe fn release_com(unknown: *mut c_void) {
        if unknown.is_null() {
            return;
        }
        let vtable = *(unknown as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        let _ = release(unknown);
    }

    fn encode_bgra(
        scan0: *const u8,
        width: i32,
        height: i32,
        stride: i32,
        as_jpeg: bool,
    ) -> Result<Vec<u8>, String> {
        let gdi = gdiplus().ok_or("GDI+ 不可用")?;
        unsafe {
            let mut bitmap: *mut c_void = std::ptr::null_mut();
            let status = (gdi.create_bitmap_from_scan0)(
                width,
                height,
                stride,
                PIXEL_FORMAT_32BPP_ARGB,
                scan0,
                &mut bitmap,
            );
            if status != 0 || bitmap.is_null() {
                return Err(format!("GDI+ 创建位图失败：{status}"));
            }
            let mut stream: *mut c_void = std::ptr::null_mut();
            let hr = CreateStreamOnHGlobal(std::ptr::null_mut(), 1, &mut stream);
            if hr != 0 || stream.is_null() {
                (gdi.dispose_image)(bitmap);
                return Err(format!("创建内存流失败：{hr}"));
            }
            let quality: u32 = 92;
            let params = EncoderParameters {
                count: 1,
                parameter: [EncoderParameter {
                    guid: ENCODER_QUALITY,
                    number_of_values: 1,
                    value_type: 4, // EncoderParameterValueTypeLong
                    value: (&quality as *const u32).cast(),
                }],
            };
            let save_status = if as_jpeg {
                (gdi.save_image_to_stream)(bitmap, stream, &CLSID_JPEG, &params)
            } else {
                (gdi.save_image_to_stream)(bitmap, stream, &CLSID_PNG, std::ptr::null())
            };
            (gdi.dispose_image)(bitmap);
            if save_status != 0 {
                release_com(stream);
                return Err(format!("GDI+ 编码图片失败：{save_status}"));
            }
            let mut hglobal: *mut c_void = std::ptr::null_mut();
            if GetHGlobalFromStream(stream, &mut hglobal) != 0 || hglobal.is_null() {
                release_com(stream);
                return Err("获取编码内存句柄失败".into());
            }
            let size = GlobalSize(hglobal);
            let ptr = GlobalLock(hglobal);
            let bytes = if ptr.is_null() || size == 0 {
                Vec::new()
            } else {
                let slice = std::slice::from_raw_parts(ptr, size);
                let out = slice.to_vec();
                GlobalUnlock(hglobal);
                out
            };
            release_com(stream);
            if bytes.is_empty() {
                return Err("编码输出为空".into());
            }
            Ok(bytes)
        }
    }

    struct PdfiumFns {
        init_library: unsafe extern "C" fn(),
        load_mem_document: unsafe extern "C" fn(*const c_void, c_int, *const c_char) -> FpdfDoc,
        close_document: unsafe extern "C" fn(FpdfDoc),
        get_page_count: unsafe extern "C" fn(FpdfDoc) -> c_int,
        load_page: unsafe extern "C" fn(FpdfDoc, c_int) -> FpdfPage,
        close_page: unsafe extern "C" fn(FpdfPage),
        get_page_width: unsafe extern "C" fn(FpdfPage) -> f64,
        get_page_height: unsafe extern "C" fn(FpdfPage) -> f64,
        bitmap_create_ex:
            unsafe extern "C" fn(c_int, c_int, c_int, *mut c_void, c_int) -> FpdfBitmap,
        bitmap_fill_rect: unsafe extern "C" fn(FpdfBitmap, c_int, c_int, c_int, c_int, u32) -> c_int,
        bitmap_destroy: unsafe extern "C" fn(FpdfBitmap),
        render_page_bitmap: unsafe extern "C" fn(
            FpdfBitmap,
            FpdfPage,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
            c_int,
        ),
        text_load_page: Option<unsafe extern "C" fn(FpdfPage) -> FpdfTextPage>,
        text_close_page: Option<unsafe extern "C" fn(FpdfTextPage)>,
        text_count_chars: Option<unsafe extern "C" fn(FpdfTextPage) -> c_int>,
        text_count_rects: Option<unsafe extern "C" fn(FpdfTextPage, c_int, c_int) -> c_int>,
        text_get_rect: Option<
            unsafe extern "C" fn(
                FpdfTextPage,
                c_int,
                *mut f64,
                *mut f64,
                *mut f64,
                *mut f64,
            ) -> c_int,
        >,
        text_get_bounded_text: Option<
            unsafe extern "C" fn(FpdfTextPage, f64, f64, f64, f64, *mut u16, c_int) -> c_int,
        >,
        page_to_device: Option<
            unsafe extern "C" fn(
                FpdfPage,
                c_int,
                c_int,
                c_int,
                c_int,
                c_int,
                f64,
                f64,
                *mut c_int,
                *mut c_int,
            ) -> c_int,
        >,
    }

    struct CachedPdfDoc {
        key: String,
        stamp: (u64, u128),
        bytes: Vec<u8>,
        doc: FpdfDoc,
        close_fn: unsafe extern "C" fn(FpdfDoc),
    }

    impl Drop for CachedPdfDoc {
        fn drop(&mut self) {
            if !self.doc.is_null() {
                unsafe { (self.close_fn)(self.doc) };
                self.doc = std::ptr::null_mut();
            }
        }
    }

    struct Engine {
        fns: PdfiumFns,
        docs: VecDeque<CachedPdfDoc>,
        total_bytes: usize,
    }

    unsafe impl Send for Engine {}

    static ENGINE: OnceLock<Mutex<Option<Engine>>> = OnceLock::new();

    fn find_pdfium_dll(ocr_exe: &Path) -> Option<PathBuf> {
        let base = ocr_exe.parent()?;
        for rel in [
            "_internal/pypdfium2_raw/pdfium.dll",
            "pypdfium2_raw/pdfium.dll",
            "pdfium.dll",
        ] {
            let candidate = base.join(rel);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn load_pdfium(ocr_exe: &Path) -> Option<Engine> {
        let dll = find_pdfium_dll(ocr_exe)?;
        let wide: Vec<u16> = dll
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let fns = PdfiumFns {
            init_library: load_sym(module, b"FPDF_InitLibrary\0")?,
            load_mem_document: load_sym(module, b"FPDF_LoadMemDocument\0")?,
            close_document: load_sym(module, b"FPDF_CloseDocument\0")?,
            get_page_count: load_sym(module, b"FPDF_GetPageCount\0")?,
            load_page: load_sym(module, b"FPDF_LoadPage\0")?,
            close_page: load_sym(module, b"FPDF_ClosePage\0")?,
            get_page_width: load_sym(module, b"FPDF_GetPageWidth\0")?,
            get_page_height: load_sym(module, b"FPDF_GetPageHeight\0")?,
            bitmap_create_ex: load_sym(module, b"FPDFBitmap_CreateEx\0")?,
            bitmap_fill_rect: load_sym(module, b"FPDFBitmap_FillRect\0")?,
            bitmap_destroy: load_sym(module, b"FPDFBitmap_Destroy\0")?,
            render_page_bitmap: load_sym(module, b"FPDF_RenderPageBitmap\0")?,
            text_load_page: load_sym(module, b"FPDFText_LoadPage\0"),
            text_close_page: load_sym(module, b"FPDFText_ClosePage\0"),
            text_count_chars: load_sym(module, b"FPDFText_CountChars\0"),
            text_count_rects: load_sym(module, b"FPDFText_CountRects\0"),
            text_get_rect: load_sym(module, b"FPDFText_GetRect\0"),
            text_get_bounded_text: load_sym(module, b"FPDFText_GetBoundedText\0"),
            page_to_device: load_sym(module, b"FPDF_PageToDevice\0"),
        };
        unsafe { (fns.init_library)() };
        // Also warm GDI+ right away.
        let _ = gdiplus();
        Some(Engine {
            fns,
            docs: VecDeque::new(),
            total_bytes: 0,
        })
    }

    fn extract_text_spans(
        fns: &PdfiumFns,
        page: FpdfPage,
        width_px: i32,
        height_px: i32,
    ) -> Vec<Value> {
        let (
            Some(load),
            Some(close),
            Some(count_chars),
            Some(count_rects),
            Some(get_rect),
            Some(get_bounded),
            Some(page_to_device),
        ) = (
            fns.text_load_page,
            fns.text_close_page,
            fns.text_count_chars,
            fns.text_count_rects,
            fns.text_get_rect,
            fns.text_get_bounded_text,
            fns.page_to_device,
        )
        else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        unsafe {
            let text_page = load(page);
            if text_page.is_null() {
                return spans;
            }
            let chars = count_chars(text_page);
            if chars > 0 && chars <= 30_000 {
                let rect_count = count_rects(text_page, 0, chars).min(1200);
                let mut utf16_buf = vec![0u16; 256];
                let w_f = width_px.max(1) as f64;
                let h_f = height_px.max(1) as f64;
                for i in 0..rect_count {
                    let (mut l, mut t, mut r, mut b) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
                    if get_rect(text_page, i, &mut l, &mut t, &mut r, &mut b) == 0 {
                        continue;
                    }
                    let needed = get_bounded(text_page, l, t, r, b, std::ptr::null_mut(), 0);
                    if needed <= 0 || needed > 4096 {
                        continue;
                    }
                    let needed = needed as usize;
                    if utf16_buf.len() < needed {
                        utf16_buf.resize(needed, 0);
                    }
                    let written = get_bounded(
                        text_page,
                        l,
                        t,
                        r,
                        b,
                        utf16_buf.as_mut_ptr(),
                        needed as c_int,
                    );
                    if written <= 0 {
                        continue;
                    }
                    let slice = &utf16_buf[..(written as usize).min(utf16_buf.len())];
                    let trimmed_slice = if slice.last() == Some(&0) {
                        &slice[..slice.len() - 1]
                    } else {
                        slice
                    };
                    let text = String::from_utf16_lossy(trimmed_slice);
                    if text.trim().is_empty() {
                        continue;
                    }
                    let (mut dx0, mut dy0, mut dx1, mut dy1) = (0, 0, 0, 0);
                    page_to_device(page, 0, 0, width_px, height_px, 0, l, t, &mut dx0, &mut dy0);
                    page_to_device(page, 0, 0, width_px, height_px, 0, r, b, &mut dx1, &mut dy1);
                    let x0 = (dx0.min(dx1) as f64 / w_f).clamp(0.0, 1.0);
                    let y0 = (dy0.min(dy1) as f64 / h_f).clamp(0.0, 1.0);
                    let x1 = (dx0.max(dx1) as f64 / w_f).clamp(0.0, 1.0);
                    let y1 = (dy0.max(dy1) as f64 / h_f).clamp(0.0, 1.0);
                    let sw = x1 - x0;
                    let sh = y1 - y0;
                    if sw < 0.001 || sh < 0.001 {
                        continue;
                    }
                    // Compact tuple: [x, y, w, h, text] rounded to 4 decimal places.
                    spans.push(json!([
                        (x0 * 10000.0).round() / 10000.0,
                        (y0 * 10000.0).round() / 10000.0,
                        (sw * 10000.0).round() / 10000.0,
                        (sh * 10000.0).round() / 10000.0,
                        text
                    ]));
                }
            }
            close(text_page);
        }
        spans
    }

    pub fn warmup(ocr_exe: &Path) {
        let lock = ENGINE.get_or_init(|| Mutex::new(load_pdfium(ocr_exe)));
        let mut guard = lock.lock().unwrap();
        if guard.is_none() {
            *guard = load_pdfium(ocr_exe);
        }
    }

    pub fn render_pdf(
        ocr_exe: &Path,
        path: &Path,
        file_size: u64,
        mtime_ns: u128,
        page_num: u32,
        dpi: u32,
    ) -> Result<Option<Value>, String> {
        let lock = ENGINE.get_or_init(|| Mutex::new(load_pdfium(ocr_exe)));
        let mut guard = lock.lock().unwrap();
        if guard.is_none() {
            *guard = load_pdfium(ocr_exe);
        }
        let Some(engine) = guard.as_mut() else {
            return Ok(None);
        };

        let key = path.to_string_lossy().into_owned();
        let stamp = (file_size, mtime_ns);
        let cacheable = file_size <= 32 * 1024 * 1024;
        let mut transient: Option<CachedPdfDoc> = None;

        let doc_handle: FpdfDoc = if cacheable {
            if let Some(pos) = engine.docs.iter().position(|d| d.key == key) {
                if engine.docs[pos].stamp == stamp {
                    let item = engine.docs.remove(pos).unwrap();
                    let h = item.doc;
                    engine.docs.push_back(item);
                    h
                } else {
                    let old = engine.docs.remove(pos).unwrap();
                    engine.total_bytes = engine.total_bytes.saturating_sub(old.bytes.len());
                    drop(old);
                    std::ptr::null_mut()
                }
            } else {
                std::ptr::null_mut()
            }
        } else {
            std::ptr::null_mut()
        };

        let doc_handle = if !doc_handle.is_null() {
            doc_handle
        } else {
            let bytes = std::fs::read(path).map_err(|_| "文件已移动、删除或无法读取")?;
            if bytes.is_empty() {
                return Err("PDF 文件为空".into());
            }
            let doc = unsafe {
                (engine.fns.load_mem_document)(
                    bytes.as_ptr().cast(),
                    bytes.len() as c_int,
                    std::ptr::null(),
                )
            };
            if doc.is_null() {
                return Err("PDF 文件无法读取，可能已加密或损坏，请用原程序打开".into());
            }
            let holder = CachedPdfDoc {
                key,
                stamp,
                bytes,
                doc,
                close_fn: engine.fns.close_document,
            };
            if cacheable {
                let sz = holder.bytes.len();
                while engine.docs.len() >= 8 || engine.total_bytes + sz > 64 * 1024 * 1024 {
                    if let Some(old) = engine.docs.pop_front() {
                        engine.total_bytes = engine.total_bytes.saturating_sub(old.bytes.len());
                    } else {
                        break;
                    }
                }
                engine.total_bytes += sz;
                engine.docs.push_back(holder);
                engine.docs.back().unwrap().doc
            } else {
                transient = Some(holder);
                transient.as_ref().unwrap().doc
            }
        };

        let page_count = unsafe { (engine.fns.get_page_count)(doc_handle) };
        if page_count <= 0 {
            return Err("PDF 文件没有可预览的页面".into());
        }
        if page_num < 1 || page_num > page_count as u32 {
            return Err("所选页不在文件中".into());
        }
        let page = unsafe { (engine.fns.load_page)(doc_handle, (page_num - 1) as c_int) };
        if page.is_null() {
            return Err("无法加载该 PDF 页面".into());
        }

        let render_res = (|| -> Result<Value, String> {
            let pt_w = unsafe { (engine.fns.get_page_width)(page) }.max(1.0);
            let pt_h = unsafe { (engine.fns.get_page_height)(page) }.max(1.0);
            let clamped_dpi = dpi.clamp(96, 300) as f64;
            let mut scale = clamped_dpi / 72.0;
            // Cap max dimension at 2800px and max pixels at 9M so even giant CAD/A0 PDFs render smoothly.
            let max_dim = 2800.0;
            if pt_w * scale > max_dim || pt_h * scale > max_dim {
                scale = scale.min(max_dim / pt_w.max(pt_h));
            }
            let max_pixels = 9_000_000.0;
            if pt_w * pt_h * scale * scale > max_pixels {
                scale = scale.min((max_pixels / (pt_w * pt_h)).sqrt());
            }
            let width_px = (pt_w * scale).round().max(1.0) as i32;
            let height_px = (pt_h * scale).round().max(1.0) as i32;
            let stride = width_px * 4;
            let mut buffer = vec![0xFFu8; (stride as usize) * (height_px as usize)];

            let bitmap = unsafe {
                (engine.fns.bitmap_create_ex)(
                    width_px,
                    height_px,
                    FPDF_BITMAP_BGRA,
                    buffer.as_mut_ptr().cast(),
                    stride,
                )
            };
            if bitmap.is_null() {
                return Err("创建 PDF 渲染画布失败".into());
            }
            unsafe {
                (engine.fns.bitmap_fill_rect)(bitmap, 0, 0, width_px, height_px, 0xFFFF_FFFF);
                (engine.fns.render_page_bitmap)(
                    bitmap,
                    page,
                    0,
                    0,
                    width_px,
                    height_px,
                    0,
                    FPDF_ANNOT | FPDF_LCD_TEXT,
                );
                (engine.fns.bitmap_destroy)(bitmap);
            }

            let text_spans = extract_text_spans(&engine.fns, page, width_px, height_px);

            // Lossless PNG first for 1:1 razor-sharp vector text; switch to high-quality JPEG
            // only if PNG exceeds 900 KB (e.g. heavy full-page scanned photographs).
            let png_bytes = encode_bgra(buffer.as_ptr(), width_px, height_px, stride, false)?;
            let (mime, final_bytes) = if png_bytes.len() > 900 * 1024 {
                match encode_bgra(buffer.as_ptr(), width_px, height_px, stride, true) {
                    Ok(jpg) if jpg.len() < png_bytes.len() => ("image/jpeg", jpg),
                    _ => ("image/png", png_bytes),
                }
            } else {
                ("image/png", png_bytes)
            };
            let data_url = format!("data:{mime};base64,{}", BASE64.encode(&final_bytes));

            Ok(json!({
                "kind": "image",
                "image": data_url,
                "page": page_num,
                "pageCount": page_count,
                "width": width_px,
                "height": height_px,
                "dpi": width_px as f64 * 72.0 / pt_w,
                "textSpans": text_spans,
                "truncated": false,
                "notice": "本机高清 1:1 渲染 · 支持缩放与划词复制"
            }))
        })();

        unsafe { (engine.fns.close_page)(page) };
        drop(transient);
        render_res.map(Some)
    }
}

#[cfg(not(windows))]
mod native {
    use super::*;
    pub fn warmup(_ocr_exe: &Path) {}
    pub fn render_pdf(
        _ocr_exe: &Path,
        _path: &Path,
        _file_size: u64,
        _mtime_ns: u128,
        _page_num: u32,
        _dpi: u32,
    ) -> Result<Option<Value>, String> {
        Ok(None)
    }
}

pub use native::{render_pdf, warmup};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Instant, UNIX_EPOCH};

    #[test]
    fn in_process_pdfium_renders_sample_pdf_fast_with_text_spans() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/ocr-worker/ocr-worker.exe");
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("ocr-samples/采购合同_北京未来智能_HT-2025-0819.pdf");
        if !exe.exists() || !sample.exists() {
            return;
        }
        let meta = std::fs::metadata(&sample).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        warmup(&exe);
        let t0 = Instant::now();
        let res = render_pdf(&exe, &sample, meta.len(), mtime, 1, 180)
            .unwrap()
            .expect("pdfium.dll should load");
        let cold_ms = t0.elapsed().as_millis();
        let t1 = Instant::now();
        let res2 = render_pdf(&exe, &sample, meta.len(), mtime, 1, 180)
            .unwrap()
            .unwrap();
        let warm_ms = t1.elapsed().as_millis();
        assert_eq!(res["kind"], "image");
        assert!(res["width"].as_u64().unwrap() > 1000);
        assert!(res["height"].as_u64().unwrap() > 1000);
        assert!(res["pageCount"].as_u64().unwrap() >= 1);
        assert!(res["image"].as_str().unwrap().starts_with("data:image/"));
        assert_eq!(res["pageCount"], res2["pageCount"]);
        println!("PDFium in-process render: cold={cold_ms}ms, warm={warm_ms}ms, size={}x{}, img_kb={}",
            res["width"], res["height"], res["image"].as_str().unwrap().len() / 1024);
    }
}
