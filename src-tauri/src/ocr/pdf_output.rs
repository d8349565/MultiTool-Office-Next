//! Keep rotation deltas and file identities in the journal. The previous PDF
//! lives only in the swap directory while the verified replacement is installed.
use super::{model::*, store, worker::Worker};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

const LEGACY_BACKUPS: &str = "OCR 原件备份";
const SWAP_PREFIX: &str = ".mto-ocr-";
const SWAP_SUFFIX_LEN: usize = 12;

fn is_swap_dir(name: &str) -> bool {
    name.strip_prefix(SWAP_PREFIX).is_some_and(|suffix| {
        suffix.len() == SWAP_SUFFIX_LEN && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

pub(super) fn is_internal_dir(name: &OsStr) -> bool {
    name == LEGACY_BACKUPS || name.to_str().is_some_and(is_swap_dir)
}

pub(super) fn plan(file: &OcrFileResult, source: &Path) -> Option<OcrPdfChange> {
    let turns = &file.diagnostics.as_ref()?.timings.as_ref()?.pdf_turns;
    if turns.is_empty() || !source.extension()?.eq_ignore_ascii_case("pdf") {
        return None;
    }
    Some(OcrPdfChange {
        turns: turns.clone(),
        ..Default::default()
    })
}

fn check(path: &Path, expected: &str) -> Result<(), String> {
    if store::fingerprint(path)? != expected {
        return Err("PDF 的身份或内容已变化，未覆盖任何文件".into());
    }
    Ok(())
}

// When a name is reused, NTFS can give the incoming file the creation time of
// the previous occupant. Keep the identity recorded before the move, including
// its original creation time, rather than weakening undo's fingerprint check.
#[cfg(windows)]
fn move_pdf(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    let handle = fs::OpenOptions::new()
        .access_mode(0x80 | 0x100) // read and write file attributes
        .share_mode(1 | 4) // readers and rename, no concurrent writer
        .custom_flags(0x00200000)
        .open(from)
        .map_err(|e| format!("PDF 正被占用或无法保留文件时间：{e}"))?;
    let created = handle
        .metadata()
        .and_then(|m| m.created())
        .map_err(|e| e.to_string())?;
    store::move_no_replace(from, to)?;
    let preserved = handle
        .metadata()
        .and_then(|m| m.created())
        .and_then(|actual| {
            if actual == created {
                return Ok(());
            }
            handle.set_times(fs::FileTimes::new().set_created(created))
        });
    if let Err(e) = preserved {
        store::move_no_replace(to, from)
            .map_err(|_| format!("无法恢复文件时间，请核对 {}", to.display()))?;
        return Err(format!("无法保留 PDF 文件时间：{e}"));
    }
    Ok(())
}

#[cfg(not(windows))]
use store::move_no_replace as move_pdf;

fn legacy_folder<'a>(
    item: &'a OcrRenameItem,
    change: &'a OcrPdfChange,
) -> Result<&'a Path, String> {
    let parent = Path::new(&item.original).parent().ok_or("原路径无父目录")?;
    let backup = Path::new(&change.backup);
    let folder = backup.parent().ok_or("备份路径无效")?;
    if folder != parent.join(LEGACY_BACKUPS)
        || Path::new(&item.target).parent() != Some(parent)
        || !backup
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        || !backup
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once(" - "))
            .is_some_and(|(_, id)| uuid::Uuid::parse_str(id).is_ok())
    {
        return Err("PDF 原件备份位置无效".into());
    }
    Ok(folder)
}

pub(super) struct Prepared {
    #[cfg(windows)]
    _locks: Vec<fs::File>,
    scratch: tempfile::TempDir,
}

fn paths(item: &OcrRenameItem, undo: bool) -> (&Path, &Path) {
    let original = Path::new(&item.original);
    let target = Path::new(&item.target);
    if undo {
        (target, original)
    } else {
        (original, target)
    }
}

impl Prepared {
    pub(super) fn new(
        item: &mut OcrRenameItem,
        undo: bool,
        exe: &Path,
        engine: &mut Option<Worker>,
    ) -> Result<Self, String> {
        Self::prepare(item, undo, |from, staged, turns| {
            if engine.is_none() {
                *engine = Some(Worker::spawn(exe)?);
            }
            let result = engine.as_mut().unwrap().save_upright(from, staged, turns);
            if result.is_err() {
                *engine = None;
            }
            result
        })
    }

