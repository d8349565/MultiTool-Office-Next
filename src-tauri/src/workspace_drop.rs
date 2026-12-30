use crate::{index, workspace_rename, AppState, Index};
use serde::Serialize;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[cfg(windows)]
pub mod native;

// Only the OS can supply sources. An IPC request cannot add a path or replay a drop.
#[derive(Default)]
pub struct PendingDrop(Mutex<VecDeque<(Instant, Vec<PathBuf>)>>);

impl PendingDrop {
    pub fn record(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let mut drops = self.0.lock().unwrap();
        drops.retain(|(time, _)| time.elapsed() < Duration::from_secs(10));
        if drops.len() >= 16 {
            drops.pop_front();
        }
        drops.push_back((Instant::now(), paths.to_vec()));
    }

    fn take(&self, requested: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
        let mut drops = self.0.lock().unwrap();
        drops.retain(|(time, _)| time.elapsed() < Duration::from_secs(10));
        let at = drops.iter().position(|(_, paths)| paths == requested);
        at.and_then(|i| drops.remove(i))
            .map(|(_, paths)| paths)
            .ok_or_else(|| "拖入已失效，请重新拖入文件".into())
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    copied: usize,
    renamed: usize,
    skipped: usize,
    first_error: Option<String>,
}

fn stage(source: &Path, folder: &Path) -> Result<tempfile::TempPath, String> {
    #[cfg(windows)]
    {
        use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
        use windows::{core::PCWSTR, Win32::Storage::FileSystem::CopyFileW};
        // Keep the source stable and let Windows copy alternate streams (e.g. download zone).
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(0x00200000)
            .open(source)
            .map_err(|e| format!("无法读取，请检查文件权限或占用情况（{e}）"))?;
        let (_, _, attrs, _) = crate::assistant_fs::information(&file)?;
        if attrs & 0x410 != 0 {
            return Err("不复制文件夹或链接".into());
        }
        let temp = folder.join(format!(".office-{}.tmp", uuid::Uuid::new_v4()));
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let (from, to) = (wide(source), wide(&temp));
        unsafe { CopyFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), true) }
            .map_err(|e| format!("复制失败（{e}）"))?;
        tempfile::TempPath::try_from_path(temp).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let mut temp = tempfile::Builder::new()
            .suffix(".tmp")
            .tempfile_in(folder)
            .map_err(|e| e.to_string())?;
        let mut file = fs::File::open(source).map_err(|e| e.to_string())?;
        std::io::copy(&mut file, &mut temp).map_err(|e| e.to_string())?;
        Ok(temp.into_temp_path())
    }
}

fn copy_one(index: &Index, folder: &Path, source: &Path) -> Result<PathBuf, String> {
    let name = source
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("文件名无效")?;
    workspace_rename::validate_name(name)?;
    let meta = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
    if !source.is_absolute() || !meta.is_file() {
        return Err("仅支持拖入普通文件，请跳过文件夹和链接".into());
    }
    if index::temporary_name(name) {
        return Err("已跳过临时文件".into());
    }
    if index::normalize(source)?.parent() == Some(folder) {
        return Err("文件已在此目录中".into());
    }
    let mut staged = stage(source, folder)?;
    let roots = index.roots.read().unwrap();
    if !roots.iter().any(|r| folder.starts_with(r)) || index::normalize(folder)? != folder {
        return Err("工作目录已变化，请重新拖入".into());
    }
    let stem = source.file_stem().unwrap().to_string_lossy();
    let ext = source
        .extension()
        .map_or_else(String::new, |s| format!(".{}", s.to_string_lossy()));
    // Commit only a complete file. A concurrent drop cannot overwrite another copy.
    for number in 0..=9999 {
        let target = if number == 0 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({number}){ext}"))
        };
        match staged.persist_noclobber(&target) {
            Ok(()) => return Ok(target),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists || target.is_dir() => {
                staged = e.path
            }
            Err(e) => return Err(e.error.to_string()),
        }
    }
    Err("同名文件过多，请换一个文件名".into())
}

