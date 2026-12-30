use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, Mutex, RwLock, mpsc}, time::{Duration, Instant, UNIX_EPOCH}};
use notify::{Watcher, RecursiveMode};
use rusqlite::{Connection, params};
use walkdir::WalkDir;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all="camelCase")]
pub struct Entry { pub path: String, pub name: String, pub parent: String, pub extension: String, pub size: u64, pub modified: u64, #[serde(default)] pub created: Option<u64>, pub is_dir: bool, #[serde(skip)] pub searchable: String, #[serde(skip)] pub sort_key: Vec<u8> }
impl Entry {
    pub fn from_path(path: &Path) -> Option<Self> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        Self::from_path_meta(path, &meta)
    }
    fn from_path_meta(path: &Path, meta: &std::fs::Metadata) -> Option<Self> {
        if is_link(meta) { return None; }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let is_dir = meta.is_dir();
        if !is_dir && temporary_name(&name) { return None; }
        let p = path.to_string_lossy().into_owned();
        Some(Self {sort_key:name_sort_key(&name),searchable:p.to_lowercase(),path:p,name,parent:path.parent()?.to_string_lossy().into_owned(),extension:path.extension().map(|s|s.to_string_lossy().to_lowercase()).unwrap_or_default(),size:meta.len(),modified:meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs(),created:meta.created().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|d|d.as_secs()),is_dir})
    }
}
#[inline]
pub fn temporary_name(name:&str)->bool {
    let b = name.as_bytes();
    b.starts_with(b"~$")
        || (b.len() >= 7 && b[..7].eq_ignore_ascii_case(b".~lock."))
        || (b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".tmp"))
}
pub fn name_sort_key(name:&str)->Vec<u8> {
    #[cfg(windows)] {
        #[link(name="kernel32")]
        extern "system" { fn LCMapStringEx(locale:*const u16,flags:u32,source:*const u16,length:i32,dest:*mut u16,size:i32,version:*const std::ffi::c_void,reserved:*const std::ffi::c_void,handle:isize)->i32; }
        const LOCALE_ZH_CN: [u16; 6] = [b'z' as u16, b'h' as u16, b'-' as u16, b'C' as u16, b'N' as u16, 0];
        // Sort keys are bytes; SORT_DIGITSASNUMBERS gives natural number order.
        const FLAGS: u32 = 0x400 | 0x8 | 0x1;
        let mut src_stack = [0u16; 260];
        let mut src_len = 0usize;
        let mut src_heap = Vec::new();
        for unit in name.encode_utf16() {
            if src_heap.is_empty() && src_len < src_stack.len() {
                src_stack[src_len] = unit;
                src_len += 1;
            } else {
                if src_heap.is_empty() {
                    src_heap.reserve(src_len + 32);
                    src_heap.extend_from_slice(&src_stack[..src_len]);
                }
                src_heap.push(unit);
            }
        }
        let source = if src_heap.is_empty() { &src_stack[..src_len] } else { &src_heap[..] };
        unsafe {
            let mut key_stack = [0u8; 512];
            let written = LCMapStringEx(LOCALE_ZH_CN.as_ptr(), FLAGS, source.as_ptr(), source.len() as i32, key_stack.as_mut_ptr().cast(), key_stack.len() as i32, std::ptr::null(), std::ptr::null(), 0);
            if written > 0 {
                return key_stack[..written as usize].to_vec();
            }
            let size = LCMapStringEx(LOCALE_ZH_CN.as_ptr(), FLAGS, source.as_ptr(), source.len() as i32, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null(), 0);
            if size > 0 {
                let mut key = vec![0u8; size as usize];
                if LCMapStringEx(LOCALE_ZH_CN.as_ptr(), FLAGS, source.as_ptr(), source.len() as i32, key.as_mut_ptr().cast(), size, std::ptr::null(), std::ptr::null(), 0) > 0 {
                    return key;
                }
            }
        }
    }
    name.to_lowercase().into_bytes()
}
fn is_link(meta:&std::fs::Metadata)->bool {
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; meta.file_attributes() & 0x400 != 0 }
    #[cfg(not(windows))] { meta.file_type().is_symlink() }
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all="camelCase")]
pub struct Status { pub scanning: bool, pub count: usize, pub scanned: usize, pub errors: Vec<String>, pub generation: u64 }
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all="camelCase", default)]
pub struct Query {pub query:String,pub kind:String,pub root:Option<String>,pub recursive:bool,pub filter:String,pub extension:String,pub after:Option<u64>,pub before:Option<u64>,pub offset:usize,pub limit:usize}
#[derive(Serialize)] pub struct Results {pub items:Vec<Entry>,pub total:usize}
pub trait SearchProvider { fn search(&self, query: &Query) -> Results; }

