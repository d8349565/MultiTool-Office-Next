//! A corrected PDF is a different file. Keep both identities in the rename
//! journal and never replace a file that appeared after preview.
use super::{model::*, store, worker::Worker};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) const BACKUPS: &str = "OCR 原件备份";

pub(super) fn plan(file: &OcrFileResult, source: &Path) -> Option<OcrPdfChange> {
    let turns = &file.diagnostics.as_ref()?.timings.as_ref()?.pdf_turns;
    if turns.is_empty() || !source.extension()?.eq_ignore_ascii_case("pdf") {
        return None;
    }
    let stem: String = source
        .file_stem()?
        .to_string_lossy()
        .chars()
        .take(52)
        .collect();
    let backup = source
        .parent()?
        .join(BACKUPS)
        .join(format!("{stem} - {}.pdf", uuid::Uuid::new_v4().simple()));
    Some(OcrPdfChange {
        turns: turns.clone(),
        backup: backup.to_string_lossy().into_owned(),
        output_fingerprint: String::new(),
    })
}

fn check(path: &Path, expected: &str) -> Result<(), String> {
    if store::fingerprint(path)? != expected {
        return Err("PDF 或备份的身份或内容已变化，未覆盖任何文件".into());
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

fn backup_folder<'a>(
    item: &'a OcrRenameItem,
    change: &'a OcrPdfChange,
) -> Result<&'a Path, String> {
    let parent = Path::new(&item.original).parent().ok_or("原路径无父目录")?;
    let backup = Path::new(&change.backup);
    let folder = backup.parent().ok_or("备份路径无效")?;
    if folder != parent.join(BACKUPS)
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
    scratch: tempfile::TempDir,
    #[cfg(windows)]
    _locks: Vec<fs::File>,
}

impl Prepared {
    pub(super) fn new(
        item: &mut OcrRenameItem,
        undo: bool,
        exe: &Path,
        engine: &mut Option<Worker>,
    ) -> Result<Self, String> {
        let change = item.pdf.as_ref().ok_or("缺少 PDF 转正记录")?;
        let folder = backup_folder(item, change)?;
        if !undo {
            match fs::create_dir(folder) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(format!("无法创建原件备份目录：{e}")),
            }
        }
        #[cfg(windows)]
        let locks = [folder.parent().unwrap(), folder]
            .into_iter()
            .map(crate::assistant_fs::lock_directory)
            .collect::<Result<Vec<_>, _>>()?;
        if folder.canonicalize().ok().as_deref() != Some(folder) {
            return Err("备份目录实际位置已变化".into());
        }
        let scratch = tempfile::Builder::new()
            .prefix(".mto-")
            .tempdir_in(folder)
            .map_err(|e| e.to_string())?;
        if undo {
            check(Path::new(&change.backup), &item.fingerprint)
                .map_err(|e| format!("无法恢复原件，请检查「{BACKUPS}」：{e}"))?;
        } else {
            if Path::new(&change.backup).exists() {
                return Err("原件备份名称已被占用".into());
            }
            let staged = scratch.path().join("upright.pdf");
            if engine.is_none() {
                *engine = Some(Worker::spawn(exe)?);
            }
            if let Err(e) =
                engine
                    .as_mut()
                    .unwrap()
                    .save_upright(Path::new(&item.original), &staged, change)
            {
                *engine = None;
                return Err(e);
            }
            item.pdf.as_mut().unwrap().output_fingerprint = store::fingerprint(&staged)?;
        }
        Ok(Self {
            scratch,
            #[cfg(windows)]
            _locks: locks,
        })
    }

    // The caller has persisted "applying"/"undoing" and both fingerprints.
    pub(super) fn commit(self, item: &OcrRenameItem, undo: bool) -> Result<(), String> {
        let change = item.pdf.as_ref().unwrap();
        let backup = Path::new(&change.backup);
        let original = Path::new(&item.original);
        let target = Path::new(&item.target);
        let staged = self.scratch.path().join("upright.pdf");
        let (from, parked, replacement, to, old_hash, new_hash) = if undo {
            (
                target,
                staged.as_path(),
                backup,
                original,
                &change.output_fingerprint,
                &item.fingerprint,
            )
        } else {
            (
                original,
                backup,
                staged.as_path(),
                target,
                &item.fingerprint,
                &change.output_fingerprint,
            )
        };
        if from != to && to.exists() {
            return Err("目标名称已被占用，未覆盖".into());
        }
        check(replacement, new_hash)?;
        check(from, old_hash)?;
        move_pdf(from, parked)?;
        let write = check(parked, old_hash).and_then(|_| move_pdf(replacement, to));
        if let Err(e) = write {
            if move_pdf(parked, from).is_err() {
                if undo {
                    let _ = self.scratch.keep();
                }
                return Err(format!(
                    "{e}。路径已发生变化，请保留并核对 {}",
                    parked.display()
                ));
            }
            return Err(e);
        }
        // On undo the only remaining staging file is the verified, generated copy.
        Ok(())
    }
}