fn copy_into(index: &Index, destination: &str, paths: Vec<PathBuf>) -> Result<CopyResult, String> {
    let folder = index.authorize(destination)?;
    if !folder.is_dir() {
        return Err("请拖到文件夹或文件列表中".into());
    }
    // Prevent a directory swap through a junction during a long copy.
    #[cfg(windows)]
    let _locks = folder
        .ancestors()
        .filter(|p| p.file_name().is_some())
        .map(crate::assistant_fs::lock_directory)
        .collect::<Result<Vec<_>, _>>()?;
    if index.authorize(destination)? != folder {
        return Err("目标目录已变化，请重新拖入".into());
    }
    let mut result = CopyResult::default();
    let mut added = HashSet::new();
    let total = paths.len();
    for (i, source) in paths.into_iter().enumerate() {
        // A settings change can revoke a destination while a previous file is copying.
        // Never start the next file after revocation; copy_one also checks before commit.
        if !index
            .roots
            .read()
            .unwrap()
            .iter()
            .any(|root| folder.starts_with(root))
        {
            result.skipped += total - i;
            result.first_error = Some("工作目录已移除，已停止复制剩余文件".into());
            break;
        }
        match copy_one(index, &folder, &source) {
            Ok(target) => {
                result.copied += 1;
                result.renamed += usize::from(target.file_name() != source.file_name());
                added.insert(target);
            }
            Err(error) => {
                result.skipped += 1;
                result.first_error.get_or_insert_with(|| {
                    format!(
                        "{}：{error}",
                        source.file_name().unwrap_or_default().to_string_lossy()
                    )
                });
            }
        }
    }
    if !added.is_empty() {
        index.update(added);
    }
    Ok(result)
}

#[tauri::command]
pub async fn copy_dropped_files(
    state: tauri::State<'_, Arc<AppState>>,
    pending: tauri::State<'_, PendingDrop>,
    destination: String,
    paths: Vec<PathBuf>,
) -> Result<CopyResult, String> {
    let paths = pending.take(&paths)?;
    let index = state.index.clone();
    tauri::async_runtime::spawn_blocking(move || copy_into(&index, &destination, paths))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_the_exact_native_drop_once() {
        let drop = PendingDrop::default();
        let files = vec![PathBuf::from("original")];
        drop.record(&files);
        assert!(drop.take(&[PathBuf::from("another")]).is_err());
        assert_eq!(drop.take(&files).unwrap(), files);
        assert!(drop.take(&files).is_err());
        drop.0
            .lock()
            .unwrap()
            .push_back((Instant::now() - Duration::from_secs(12), files.clone()));
        assert!(drop.take(&files).is_err());
    }

    #[test]
    fn rapid_drops_are_claimed_independently_even_when_delivered_out_of_order() {
        let pending = PendingDrop::default();
        let a = [PathBuf::from("a")];
        let b = [PathBuf::from("b")];
        pending.record(&a);
        pending.record(&b);
        assert!(pending.take(&[a[0].clone(), b[0].clone()]).is_err());
        assert_eq!(pending.take(&b).unwrap(), b);
        assert_eq!(pending.take(&a).unwrap(), a);
        assert!(pending.take(&b).is_err());
    }

    #[test]
    fn simultaneous_same_name_drops_keep_both_contents() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("target");
        fs::create_dir(&folder).unwrap();
        let (index, _) = Index::open(tmp.path()).unwrap();
        let destination = folder.to_str().unwrap();
        index.configure(&[destination.into()]);
        std::thread::scope(|threads| {
            for name in ["one", "two"] {
                let index = &index;
                let dir = tmp.path().join(name);
                fs::create_dir(&dir).unwrap();
                let source = dir.join("note.txt");
                fs::write(&source, name).unwrap();
                threads.spawn(move || {
                    let result = copy_into(index, destination, vec![source]).unwrap();
                    assert_eq!(result.copied, 1, "{:?}", result.first_error);
                });
            }
        });
        let mut contents =
            ["note.txt", "note (1).txt"].map(|n| fs::read_to_string(folder.join(n)).unwrap());
        contents.sort();
        assert_eq!(contents, ["one", "two"]);
        assert_eq!(index.snapshot_search(&index::Query::default()).total, 2);
    }

    #[test]
    fn copies_files_without_replacing_or_moving_and_refreshes_only_the_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("目标");
        fs::create_dir(&folder).unwrap();
        let (index, _) = Index::open(tmp.path()).unwrap();
        let destination = folder.to_str().unwrap();
        index.configure(&[destination.into()]);
        let source = tmp.path().join("报告.pdf");
        let existing = folder.join("报告.pdf");
        fs::write(&source, b"new").unwrap();
        fs::write(&existing, b"old").unwrap();
        let second = tmp.path().join("README");
        fs::write(&second, b"two").unwrap();
        let r = copy_into(
            &index,
            destination,
            vec![source.clone(), folder.clone(), existing.clone(), second],
        )
        .unwrap();
        assert_eq!((r.copied, r.renamed, r.skipped), (2, 1, 2));
        assert_eq!(fs::read(&existing).unwrap(), b"old");
        assert_eq!(fs::read(&source).unwrap(), b"new");
        assert_eq!(fs::read(folder.join("报告 (1).pdf")).unwrap(), b"new");
        assert_eq!(fs::read(folder.join("README")).unwrap(), b"two");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
        assert_eq!(index.snapshot_search(&index::Query::default()).total, 2);
        assert!(copy_into(&index, tmp.path().to_str().unwrap(), vec![existing]).is_err());
    }
}