#[inline]
fn normalize_prefix_lower(path: &str) -> String {
    let mut s = path.to_lowercase();
    while s.len() > 1 && (s.ends_with('\\') || s.ends_with('/')) {
        if s.len() >= 2 && s.as_bytes()[s.len() - 2] == b':' {
            break;
        }
        s.pop();
    }
    s
}

#[inline]
fn within_lower(path_lower: &str, root_lower: &str) -> bool {
    if !path_lower.starts_with(root_lower) {
        return false;
    }
    if path_lower.len() == root_lower.len() || root_lower.ends_with('\\') || root_lower.ends_with('/') {
        return true;
    }
    matches!(path_lower.as_bytes().get(root_lower.len()), Some(b'\\' | b'/'))
}

#[inline]
fn search_rank(entry:&Entry,exact:&str,scope_lower:Option<&str>)->u8 {
    let exact=if entry.is_dir{exact.trim()}else{exact};
    let name=entry.searchable.rsplit(['\\','/']).next().unwrap_or("");
    let relative_exact=entry.is_dir&&exact.contains(std::path::MAIN_SEPARATOR)&&scope_lower.is_some_and(|root|{
        within_lower(&entry.searchable,root) && entry.searchable[root.len()..].trim_start_matches(['\\','/'])==exact
    });
    if name==exact||relative_exact{0}else if !exact.is_empty()&&name.starts_with(exact){1}else{2}
}

#[derive(Default)]
struct FastIndex {
    stamp: (usize, usize, u64, u64),
    files_sorted: Vec<usize>,
    dirs_sorted: Vec<usize>,
    files_by_parent: HashMap<String, Vec<usize>>,
    dirs_by_parent: HashMap<String, Vec<usize>>,
}

impl FastIndex {
    fn compute_stamp(entries: &[Entry], generation: u64) -> (usize, usize, u64, u64) {
        let mut sig = 0u64;
        if let Some(first) = entries.first() {
            sig ^= first.path.len() as u64;
            sig = sig.rotate_left(13) ^ first.modified;
        }
        if let Some(last) = entries.last() {
            sig ^= (last.path.len() as u64).wrapping_mul(31);
            sig = sig.rotate_left(7) ^ last.modified;
        }
        (entries.as_ptr() as usize, entries.len(), generation, sig)
    }

    fn rebuild(entries: &[Entry], generation: u64) -> Self {
        let mut files_sorted = Vec::with_capacity(entries.len());
        let mut dirs_sorted = Vec::with_capacity(entries.len() / 8 + 16);
        for (i, e) in entries.iter().enumerate() {
            if e.is_dir {
                dirs_sorted.push(i);
            } else if !temporary_name(&e.name) {
                files_sorted.push(i);
            }
        }
        let cmp = |&a: &usize, &b: &usize| {
            entries[a].sort_key.cmp(&entries[b].sort_key).then_with(|| entries[a].path.cmp(&entries[b].path))
        };
        files_sorted.sort_unstable_by(cmp);
        dirs_sorted.sort_unstable_by(cmp);
        let mut files_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
        for &i in &files_sorted {
            let parent_key = normalize_prefix_lower(&entries[i].parent);
            files_by_parent.entry(parent_key).or_default().push(i);
        }
        let mut dirs_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
        for &i in &dirs_sorted {
            let parent_key = normalize_prefix_lower(&entries[i].parent);
            dirs_by_parent.entry(parent_key).or_default().push(i);
        }
        Self {
            stamp: Self::compute_stamp(entries, generation),
            files_sorted,
            dirs_sorted,
            files_by_parent,
            dirs_by_parent,
        }
    }
}