pub(super) fn current_hash(item: &OcrRenameItem, applied: bool) -> &str {
    if applied {
        if let Some(pdf) = &item.pdf {
            return &pdf.output_fingerprint;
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
    let folder = backup_folder(item, change)?;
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
        let backup = parent
            .join(BACKUPS)
            .join(format!("scan - {}.pdf", uuid::Uuid::new_v4().simple()));
        fs::create_dir(backup.parent().unwrap()).unwrap();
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
                turns: [(1, 90)].into_iter().collect(),
                backup: backup.to_string_lossy().into_owned(),
                output_fingerprint: String::new(),
            }),
        }
    }
    fn stage(item: &mut OcrRenameItem) -> Prepared {
        let pdf = item.pdf.as_mut().unwrap();
        let scratch = tempfile::tempdir_in(Path::new(&pdf.backup).parent().unwrap()).unwrap();
        let out = scratch.path().join("upright.pdf");
        fs::write(&out, b"upright result").unwrap();
        pdf.output_fingerprint = store::fingerprint(&out).unwrap();
        Prepared {
            scratch,
            #[cfg(windows)]
            _locks: vec![],
        }
    }
    #[test]
    fn restore_exact_original_even_when_the_name_stays_the_same() {
        for same in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let mut item = sample(&folder.path().canonicalize().unwrap(), same);
            stage(&mut item).commit(&item, false).unwrap();
            assert_eq!(recover(&item, false).unwrap(), "done");
            let backup = item.pdf.as_ref().unwrap().backup.clone();
            assert_eq!(fs::read(&backup).unwrap(), b"untouched original");
            if !same {
                fs::write(&item.original, b"occupied").unwrap();
                let undo = Prepared::new(&mut item, true, Path::new("unused"), &mut None).unwrap();
                assert!(undo.commit(&item, true).is_err());
                assert_eq!(fs::read(&item.original).unwrap(), b"occupied");
                fs::remove_file(&item.original).unwrap();
            }
            Prepared::new(&mut item, true, Path::new("unused"), &mut None)
                .unwrap()
                .commit(&item, true)
                .unwrap();
            assert_eq!(fs::read(&item.original).unwrap(), b"untouched original");
            assert_eq!(recover(&item, true).unwrap(), "undone");
            assert!(!Path::new(&backup).exists());
        }
    }
    #[test]
    fn interrupted_swap_restores_backup_and_changed_output_blocks_undo() {
        let folder = tempfile::tempdir().unwrap();
        let mut item = sample(&folder.path().canonicalize().unwrap(), false);
        let backup = item.pdf.as_ref().unwrap().backup.clone();
        let scratch = stage(&mut item);
        store::move_no_replace(Path::new(&item.original), Path::new(&backup)).unwrap();
        assert_eq!(recover(&item, false).unwrap(), "pending");
        scratch.commit(&item, false).unwrap();
        fs::write(&item.target, b"user changes").unwrap();
        let undo = Prepared::new(&mut item, true, Path::new("unused"), &mut None).unwrap();
        assert!(undo.commit(&item, true).is_err());
        assert_eq!(fs::read(&item.target).unwrap(), b"user changes");
        assert_eq!(fs::read(&backup).unwrap(), b"untouched original");
        fs::write(&backup, b"changed backup").unwrap();
        assert!(Prepared::new(&mut item, true, Path::new("unused"), &mut None).is_err());
    }
}
