use crate::{ocr::worker::Worker, pdfium_preview, AppState};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const MAX_CACHE_ITEMS: usize = 64;
const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_TEXT_READ: usize = 256 * 1024;
const MAX_TEXT_CHARS: usize = 80_000;
const MAX_CSV_ROWS: usize = 500;
const MAX_CSV_COLS: usize = 48;
const MAX_DIRECT_IMAGE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Hash, Eq, PartialEq)]
struct CacheKey {
    path: String,
    size: u64,
    mtime_ns: u128,
    page: u32,
    sheet: u32,
    dpi: u32,
    mode: String,
}

struct CachedPreview {
    key: CacheKey,
    value: Value,
    bytes: usize,
}

#[derive(Default)]
struct PreviewCache {
    entries: VecDeque<CachedPreview>,
    total_bytes: usize,
}

impl PreviewCache {
    fn get(&mut self, key: &CacheKey) -> Option<Value> {
        let pos = self.entries.iter().position(|e| &e.key == key)?;
        let item = self.entries.remove(pos)?;
        let val = item.value.clone();
        self.entries.push_back(item);
        Some(val)
    }

    fn put(&mut self, key: CacheKey, value: Value) {
        let est = estimate_value_bytes(&value);
        if est > 12 * 1024 * 1024 {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|e| e.key == key) {
            if let Some(old) = self.entries.remove(pos) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            }
        }
        while self.entries.len() >= MAX_CACHE_ITEMS || self.total_bytes + est > MAX_CACHE_BYTES {
            if let Some(old) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            } else {
                break;
            }
        }
        self.total_bytes += est;
        self.entries.push_back(CachedPreview {
            key,
            value,
            bytes: est,
        });
    }
}

fn estimate_value_bytes(v: &Value) -> usize {
    if let Some(img) = v.get("image").and_then(Value::as_str) {
        return img.len() + 2048;
    }
    if let Some(text) = v.get("text").and_then(Value::as_str) {
        return text.len() + 1024;
    }
    if let Some(rows) = v.get("rows").and_then(Value::as_array) {
        return rows.len() * 512 + 4096;
    }
    4096
}

#[derive(Default)]
pub struct Previews {
    requests: Mutex<HashMap<String, Arc<AtomicBool>>>,
    worker: Mutex<Option<Worker>>,
    cache: Mutex<PreviewCache>,
}

pub enum PreviewError {
    Cancelled,
    File(String),
    Fatal(String),
}
impl PreviewError {
    pub fn requires_reset(&self) -> bool {
        matches!(self, Self::Fatal(_))
    }
    pub fn message(self) -> String {
        match self {
            Self::Cancelled => "预览已取消".into(),
            Self::File(message) | Self::Fatal(message) => message,
        }
    }
}

const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "csv", "tsv", "json", "xml", "yaml", "yml", "log", "ini", "toml",
    "rs", "ts", "tsx", "js", "jsx", "css", "html", "htm", "py", "sql",
];
const DIRECT_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const ALL_EXTENSIONS: &[&str] = &[
    "pdf", "png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "gif", "txt", "md", "markdown",
    "csv", "tsv", "json", "xml", "yaml", "yml", "log", "ini", "toml", "rs", "ts", "tsx", "js",
    "jsx", "css", "html", "htm", "py", "sql", "docx", "xls", "xlsx", "ppt", "pptx",
];