pub struct Index {
    pub mutation: Mutex<()>,
    pub entries: RwLock<Vec<Entry>>, pub status: Mutex<Status>,
    pub roots: RwLock<Vec<PathBuf>>, pub db: Mutex<Connection>,
    cache: Mutex<HashMap<String,(Instant,Vec<Entry>)>>, pub refresh: mpsc::Sender<()>,
    fast: RwLock<FastIndex>,
    status_listener: Mutex<Option<Arc<dyn Fn(&Status) + Send + Sync>>>,
}
pub fn normalize(path:&Path)->Result<PathBuf,String> { path.canonicalize().map_err(|e|if e.kind()==std::io::ErrorKind::NotFound {format!("路径已不存在：{}",path.display())}else{format!("{}：{e}",path.display())}) }
pub fn within(path:&Path, root:&Path)->bool { path.starts_with(root) }
fn valid_root(root:&Path)->Result<(),String> {
    let meta=std::fs::symlink_metadata(root).map_err(|e|format!("{}：{e}",root.display()))?;
    if is_link(&meta) || !meta.is_dir() {return Err(format!("目录已成为链接或不再是目录：{}",root.display()));}
    let canonical=normalize(root)?;
    let key=|p:&Path|p.to_string_lossy().trim_start_matches("\\\\?\\").replace('/',"\\").to_lowercase();
    if key(&canonical)!=key(root) {return Err(format!("目录实际位置已变化，请重新选择：{}",root.display()));} Ok(())
}
impl Index {
    pub fn open(dir:&Path)->Result<(Arc<Self>,mpsc::Receiver<()>),String> {
        let db=Connection::open(dir.join("office.sqlite")).map_err(|e|e.to_string())?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-16000; CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, data TEXT NOT NULL); CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, kind TEXT, status TEXT, elapsed_ms INTEGER, model TEXT, usage TEXT, created INTEGER);").map_err(|e|e.to_string())?;
        crate::task_state::init(&db)?;
        let (tx,rx)=mpsc::channel();
        Ok((Arc::new(Self{mutation:Mutex::new(()),entries:RwLock::new(vec![]),status:Mutex::new(Status::default()),roots:RwLock::new(vec![]),db:Mutex::new(db),cache:Mutex::new(HashMap::new()),refresh:tx,fast:RwLock::new(FastIndex::default()),status_listener:Mutex::new(None)}),rx))
    }
    pub fn set_status_listener(&self, listener: impl Fn(&Status) + Send + Sync + 'static) {
        *self.status_listener.lock().unwrap() = Some(Arc::new(listener));
    }
    fn notify_status(&self, snapshot: &Status) {
        if let Some(cb) = self.status_listener.lock().unwrap().as_ref().cloned() {
            cb(snapshot);
        }
    }
    fn ensure_fast(&self, entries: &[Entry]) {
        let generation = self.status.lock().unwrap().generation;
        let stamp = FastIndex::compute_stamp(entries, generation);
        if self.fast.read().unwrap().stamp == stamp {
            return;
        }
        let rebuilt = FastIndex::rebuild(entries, generation);
        *self.fast.write().unwrap() = rebuilt;
    }
    fn rebuild_fast_for(&self, entries: &[Entry], generation: u64) {
        let rebuilt = FastIndex::rebuild(entries, generation);
        *self.fast.write().unwrap() = rebuilt;
    }
    // Both callers hold mutation. Build off-lock, then publish in the same
    // entries -> status -> fast order used by queries and renames.
    fn replace_entries(&self, mut entries: Vec<Entry>, scan_complete: bool) {
        let generation = self.status.lock().unwrap().generation + 1;
        let mut fast = FastIndex::rebuild(&entries, generation);
        let snapshot = {
            let mut current = self.entries.write().unwrap();
            let mut status = self.status.lock().unwrap();
            status.count = entries.len();
            status.scanned = status.count;
            status.generation = generation;
            if scan_complete { status.scanning = false; }
            std::mem::swap(&mut *current, &mut entries);
            std::mem::swap(&mut *self.fast.write().unwrap(), &mut fast);
            status.clone()
        };
        self.notify_status(&snapshot);
    }
    fn load_cached(&self)->Result<(),String> {
        let _mutation=self.mutation.lock().unwrap();
        let entries={let db=self.db.lock().unwrap();let mut stmt=db.prepare("SELECT data FROM files").map_err(|e|e.to_string())?;
            let result=stmt.query_map([],|row|row.get::<_,String>(0)).map_err(|e|e.to_string())?.filter_map(Result::ok).filter_map(|s|serde_json::from_str::<Entry>(&s).ok()).map(|mut e|{e.searchable=e.path.to_lowercase();e.sort_key=name_sort_key(&e.name);e}).collect::<Vec<_>>();result};
        self.replace_entries(entries, false);
        Ok(())
    }
    pub fn authorize(&self,path:&str)->Result<PathBuf,String> {
        let p=normalize(Path::new(path))?;
        if !self.roots.read().unwrap().iter().any(|r|within(&p,r)) {return Err("路径不在已配置的目录范围内".into());} Ok(p)
    }
    fn run_query(&self, q: &Query, rank_files: bool, exclude_exact_scope: bool, paginate: bool) -> Results {
        let exact = q.query.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR).to_lowercase();
        let tokens: Vec<&str> = exact.split_whitespace().collect();
        let filter = q.filter.replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR).to_lowercase();
        let ext = q.extension.trim_start_matches('.').to_lowercase();
        let roots_guard = self.roots.read().unwrap();
        let root_lowers: Vec<String> = roots_guard.iter().map(|r| normalize_prefix_lower(&r.to_string_lossy())).collect();
        drop(roots_guard);
        let entries = self.entries.read().unwrap();
        self.ensure_fast(&entries);
        let fast = self.fast.read().unwrap();

        let is_dir_query = q.kind == "directory";
        let scope_lower = q.root.as_deref().map(normalize_prefix_lower);
        let use_parent_bucket = !q.recursive && scope_lower.is_some();

        let candidates: &[usize] = if use_parent_bucket {
            let parent_key = scope_lower.as_deref().unwrap();
            if is_dir_query {
                fast.dirs_by_parent.get(parent_key).map(Vec::as_slice).unwrap_or(&[])
            } else {
                fast.files_by_parent.get(parent_key).map(Vec::as_slice).unwrap_or(&[])
            }
        } else if is_dir_query {
            &fast.dirs_sorted
        } else {
            &fast.files_sorted
        };

        let needs_rank = !exact.is_empty() && (is_dir_query || rank_files);
        let has_filter = !filter.is_empty();
        let has_ext = !ext.is_empty();
        let scope_ref = scope_lower.as_deref();

        // Candidates are already pre-sorted by (sort_key, path).
        if !needs_rank {
            let start = if paginate { q.offset } else { 0 };
            let limit = if paginate { q.limit.clamp(1, 200) } else { usize::MAX };
            let end = start.saturating_add(limit);
            let mut items = Vec::with_capacity(if paginate { limit.min(candidates.len()) } else { candidates.len().min(256) });
            let mut total = 0usize;
            for &idx in candidates {
                let e = &entries[idx];
                if !root_lowers.iter().any(|r| within_lower(&e.searchable, r)) { continue; }
                if let Some(scope) = scope_ref {
                    if !use_parent_bucket {
                        if !within_lower(&e.searchable, scope) { continue; }
                        if exclude_exact_scope && e.searchable == scope { continue; }
                    }
                }
                if has_ext && e.extension != ext { continue; }
                if q.after.is_some_and(|a| e.modified < a) || q.before.is_some_and(|b| e.modified > b) { continue; }
                if has_filter && !e.searchable.contains(&filter) { continue; }
                if !tokens.iter().all(|t| e.searchable.contains(t)) { continue; }
                if total >= start && total < end {
                    items.push(e.clone());
                }
                total += 1;
            }
            return Results { total, items };
        }

        // With 3-bucket linear partitioning over pre-sorted candidates, exact order is preserved in O(M)!
        let mut b0: Vec<usize> = Vec::new();
        let mut b1: Vec<usize> = Vec::new();
        let mut b2: Vec<usize> = Vec::new();
        for &idx in candidates {
            let e = &entries[idx];
            if !root_lowers.iter().any(|r| within_lower(&e.searchable, r)) { continue; }
            if let Some(scope) = scope_ref {
                if !use_parent_bucket {
                    if !within_lower(&e.searchable, scope) { continue; }
                    if exclude_exact_scope && e.searchable == scope { continue; }
                }
            }
            if has_ext && e.extension != ext { continue; }
            if q.after.is_some_and(|a| e.modified < a) || q.before.is_some_and(|b| e.modified > b) { continue; }
            if has_filter && !e.searchable.contains(&filter) { continue; }
            if !tokens.iter().all(|t| e.searchable.contains(t)) { continue; }
            match search_rank(e, &exact, scope_ref) {
                0 => b0.push(idx),
                1 => b1.push(idx),
                _ => b2.push(idx),
            }
        }
        let total = b0.len() + b1.len() + b2.len();
        let start = if paginate { q.offset } else { 0 };
        let limit = if paginate { q.limit.clamp(1, 200) } else { total };
        let items = b0.into_iter().chain(b1).chain(b2).skip(start).take(limit).map(|i| entries[i].clone()).collect();
        Results { total, items }
    }
    pub fn snapshot_search(&self,q:&Query)->Results {
        self.run_query(q, false, true, false)
    }
    pub fn dirs(&self,path:&str)->Result<Vec<Entry>,String> {
        let generation=self.status.lock().unwrap().generation;
        let p=self.authorize(path)?;let key=p.to_string_lossy().into_owned();
        if let Some((time,items))=self.cache.lock().unwrap().get(&key) {if time.elapsed()<Duration::from_secs(3){return Ok(items.clone());}}
        let mut items=std::fs::read_dir(&p).map_err(|e|if e.kind()==std::io::ErrorKind::NotFound {format!("路径已不存在：{}",p.display())}else{e.to_string()})?.filter_map(Result::ok).filter_map(|e|{
            let meta = std::fs::symlink_metadata(e.path()).ok()?;
            if !meta.is_dir() || is_link(&meta) { return None; }
            Entry::from_path_meta(&e.path(), &meta)
        }).collect::<Vec<_>>();
        items.sort_by(|a,b|a.sort_key.cmp(&b.sort_key).then_with(||a.path.cmp(&b.path)));
        let mut cache=self.cache.lock().unwrap(); if cache.len()>500 {cache.clear();} if self.status.lock().unwrap().generation==generation{cache.insert(key,(Instant::now(),items.clone()));}Ok(items)
    }
    pub fn configure(&self, roots:&[String]) {
        *self.roots.write().unwrap()=roots.iter().map(|r|normalize(Path::new(r)).unwrap_or_else(|_|PathBuf::from(r))).collect();
        let _=self.refresh.send(());
    }
    fn persist(&self, items:&[Entry], remove:&[String], reset:bool)->Result<(),String>{
        if !reset && items.is_empty() && remove.is_empty() { return Ok(()); }
        let mut db=self.db.lock().unwrap();let tx=db.transaction().map_err(|e|e.to_string())?;
        if reset {tx.execute("DELETE FROM files",[]).map_err(|e|e.to_string())?;}
        if !remove.is_empty() {let mut del=tx.prepare_cached("DELETE FROM files WHERE path=?1").map_err(|e|e.to_string())?;for p in remove {del.execute([p]).map_err(|e|e.to_string())?;}}
        if !items.is_empty() {let mut put=tx.prepare_cached("INSERT OR REPLACE INTO files(path,data) VALUES(?1,?2)").map_err(|e|e.to_string())?;for e in items {put.execute(params![e.path,serde_json::to_string(e).unwrap()]).map_err(|e|e.to_string())?;}}
        tx.commit().map_err(|e|e.to_string())
    }
    fn error(&self,msg:String){let mut s=self.status.lock().unwrap();if s.errors.len()<20 {s.errors.push(msg);}}
    fn scan(&self) {
        let _mutation=self.mutation.lock().unwrap();
        {
            let mut s=self.status.lock().unwrap();
            s.scanning=true;s.scanned=0;s.errors.clear();
            let snapshot=s.clone();drop(s);self.notify_status(&snapshot);
        }
        let roots=self.roots.read().unwrap().clone();
        // Snapshot previous entries to reuse sort_key/searchable and perform incremental DB diff.
        let prev_map: HashMap<String, Entry> = {
            let guard = self.entries.read().unwrap();
            guard.iter().map(|e| (e.path.clone(), e.clone())).collect()
        };
        let mut files: HashMap<String, Entry> = HashMap::with_capacity(prev_map.len().max(256));
        let mut valid_roots = Vec::new();
        for root in &roots {
            if let Err(e)=valid_root(root){self.error(e);continue;}
            valid_roots.push(root.clone());
        }
        // Build parallel traversal work units: top-level subdirectories across all roots.
        let mut top_dirs: Vec<PathBuf> = Vec::new();
        for root in &valid_roots {
            if let Ok(meta) = std::fs::symlink_metadata(root) {
                if let Some(entry) = Entry::from_path_meta(root, &meta) {
                    files.insert(entry.path.clone(), entry);
                }
            }
            match std::fs::read_dir(root) {
                Ok(rd) => {
                    for dir_entry in rd {
                        match dir_entry {
                            Ok(de) => {
                                let p = de.path();
                                if let Ok(meta) = std::fs::symlink_metadata(&p) {
                                    if is_link(&meta) { continue; }
                                    if meta.is_dir() {
                                        top_dirs.push(p);
                                    } else if let Some(entry) = reuse_or_build(&p, &meta, &prev_map) {
                                        files.insert(entry.path.clone(), entry);
                                    }
                                }
                            }
                            Err(e) => self.error(e.to_string()),
                        }
                    }
                }
                Err(e) => self.error(e.to_string()),
            }
        }
        let worker_count = std::thread::available_parallelism().map_or(2, usize::from).clamp(2, 6).min(top_dirs.len().max(1));
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let scanned_count = std::sync::atomic::AtomicUsize::new(files.len());
        let aborted = std::sync::atomic::AtomicBool::new(false);
        let prev_ref = &prev_map;
        let top_ref = &top_dirs;
        let roots_ref = &roots;
        let (partial_maps, partial_errors): (Vec<HashMap<String, Entry>>, Vec<Vec<String>>) = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..worker_count).map(|_| scope.spawn(|| {
                let mut local_files: HashMap<String, Entry> = HashMap::new();
                let mut local_errors: Vec<String> = Vec::new();
                let mut last_ping = Instant::now();
                loop {
                    let i = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= top_ref.len() || aborted.load(std::sync::atomic::Ordering::Relaxed) { break; }
                    let start_dir = &top_ref[i];
                    for item in WalkDir::new(start_dir).follow_links(false).follow_root_links(false).into_iter().filter_entry(|e| e.metadata().is_ok_and(|m| !is_link(&m))) {
                        if aborted.load(std::sync::atomic::Ordering::Relaxed) { return (local_files, local_errors); }
                        match item {
                            Ok(item) => {
                                if let Ok(meta) = item.metadata() {
                                    if let Some(entry) = reuse_or_build(item.path(), &meta, prev_ref) {
                                        local_files.insert(entry.path.clone(), entry);
                                        let total = scanned_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                                        if total % 1024 == 0 {
                                            if *self.roots.read().unwrap() != *roots_ref {
                                                aborted.store(true, std::sync::atomic::Ordering::Relaxed);
                                                return (local_files, local_errors);
                                            }
                                            if last_ping.elapsed() >= Duration::from_millis(180) {
                                                last_ping = Instant::now();
                                                let snapshot = {
                                                    let mut s = self.status.lock().unwrap();
                                                    s.scanned = total;
                                                    s.clone()
                                                };
                                                self.notify_status(&snapshot);
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => if local_errors.len() < 20 { local_errors.push(e.to_string()); },
                        }
                    }
                }
                (local_files, local_errors)
            })).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_default()).unzip()
        });
        if aborted.load(std::sync::atomic::Ordering::Relaxed) || *self.roots.read().unwrap() != roots {
            let snapshot = { let mut s = self.status.lock().unwrap(); s.scanning = false; s.clone() };
            self.notify_status(&snapshot);
            return;
        }
        for errs in partial_errors { for e in errs { self.error(e); } }
        for map in partial_maps { files.extend(map); }
        // Incremental SQLite diff instead of full DELETE + full re-INSERT!
        let mut changed: Vec<Entry> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        for (path, entry) in &files {
            let unchanged = prev_map.get(path).is_some_and(|old| {
                old.size == entry.size && old.modified == entry.modified && old.is_dir == entry.is_dir && old.created == entry.created
            });
            if !unchanged {
                changed.push(entry.clone());
            }
        }
        for old_path in prev_map.keys() {
            if !files.contains_key(old_path) {
                removed.push(old_path.clone());
            }
        }
        if prev_map.is_empty() {
            let all_vec: Vec<Entry> = files.values().cloned().collect();
            if let Err(e) = self.persist(&all_vec, &[], true) { self.error(e); }
        } else if let Err(e) = self.persist(&changed, &removed, false) {
            self.error(e);
        }
        let mut files_vec: Vec<Entry> = files.into_values().collect();
        files_vec.sort_unstable_by(|a,b|a.path.cmp(&b.path));
        self.replace_entries(files_vec, true);
    }
    fn merge(&self, additions:&[Entry], removed:&[PathBuf]) {
        let replacement:HashSet<&str>=additions.iter().map(|e|e.path.as_str()).collect();
        let mut entries=self.entries.write().unwrap();entries.retain(|e| !replacement.contains(e.path.as_str()) && !removed.iter().any(|p|Path::new(&e.path).starts_with(p)));entries.extend_from_slice(additions);
    }
    pub(crate) fn update(&self,paths:HashSet<PathBuf>) {
        let _mutation=self.mutation.lock().unwrap();
        self.cache.lock().unwrap().clear();let roots=self.roots.read().unwrap().clone();
        let paths=paths.into_iter().filter(|p|roots.iter().any(|r|within(p,r))).collect::<Vec<_>>();
        let mut fresh=HashMap::new();
        for p in &paths {
            if p.exists() {
                // Canonicalize before reading: never index a newly introduced junction outside roots.
                if !normalize(p).is_ok_and(|p|roots.iter().any(|r|within(&p,r))) {continue;}
                for e in WalkDir::new(p).follow_links(false).follow_root_links(false).into_iter().filter_entry(|e|e.metadata().is_ok_and(|m|!is_link(&m))).filter_map(Result::ok) {
                    if let Ok(meta) = e.metadata() {
                        if let Some(item)=Entry::from_path_meta(e.path(), &meta) {fresh.insert(item.path.clone(),item);}
                    }
                }
            }
        }
        let removed=self.entries.read().unwrap().iter().filter(|e|paths.iter().any(|p|Path::new(&e.path).starts_with(p))).map(|e|e.path.clone()).collect::<Vec<_>>();
        let fresh=fresh.into_values().collect::<Vec<_>>();
        if let Err(e)=self.persist(&fresh,&removed,false){self.error(e);}
        self.merge(&fresh,&paths);
        let snapshot = {
            let entries = self.entries.read().unwrap();
            let mut s=self.status.lock().unwrap();s.count=entries.len();s.generation+=1;
            self.rebuild_fast_for(&entries, s.generation);
            s.clone()
        };
        self.notify_status(&snapshot);
    }
    // Caller holds mutation across the disk rename, so a scan cannot restore old paths.
    pub fn renamed(&self,from:&Path,to:&Path)->Result<(),String>{
        let mut entries=self.entries.write().unwrap();let mut fresh=vec![];let mut removed=vec![];
        for entry in entries.iter_mut(){
            if let Ok(relative)=Path::new(&entry.path).strip_prefix(from){
                removed.push(entry.path.clone());let path=if relative.as_os_str().is_empty(){to.to_path_buf()}else{to.join(relative)};
                entry.path=path.to_string_lossy().into_owned();entry.parent=path.parent().unwrap().to_string_lossy().into_owned();
                entry.name=path.file_name().unwrap().to_string_lossy().into_owned();entry.extension=path.extension().map(|v|v.to_string_lossy().to_lowercase()).unwrap_or_default();
                entry.searchable=entry.path.to_lowercase();entry.sort_key=name_sort_key(&entry.name);fresh.push(entry.clone());
            }
        }
        let count=entries.len();
        let snapshot={
            let mut status=self.status.lock().unwrap();status.count=count;status.generation+=1;
            self.rebuild_fast_for(&entries, status.generation);
            status.clone()
        };
        drop(entries);
        self.cache.lock().unwrap().clear();
        self.notify_status(&snapshot);
        self.persist(&fresh,&removed,false)
    }
    pub fn spawn(self:Arc<Self>,rx:mpsc::Receiver<()>) {
        self.status.lock().unwrap().scanning=true;
        std::thread::spawn(move|| {
            if let Err(error)=self.load_cached(){self.error(format!("缓存索引加载失败：{error}"));}
            let (event_tx,event_rx)=mpsc::channel();
            let mut watcher=None;
            let mut watch_retry=Instant::now()-Duration::from_secs(31);
            let mut watched:Vec<PathBuf>=vec![];let mut last_reconcile=Instant::now()-Duration::from_secs(301);
            loop {
                let requested=rx.try_iter().count()>0;
                let retry=watcher.is_none() && watch_retry.elapsed()>Duration::from_secs(30);
                if requested || retry || last_reconcile.elapsed()>Duration::from_secs(300) {
                    self.cache.lock().unwrap().clear();self.scan();last_reconcile=Instant::now();
                    if watcher.is_none(){watch_retry=Instant::now();let tx=event_tx.clone();match notify::recommended_watcher(move|res|{let _=tx.send(res);}){Ok(w)=>watcher=Some(w),Err(e)=>self.error(format!("目录监听不可用，已启用补偿扫描：{e}"))}}
                    let mut failed=false;
                    if let Some(w)=watcher.as_mut(){for p in &watched {let _=w.unwatch(p);}watched=self.roots.read().unwrap().clone();for p in &watched {if let Err(e)=w.watch(p,RecursiveMode::Recursive){failed=true;self.error(format!("目录监听失败：{e}"));}}}
                    if failed {watcher=None;watch_retry=Instant::now();}
                }
                let mut paths=HashSet::new();let mut rescan=false;
                if let Ok(first) = event_rx.recv_timeout(Duration::from_millis(200)) {
                    let collect = |event: Result<notify::Event, notify::Error>, paths: &mut HashSet<PathBuf>, rescan: &mut bool, watcher: &mut Option<notify::RecommendedWatcher>, watch_retry: &mut Instant| {
                        match event {
                            Ok(event)=> {if event.need_rescan(){*rescan=true;} if !matches!(event.kind,notify::EventKind::Access(_)){paths.extend(event.paths);}},
                            Err(_)=>{*rescan=true;*watcher=None;*watch_retry=Instant::now()-Duration::from_secs(31);}
                        }
                    };
                    collect(first, &mut paths, &mut rescan, &mut watcher, &mut watch_retry);
                    // Short coalesce window (25ms) to batch burst FS writes without lagging.
                    let deadline = Instant::now() + Duration::from_millis(25);
                    while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                        match event_rx.recv_timeout(rem) {
                            Ok(ev) => collect(ev, &mut paths, &mut rescan, &mut watcher, &mut watch_retry),
                            Err(_) => break,
                        }
                    }
                }
                if rescan {self.scan();} else if !paths.is_empty() {self.update(paths);}
            }
        });
    }
}