    fn prepare(
        item: &mut OcrRenameItem,
        undo: bool,
        write: impl FnOnce(&Path, &Path, &BTreeMap<u32, u16>) -> Result<(), String>,
    ) -> Result<Self, String> {
        let (from, to) = paths(item, undo);
        let parent = from.parent().ok_or("原路径无父目录")?;
        if to.parent() != Some(parent) || parent.canonicalize().ok().as_deref() != Some(parent) {
            return Err("PDF 所在目录已变化".into());
        }
        if from != to && to.exists() {
            return Err("目标名称已被占用，未覆盖".into());
        }
        #[cfg(windows)]
        let parent_lock = crate::assistant_fs::lock_directory(parent)?;
        let scratch = tempfile::Builder::new()
            .prefix(SWAP_PREFIX)
            .rand_bytes(SWAP_SUFFIX_LEN)
            .tempdir_in(parent)
            .map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let mut locks = vec![
            parent_lock,
            crate::assistant_fs::lock_directory(scratch.path())?,
        ];
        let change = item.pdf.as_ref().ok_or("缺少 PDF 转正记录")?;
        if undo && !change.backup.is_empty() {
            let folder = legacy_folder(item, change)?;
            #[cfg(windows)]
            locks.push(crate::assistant_fs::lock_directory(folder)?);
            if folder.canonicalize().ok().as_deref() != Some(folder) {
                return Err("备份目录实际位置已变化".into());
            }
            check(Path::new(&change.backup), &item.fingerprint)
                .map_err(|e| format!("无法恢复原件，请检查「{LEGACY_BACKUPS}」：{e}"))?;
        } else {
            let staged = scratch.path().join("upright.pdf");
            let mut turns = change.turns.clone();
            if undo {
                for angle in turns.values_mut() {
                    *angle = match *angle {
                        90 | 180 | 270 => 360 - *angle,
                        _ => return Err("PDF 转正记录中的角度无效".into()),
                    };
                }
            }
            write(from, &staged, &turns)?;
            let hash = store::fingerprint(&staged)?;
            let change = item.pdf.as_mut().unwrap();
            if undo {
                change.undo_fingerprint = hash;
            } else {
                // A preview saved by an older version may still name a future backup.
                change.backup.clear();
                change.output_fingerprint = hash;
            }
        }
        item.pdf.as_mut().unwrap().swap_dir = scratch
            .path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            scratch,
            #[cfg(windows)]
            _locks: locks,
        })
    }

    // The caller has persisted "applying"/"undoing" and both fingerprints.
    pub(super) fn commit(self, item: &mut OcrRenameItem, undo: bool) -> Result<(), String> {
        let change = item.pdf.as_ref().unwrap();
        let (from, to) = paths(item, undo);
        let parked = self.scratch.path().join("previous.pdf");
        let staged = self.scratch.path().join("upright.pdf");
        let replacement = if undo && !change.backup.is_empty() {
            Path::new(&change.backup)
        } else {
            staged.as_path()
        };
        let old_hash = current_hash(item, undo);
        let new_hash = current_hash(item, !undo);
        if from != to && to.exists() {
            return Err("目标名称已被占用，未覆盖".into());
        }
        check(replacement, new_hash)?;
        check(from, old_hash)?;
        if let Err(e) = move_pdf(from, &parked) {
            if !from.exists() || parked.exists() {
                let _ = self.scratch.keep();
            }
            return Err(e);
        }
        let write = check(&parked, old_hash)
            .and_then(|_| move_pdf(replacement, to))
            .and_then(|_| check(to, new_hash));
        if let Err(e) = write {
            if move_pdf(&parked, from).is_err() {
                let _ = self.scratch.keep();
                return Err(format!(
                    "{e}。路径已发生变化，请保留并核对 {}",
                    parked.display()
                ));
            }
            return Err(e);
        }
        // Cleanup problems must not turn an installed, verified PDF into a failed rename.
        #[cfg(windows)]
        drop(self._locks);
        if let Err(e) = self.scratch.close() {
            if !item.warning.is_empty() {
                item.warning.push('；');
            }
            item.warning.push_str(&format!(
                "PDF 已保存，临时目录未清理，请检查 {}：{e}",
                change.swap_dir
            ));
        }
        Ok(())
    }
}