fn validate(path: &Path, page: u32, sheet: u32) -> Result<(String, u64, u128), String> {
    if !(1..=10000).contains(&page) || sheet >= 32 {
        return Err("预览页码或工作表无效".into());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALL_EXTENSIONS.contains(&extension.as_str()) {
        return Err("此格式暂不支持内容预览，请用原程序打开".into());
    }
    let metadata = std::fs::metadata(path).map_err(|_| "文件已移动、删除或无法读取")?;
    if !metadata.is_file() || metadata.len() > 100 * 1024 * 1024 {
        return Err("文件超过 100 MB 预览限制或不是普通文件，请用原程序打开".into());
    }
    let mtime_ns = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Ok((extension, metadata.len(), mtime_ns))
}

fn decode_gb18030(bytes: &[u8]) -> Option<String> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                flags: u32,
                src: *const u8,
                src_len: i32,
                dst: *mut u16,
                dst_len: i32,
            ) -> i32;
        }
        const CP_GB18030: u32 = 54936;
        if bytes.is_empty() {
            return Some(String::new());
        }
        unsafe {
            let needed = MultiByteToWideChar(
                CP_GB18030,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                std::ptr::null_mut(),
                0,
            );
            if needed <= 0 {
                return None;
            }
            let mut wide = vec![0u16; needed as usize];
            let written = MultiByteToWideChar(
                CP_GB18030,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                wide.as_mut_ptr(),
                needed,
            );
            if written <= 0 {
                return None;
            }
            wide.truncate(written as usize);
            return Some(String::from_utf16_lossy(&wide));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = bytes;
        None
    }
}

fn decode_text(data: &[u8]) -> Result<String, String> {
    if data.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    if data.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    let probe = &data[..data.len().min(4096)];
    if probe.contains(&0) {
        return Err("文件不是可预览的文本，请用原程序打开".into());
    }
    let slice = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    match std::str::from_utf8(slice) {
        Ok(s) => Ok(s.to_owned()),
        Err(err) => {
            if err.error_len().is_none() {
                // Truncated multi-byte UTF-8 sequence at read boundary.
                Ok(String::from_utf8_lossy(slice).into_owned())
            } else {
                Ok(decode_gb18030(slice)
                    .unwrap_or_else(|| String::from_utf8_lossy(slice).into_owned()))
            }
        }
    }
}

fn parse_delimited(text: &str, delimiter: char) -> (Vec<Vec<String>>, bool) {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut truncated = false;
    let mut chars = text.chars().peekable();

    let push_cell = |row: &mut Vec<String>, field: &mut String, truncated: &mut bool| {
        if row.len() >= MAX_CSV_COLS {
            *truncated = true;
            field.clear();
            return;
        }
        if field.chars().count() > 400 {
            *truncated = true;
            let clipped: String = field.chars().take(400).collect();
            row.push(clipped);
        } else {
            row.push(std::mem::take(field));
        }
        field.clear();
    };

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delimiter {
            push_cell(&mut row, &mut field, &mut truncated);
        } else if ch == '\r' || ch == '\n' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            push_cell(&mut row, &mut field, &mut truncated);
            if rows.len() >= MAX_CSV_ROWS {
                truncated = true;
                row.clear();
                break;
            }
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(ch);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        push_cell(&mut row, &mut field, &mut truncated);
        if rows.len() < MAX_CSV_ROWS {
            rows.push(row);
        } else {
            truncated = true;
        }
    }
    (rows, truncated)
}