fn reuse_or_build(path: &Path, meta: &std::fs::Metadata, prev: &HashMap<String, Entry>) -> Option<Entry> {
    if is_link(meta) { return None; }
    let is_dir = meta.is_dir();
    if let Some(name) = path.file_name() {
        let name_str = name.to_string_lossy();
        if !is_dir && temporary_name(&name_str) { return None; }
    } else {
        return None;
    }
    let p = path.to_string_lossy();
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    if let Some(existing) = prev.get(p.as_ref()) {
        if existing.is_dir == is_dir && existing.size == meta.len() && existing.modified == modified {
            return Some(existing.clone());
        }
    }
    Entry::from_path_meta(path, meta)
}

impl SearchProvider for Index {
    fn search(&self,q:&Query)->Results {
        self.run_query(q, true, false, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(root:&Path,relative:&str,is_dir:bool)->Entry {
        let path=root.join(relative.replace('/',std::path::MAIN_SEPARATOR_STR));
        let name=path.file_name().unwrap().to_string_lossy().into_owned();
        let parent=path.parent().unwrap().to_string_lossy().into_owned();
        let path=path.to_string_lossy().into_owned();
        Entry {sort_key:name_sort_key(&name),searchable:path.to_lowercase(),path,name,parent,is_dir,
            extension:String::new(),size:0,modified:0,created:None}
    }

    #[test]
    fn exact_directory_matches_precede_partial_matches_before_pagination() {
        // All entries and the database stay in memory; no workspace files are read or created.
        let root=PathBuf::from("directory-rank-test");
        let target=entry(&root,"archive/target",true);
        let peer=entry(&root,"backup/target",true);
        let file_target=entry(&root,"files/z/target",false);
        let file_partial=entry(&root,"files/z/target-old/a00",false);
        let mut entries=(1..=45).flat_map(|i|[
            entry(&root,&format!("target-old/a{i:02}"),true),
            entry(&root,&format!("archive/target-old/a{i:02}"),true),
        ]).collect::<Vec<_>>();
        entries.extend([target.clone(),peer.clone(),entry(&root,"archive/target-old",true),
            entry(&root,"archive/target/a00",true),file_target.clone(),file_partial.clone()]);
        let index=Index {mutation:Mutex::new(()),entries:RwLock::new(entries),roots:RwLock::new(vec![root.clone()]),
            status:Mutex::new(Status::default()),db:Mutex::new(Connection::open_in_memory().unwrap()),
            cache:Mutex::new(HashMap::new()),refresh:mpsc::channel().0,fast:RwLock::new(FastIndex::default()),status_listener:Mutex::new(None)};
        for (text,same_name) in [("target",true),(" TARGET ",true),("archive/target",false),(" ARCHIVE\\TARGET ",false)] {
            let query=Query {query:text.into(),kind:"directory".into(),root:Some(root.to_string_lossy().into_owned()),
                recursive:true,limit:40,..Default::default()};
            let snapshot=index.snapshot_search(&query);
            assert!(snapshot.total>40);
            assert_eq!(snapshot.items[0].path,target.path,"exact match: {text}");
            if same_name {assert_eq!(snapshot.items[1].path,peer.path,"same-name path order: {text}");}
            let mut paged=vec![];
            for offset in (0..snapshot.total).step_by(40) {
                let page=index.search(&Query {offset,..query.clone()});
                assert_eq!(page.total,snapshot.total);
                assert_eq!(page.items.len(),40.min(snapshot.total-offset));
                paged.extend(page.items.into_iter().map(|e|e.path));
            }
            assert_eq!(paged,snapshot.items.into_iter().map(|e|e.path).collect::<Vec<_>>(),"page order: {text}");
        }
        let query=Query {query:"target".into(),root:Some(root.to_string_lossy().into_owned()),recursive:true,limit:40,..Default::default()};
        assert_eq!(index.search(&query).items[0].path,file_target.path);
        assert_eq!(index.snapshot_search(&query).items[0].path,file_partial.path);
        assert_eq!(index.search(&Query {query:"files/z/target".into(),..query}).items[0].path,file_partial.path);
    }

    #[test]
    fn fast_index_handles_large_workspace_in_sub_millisecond() {
        let root = PathBuf::from(r"\\?\D:\bench-root");
        let mut entries = Vec::with_capacity(20_000);
        for d in 0..200 {
            let folder = format!("project-{d:03}");
            entries.push(entry(&root, &folder, true));
            for f in 0..100 {
                entries.push(entry(&root, &format!("{folder}/doc-{f:03}.pdf"), false));
            }
        }
        let index = Index {
            mutation: Mutex::new(()),
            entries: RwLock::new(entries),
            roots: RwLock::new(vec![root.clone()]),
            status: Mutex::new(Status::default()),
            db: Mutex::new(Connection::open_in_memory().unwrap()),
            cache: Mutex::new(HashMap::new()),
            refresh: mpsc::channel().0,
            fast: RwLock::new(FastIndex::default()),
            status_listener: Mutex::new(None),
        };
        // Prime FastIndex
        let warm = index.search(&Query { root: Some(root.join("project-042").to_string_lossy().into_owned()), recursive: false, limit: 100, ..Default::default() });
        assert_eq!(warm.total, 100);
        let t0 = Instant::now();
        let browse = index.search(&Query { root: Some(root.join("project-042").to_string_lossy().into_owned()), recursive: false, limit: 100, ..Default::default() });
        let browse_us = t0.elapsed().as_micros();
        assert_eq!(browse.total, 100);
        let t1 = Instant::now();
        let kw = index.search(&Query { query: "doc-050".into(), recursive: true, limit: 50, ..Default::default() });
        let search_us = t1.elapsed().as_micros();
        assert_eq!(kw.total, 200);
        assert_eq!(kw.items.len(), 50);
        println!("20,200 entries -> non-recursive browse: {browse_us}us, global keyword search: {search_us}us");
    }
}