pub(super) fn current_hash(item: &OcrRenameItem, applied: bool) -> &str {
    if let Some(pdf) = &item.pdf {
        if applied {
            return &pdf.output_fingerprint;
        }
        if !pdf.undo_fingerprint.is_empty() {
            return &pdf.undo_fingerprint;
        }
    }
    &item.fingerprint
}

pub(super) fn update_result(file: &mut OcrFileResult, item: &OcrRenameItem, applied: bool) {
    file.path = if applied {
        item.target.clone()
    } else {
        item.original.clone()
    };
    file.fingerprint = current_hash(item, applied).into();
    if let Some(change) = &item.pdf {
        if let Some(t) = file.diagnostics.as_mut().and_then(|d| d.timings.as_mut()) {
            // A subsequent rename of the same result must not turn every page twice.
            t.pdf_turns = if applied {
                Default::default()
            } else {
                change.turns.clone()
            };
        }
    }
}

pub(super) fn recover(item: &OcrRenameItem, undo: bool) -> Result<&'static str, String> {
    let change = item.pdf.as_ref().ok_or("缺少 PDF 转正记录")?;
    if change.swap_dir.is_empty() && !change.backup.is_empty() {
        return recover_legacy(item, change, undo);
    }
    let (from, to) = paths(item, undo);
    let parent = from.parent().ok_or("原路径无父目录")?;
    if !is_swap_dir(&change.swap_dir)
        || to.parent() != Some(parent)
        || parent.canonicalize().ok().as_deref() != Some(parent)
    {
        return Err("PDF 临时目录位置无效".into());
    }
    #[cfg(windows)]
    let _parent_lock = crate::assistant_fs::lock_directory(parent)?;
    let scratch = parent.join(&change.swap_dir);
    let old_hash = current_hash(item, undo);
    let new_hash = current_hash(item, !undo);
    let installed = check(to, new_hash).is_ok();
    if scratch.try_exists().map_err(|e| e.to_string())? {
        if scratch.canonicalize().ok().as_deref() != Some(&scratch) {
            return Err("PDF 临时目录已变化，请核对文件".into());
        }
        let parked = scratch.join("previous.pdf");
        let staged = scratch.join("upright.pdf");
        {
            #[cfg(windows)]
            let _lock = crate::assistant_fs::lock_directory(&scratch)?;
            if installed {
                // A completed swap may have crashed just before TempDir cleanup.
                if check(&parked, old_hash).is_ok() {
                    fs::remove_file(&parked).map_err(|e| e.to_string())?;
                }
            } else {
                if !from.exists() && check(&parked, old_hash).is_ok() {
                    move_pdf(&parked, from)?;
                }
                if check(from, old_hash).is_ok() && check(&staged, new_hash).is_ok() {
                    fs::remove_file(&staged).map_err(|e| e.to_string())?;
                }
            }
        }
        // Never recursively remove a directory recovered from a journal.
        let _ = fs::remove_dir(&scratch);
    }
    if installed {
        return Ok(if undo { "undone" } else { "done" });
    }
    if check(from, old_hash).is_ok() {
        return Ok(if undo { "done" } else { "pending" });
    }
    Err(format!("上次 PDF 操作中断，请核对 {}", scratch.display()))
}