fn native_text_preview(path: &Path, extension: &str, file_size: u64) -> Result<Value, String> {
    let mut file = File::open(path).map_err(|_| "文件已移动、删除或无法读取")?;
    let mut buf = Vec::with_capacity((file_size as usize).min(MAX_TEXT_READ + 1));
    file.by_ref()
        .take((MAX_TEXT_READ + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| "无法读取文本文件内容")?;
    let read_truncated = buf.len() > MAX_TEXT_READ;
    if read_truncated {
        buf.truncate(MAX_TEXT_READ);
    }
    let decoded = decode_text(&buf)?;
    let mut truncated = read_truncated;
    let text: String = if decoded.chars().count() > MAX_TEXT_CHARS {
        truncated = true;
        decoded.chars().take(MAX_TEXT_CHARS).collect()
    } else {
        decoded
    };
    if extension == "csv" || extension == "tsv" {
        let delimiter = if extension == "tsv" { '\t' } else { ',' };
        let (rows, csv_truncated) = parse_delimited(&text, delimiter);
        truncated |= csv_truncated;
        return Ok(json!({
            "kind": "table",
            "rows": rows,
            "truncated": truncated,
            "notice": format!("本机极速预览 · 最多显示 {MAX_CSV_ROWS} 行、{MAX_CSV_COLS} 列；单元格按原文字展示。")
        }));
    }
    let format = if extension == "md" || extension == "markdown" {
        "markdown"
    } else {
        "plain"
    };
    let line_count = text.bytes().filter(|&b| b == b'\n').count() + usize::from(!text.is_empty());
    Ok(json!({
        "kind": "text",
        "text": text,
        "format": format,
        "language": extension,
        "lineCount": line_count,
        "fileSize": file_size,
        "truncated": truncated,
        "notice": "本机直读预览 · 最多显示 80,000 个字符。"
    }))
}

fn image_dimensions(data: &[u8], ext: &str) -> Option<(u32, u32)> {
    match ext {
        "png" if data.len() >= 24 && data.starts_with(b"\x89PNG\r\n\x1a\n") => {
            let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
            let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
            Some((w, h))
        }
        "gif" if data.len() >= 10 && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) => {
            let w = u16::from_le_bytes([data[6], data[7]]) as u32;
            let h = u16::from_le_bytes([data[8], data[9]]) as u32;
            Some((w, h))
        }
        "bmp" if data.len() >= 26 && data.starts_with(b"BM") => {
            let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]).unsigned_abs();
            let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]).unsigned_abs();
            Some((w, h))
        }
        "jpg" | "jpeg" if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 => {
            let mut i = 2usize;
            while i + 9 < data.len() {
                if data[i] != 0xFF {
                    i += 1;
                    continue;
                }
                while i < data.len() && data[i] == 0xFF {
                    i += 1;
                }
                if i >= data.len() {
                    break;
                }
                let marker = data[i];
                i += 1;
                if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                    continue;
                }
                if i + 2 > data.len() {
                    break;
                }
                let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
                if seg_len < 2 || i + seg_len > data.len() {
                    break;
                }
                if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) && i + 7 <= data.len() {
                    let h = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
                    let w = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                    return Some((w, h));
                }
                i += seg_len;
            }
            None
        }
        "webp" if data.len() >= 30 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" => {
            match &data[12..16] {
                b"VP8 " if data.len() >= 30 => {
                    let w = (u16::from_le_bytes([data[26], data[27]]) & 0x3FFF) as u32;
                    let h = (u16::from_le_bytes([data[28], data[29]]) & 0x3FFF) as u32;
                    Some((w, h))
                }
                b"VP8L" if data.len() >= 25 => {
                    let bits = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
                    let w = (bits & 0x3FFF) + 1;
                    let h = ((bits >> 14) & 0x3FFF) + 1;
                    Some((w, h))
                }
                b"VP8X" if data.len() >= 30 => {
                    let w = (data[24] as u32 | ((data[25] as u32) << 8) | ((data[26] as u32) << 16)) + 1;
                    let h = (data[27] as u32 | ((data[28] as u32) << 8) | ((data[29] as u32) << 16)) + 1;
                    Some((w, h))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn native_image_preview(path: &Path, extension: &str, file_size: u64) -> Result<Option<Value>, String> {
    if file_size > MAX_DIRECT_IMAGE_BYTES {
        return Ok(None);
    }
    let mime = match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => return Ok(None),
    };
    let bytes = std::fs::read(path).map_err(|_| "文件已移动、删除或无法读取")?;
    if bytes.is_empty() {
        return Err("图片文件为空".into());
    }
    let dims = image_dimensions(&bytes, extension);
    let data_url = format!("data:{mime};base64,{}", BASE64.encode(&bytes));
    let mut payload = json!({
        "kind": "image",
        "image": data_url,
        "page": 1,
        "pageCount": 1,
        "fileSize": file_size,
        "truncated": false,
        "notice": "本机原图 1:1 预览 · 保留原始画质与动图"
    });
    if let Some((w, h)) = dims {
        payload["width"] = json!(w);
        payload["height"] = json!(h);
    }
    Ok(Some(payload))
}

fn should_cache(extension: &str, mode: &str, value: &Value) -> bool {
    if mode == "layout" && value["kind"] == "table" {
        return false;
    }
    if value["kind"] == "text" && matches!(extension, "docx" | "ppt" | "pptx") {
        return false;
    }
    true
}

fn render_via_worker(
    state: &Arc<AppState>,
    path: &Path,
    page: u32,
    sheet: u32,
    dpi: u32,
    mode: &str,
    cancel: &AtomicBool,
    started: Instant,
    nonblocking_lock: bool,
) -> Result<Option<Value>, String> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("预览已取消".into());
        }
        if started.elapsed() > Duration::from_secs(30) {
            return Err("预览加载超时，请用原程序打开".into());
        }
        if let Ok(mut slot) = state.file_previews.worker.try_lock() {
            if cancel.load(Ordering::Relaxed) {
                return Err("预览已取消".into());
            }
            if slot.is_none() {
                *slot = Some(Worker::spawn(&state.ocr.exe)?);
            }
            let result = slot.as_mut().unwrap().file_preview_ext(
                &path.to_string_lossy(),
                page,
                sheet,
                dpi,
                mode,
                500,
                48,
                cancel,
                started,
            );
            if result.as_ref().err().is_some_and(PreviewError::requires_reset) {
                *slot = None;
            }
            return result.map(Some).map_err(PreviewError::message);
        }
        if nonblocking_lock {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn execute_preview(
    state: &Arc<AppState>,
    path: &Path,
    extension: &str,
    file_size: u64,
    mtime_ns: u128,
    page: u32,
    sheet: u32,
    dpi: u32,
    mode: &str,
    cancel: &AtomicBool,
    nonblocking_worker: bool,
) -> Result<Option<Value>, String> {
    let cache_key = CacheKey {
        path: path.to_string_lossy().into_owned(),
        size: file_size,
        mtime_ns,
        page,
        sheet,
        dpi,
        mode: mode.to_owned(),
    };
    if let Some(hit) = state.file_previews.cache.lock().unwrap().get(&cache_key) {
        return Ok(Some(hit));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("预览已取消".into());
    }

    let started = Instant::now();
    let rendered: Option<Value> = if TEXT_EXTENSIONS.contains(&extension) {
        Some(native_text_preview(path, extension, file_size)?)
    } else if DIRECT_IMAGE_EXTENSIONS.contains(&extension) {
        match native_image_preview(path, extension, file_size)? {
            Some(v) => Some(v),
            None => render_via_worker(state, path, page, sheet, dpi, mode, cancel, started, nonblocking_worker)?,
        }
    } else if extension == "pdf" {
        match pdfium_preview::render_pdf(&state.ocr.exe, path, file_size, mtime_ns, page, dpi)? {
            Some(v) => Some(v),
            None => render_via_worker(state, path, page, sheet, dpi, mode, cancel, started, nonblocking_worker)?,
        }
    } else {
        render_via_worker(state, path, page, sheet, dpi, mode, cancel, started, nonblocking_worker)?
    };

    if let Some(val) = rendered {
        if should_cache(extension, mode, &val) {
            state.file_previews.cache.lock().unwrap().put(cache_key, val.clone());
        }
        return Ok(Some(val));
    }
    Ok(None)
}

#[tauri::command]
pub async fn file_preview(
    state: tauri::State<'_, Arc<AppState>>,
    path: String,
    request_id: String,
    page: u32,
    sheet: u32,
    dpi: Option<u32>,
    mode: Option<String>,
) -> Result<Value, String> {
    if uuid::Uuid::parse_str(&request_id).is_err() {
        return Err("预览请求编号无效".into());
    }
    let path = crate::authorize_user_path(&state, &path)?;
    let (extension, file_size, mtime_ns) = validate(&path, page, sheet)?;
    let dpi = dpi.unwrap_or(180).clamp(96, 300);
    let mode = mode
        .as_deref()
        .filter(|m| matches!(*m, "default" | "layout"))
        .unwrap_or("default")
        .to_owned();
    let state = state.inner().clone();
    let cancel = {
        let mut requests = state.file_previews.requests.lock().unwrap();
        // 新预览终止旧任务，避免悬停连续移动时堆积后台读取。
        for flag in requests.values() {
            flag.store(true, Ordering::Relaxed);
        }
        if requests.len() >= 16 {
            return Err("正在取消上一份预览，请稍后重试".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        requests.insert(request_id.clone(), flag.clone());
        flag
    };
    tauri::async_runtime::spawn_blocking(move || {
        let result = execute_preview(
            &state, &path, &extension, file_size, mtime_ns, page, sheet, dpi, &mode, &cancel, false,
        )
        .and_then(|opt| opt.ok_or_else(|| "预览组件繁忙，请稍后重试".into()));
        state
            .file_previews
            .requests
            .lock()
            .unwrap()
            .remove(&request_id);
        result
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn prefetch_file_preview(
    state: tauri::State<'_, Arc<AppState>>,
    path: String,
    page: u32,
    sheet: u32,
    dpi: Option<u32>,
    mode: Option<String>,
) -> Result<bool, String> {
    let path = crate::authorize_user_path(&state, &path)?;
    let (extension, file_size, mtime_ns) = validate(&path, page, sheet)?;
    let dpi = dpi.unwrap_or(180).clamp(96, 300);
    let mode = mode
        .as_deref()
        .filter(|m| matches!(*m, "default" | "layout"))
        .unwrap_or("default")
        .to_owned();
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let never_cancel = AtomicBool::new(false);
        Ok(execute_preview(
            &state,
            &path,
            &extension,
            file_size,
            mtime_ns,
            page,
            sheet,
            dpi,
            &mode,
            &never_cancel,
            true,
        )
        .ok()
        .flatten()
        .is_some())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn warmup_file_preview(state: tauri::State<'_, Arc<AppState>>) {
    let exe = state.ocr.exe.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdfium_preview::warmup(&exe);
    });
}

#[tauri::command]
pub fn cancel_file_preview(state: tauri::State<Arc<AppState>>, request_id: String) {
    if let Some(cancel) = state.file_previews.requests.lock().unwrap().get(&request_id) {
        cancel.store(true, Ordering::Relaxed);
    }
}

pub fn request(
    path: &str,
    page: u32,
    sheet: u32,
    dpi: u32,
    mode: &str,
    max_rows: u32,
    max_cols: u32,
    id: &str,
) -> Value {
    json!({
        "version": 1,
        "op": "file_preview",
        "id": id,
        "path": path,
        "page": page,
        "sheet": sheet,
        "dpi": dpi,
        "mode": mode,
        "maxRows": max_rows,
        "maxCols": max_cols
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_text_and_csv_preview_handle_utf8_utf16_gb18030_and_binary() {
        let dir = tempfile::tempdir().unwrap();
        let md = dir.path().join("note.md");
        std::fs::write(&md, "# 标题\n\n正文内容").unwrap();
        let res = native_text_preview(&md, "md", 20).unwrap();
        assert_eq!(res["kind"], "text");
        assert_eq!(res["format"], "markdown");
        assert_eq!(res["text"], "# 标题\n\n正文内容");

        let csv = dir.path().join("table.csv");
        std::fs::write(&csv, "名称,说明,金额\r\n\"A,1\",\"引\"\"号\",100\r\nB,正常,200").unwrap();
        let res = native_text_preview(&csv, "csv", 60).unwrap();
        assert_eq!(res["kind"], "table");
        assert_eq!(res["rows"][1][0], "A,1");
        assert_eq!(res["rows"][1][1], "引\"号");

        let bin = dir.path().join("bad.txt");
        std::fs::write(&bin, b"abc\x00def").unwrap();
        assert!(native_text_preview(&bin, "txt", 7).is_err());
    }
}