fn recover_legacy(
    item: &OcrRenameItem,
    change: &OcrPdfChange,
    undo: bool,
) -> Result<&'static str, String> {
    let folder = legacy_folder(item, change)?;
    let original = PathBuf::from(&item.original);
    let target = PathBuf::from(&item.target);
    let backup = Path::new(&change.backup);
    if folder.canonicalize().ok().as_deref() != Some(folder) {
        return Err("请核对原件备份目录".into());
    }
    if check(&target, &change.output_fingerprint).is_ok()
        && check(backup, &item.fingerprint).is_ok()
    {
        return Ok("done");
    }
    if !original.exists() && !target.exists() && check(backup, &item.fingerprint).is_ok() {
        // Interrupted between moves. Never overwrite a newly created file.
        move_pdf(backup, &original)?;
    }
    if check(&original, &item.fingerprint).is_ok() && !backup.exists() {
        return Ok(if undo { "undone" } else { "pending" });
    }
    Err(format!(
        "上次转正操作未完成，请核对原件备份 {}",
        backup.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(parent: &Path, same: bool) -> OcrRenameItem {
        let source = parent.join("scan.pdf");
        fs::write(&source, b"untouched original").unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86400);
            fs::File::options()
                .write(true)
                .open(&source)
                .unwrap()
                .set_times(fs::FileTimes::new().set_created(old))
                .unwrap();
        }
        OcrRenameItem {
            file_id: "fixture".into(),
            original: source.to_string_lossy().into_owned(),
            target: parent
                .join(if same { "scan.pdf" } else { "named.pdf" })
                .to_string_lossy()
                .into_owned(),
            status: "applying".into(),
            error: String::new(),
            warning: String::new(),
            fingerprint: store::fingerprint(&source).unwrap(),
            pdf: Some(OcrPdfChange {
                turns: [(1, 90), (2, 180), (3, 270)].into_iter().collect(),
                ..Default::default()
            }),
        }
    }
    fn stage(item: &mut OcrRenameItem, undo: bool) -> Prepared {
        Prepared::prepare(item, undo, |_, out, turns| {
            let expected = if undo { [270, 180, 90] } else { [90, 180, 270] };
            assert_eq!(turns.values().copied().collect::<Vec<_>>(), expected);
            fs::write(
                out,
                if undo {
                    "restored angles"
                } else {
                    "upright result"
                },
            )
            .map_err(|e| e.to_string())
        })
        .unwrap()
    }
    #[test]
    fn no_archive_and_inverse_rotation_even_when_the_name_stays_the_same() {
        for same in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let parent = folder.path().canonicalize().unwrap();
            let mut item = sample(&parent, same);
            stage(&mut item, false).commit(&mut item, false).unwrap();
            assert_eq!(recover(&item, false).unwrap(), "done");
            assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
            assert_eq!(fs::read(&item.target).unwrap(), b"upright result");
            assert!(!serde_json::to_value(&item).unwrap()["pdf"]
                .as_object()
                .unwrap()
                .contains_key("backup"));
            if !same {
                let undo = stage(&mut item, true);
                fs::write(&item.original, b"occupied").unwrap();
                assert!(undo.commit(&mut item, true).is_err());
                assert_eq!(fs::read(&item.original).unwrap(), b"occupied");
                fs::remove_file(&item.original).unwrap();
            }
            stage(&mut item, true).commit(&mut item, true).unwrap();
            assert_eq!(fs::read(&item.original).unwrap(), b"restored angles");
            assert_eq!(recover(&item, true).unwrap(), "undone");
            assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
        }
    }
    #[test]
    fn interrupted_swap_restores_source_and_changed_output_blocks_undo() {
        let folder = tempfile::tempdir().unwrap();
        let parent = folder.path().canonicalize().unwrap();
        let mut item = sample(&parent, false);
        let scratch = stage(&mut item, false).scratch.keep();
        move_pdf(Path::new(&item.original), &scratch.join("previous.pdf")).unwrap();
        assert_eq!(recover(&item, false).unwrap(), "pending");
        assert_eq!(fs::read(&item.original).unwrap(), b"untouched original");
        assert!(!scratch.exists());
        stage(&mut item, false).commit(&mut item, false).unwrap();
        let undo = stage(&mut item, true);
        fs::write(&item.target, b"user changes").unwrap();
        assert!(undo.commit(&mut item, true).is_err());
        assert_eq!(fs::read(&item.target).unwrap(), b"user changes");
        assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    }
    #[test]
    fn older_batches_still_restore_the_original() {
        let folder = tempfile::tempdir().unwrap();
        let parent = folder.path().canonicalize().unwrap();
        let mut item = sample(&parent, false);
        let backup = parent
            .join(LEGACY_BACKUPS)
            .join(format!("scan - {}.pdf", uuid::Uuid::new_v4().simple()));
        fs::create_dir(backup.parent().unwrap()).unwrap();
        move_pdf(Path::new(&item.original), &backup).unwrap();
        fs::write(&item.target, b"upright result").unwrap();
        let pdf = item.pdf.as_mut().unwrap();
        pdf.backup = backup.to_string_lossy().into_owned();
        pdf.output_fingerprint = store::fingerprint(Path::new(&item.target)).unwrap();
        assert_eq!(recover(&item, false).unwrap(), "done");
        Prepared::new(&mut item, true, Path::new("unused"), &mut None)
            .unwrap()
            .commit(&mut item, true)
            .unwrap();
        assert_eq!(fs::read(&item.original).unwrap(), b"untouched original");
        assert_eq!(recover(&item, true).unwrap(), "undone");
        assert!(!backup.exists());
    }
}
