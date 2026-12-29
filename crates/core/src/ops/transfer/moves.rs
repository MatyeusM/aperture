//! Same-filesystem renames are reversible. Cross-device sources stay
//! untouched until every copy is staged. Only the active batch is held.
use super::{FsError, Job, rename, unique_path};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

#[derive(Default)]
pub(super) struct Moves(Vec<Pending>);

struct Pending {
    source: PathBuf,
    target: PathBuf,
    action: Action,
}
enum Action {
    Renamed(fs::Metadata),
    Copied(rename::Staged),
}

/// Only walk trees expected to need staging. A rename within a filesystem
/// must stay cheap even for a very large directory.
pub(super) fn estimate(sources: &[PathBuf], destination: &Path, job: &Job) -> Vec<Option<i64>> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(unix)]
    let device = fs::metadata(destination).ok().map(|m| m.dev());
    let mut sizes = Vec::with_capacity(sources.len());
    for source in sources {
        if job.is_cancelled() {
            break;
        }
        #[cfg(not(unix))]
        let cross = false;
        #[cfg(unix)]
        let cross = fs::symlink_metadata(source).is_ok_and(|m| Some(m.dev()) != device);
        sizes.push(cross.then(|| super::measure(std::slice::from_ref(source), job).1 as i64));
    }
    job.total_bytes
        .store(sizes.iter().flatten().sum(), Ordering::Relaxed);
    sizes
}

impl Moves {
    pub(super) fn prepare(
        &mut self,
        source: &Path,
        base: &Path,
        job: &Job,
        estimate: Option<i64>,
    ) -> Result<(), FsError> {
        let target = unique_path(base)?;
        let before = fs::symlink_metadata(source).map_err(|e| FsError::io(source, e))?;
        let action = if rename::try_move(source, &target)? {
            if let Some(size) = estimate {
                job.total_bytes.fetch_sub(size, Ordering::Relaxed);
            }
            Action::Renamed(before)
        } else {
            // Bind mounts can return EXDEV even with matching device IDs.
            if estimate.is_none() {
                let bytes = super::measure(&[source.to_owned()], job).1;
                job.total_bytes.fetch_add(bytes as i64, Ordering::Relaxed);
            }
            Action::Copied(rename::stage(source, &target, job, true)?)
        };
        self.0.push(Pending {
            source: source.into(),
            target,
            action,
        });
        Ok(())
    }

    pub(super) fn finish(
        self,
        job: &Job,
        result: Result<(), FsError>,
        completed: &mut impl FnMut(&Path),
    ) -> Result<Vec<PathBuf>, FsError> {
        if !job.commit() {
            return self.undo(completed);
        }
        // Report committed renames even if another source failed.
        let mut created = Vec::new();
        let mut status = result;
        for Pending {
            source,
            target,
            action,
        } in self.0
        {
            match action {
                Action::Renamed(_) => {
                    completed(&source);
                    created.push(target);
                }
                Action::Copied(staged) if status.is_ok() => {
                    // Different sources in the batch can share a basename.
                    match unique_path(&target).and_then(|path| staged.publish(&path).map(|()| path))
                    {
                        Ok(path) => {
                            completed(&source);
                            created.push(path);
                        }
                        Err(error) => status = Err(error),
                    }
                }
                Action::Copied(_) => {}
            }
        }
        status.map(|()| created)
    }

    fn undo(self, completed: &mut impl FnMut(&Path)) -> Result<Vec<PathBuf>, FsError> {
        let mut conflicts = Vec::new();
        for Pending {
            source,
            target,
            action,
        } in self.0.into_iter().rev()
        {
            // Dropping private staging removes only our unpublished copy.
            let Action::Renamed(before) = action else {
                continue;
            };
            if !same_object(&before, &target) || rename::rename_checked(&target, &source).is_err() {
                completed(&source);
                conflicts.push(format!("{} → {}", target.display(), source.display()));
            }
        }
        if conflicts.is_empty() {
            Err(FsError::Cancelled)
        } else {
            Err(FsError::message(format!(
                "Move stopped. Could not restore: {}",
                conflicts.join(", ")
            )))
        }
    }
}

#[cfg(unix)]
fn same_object(before: &fs::Metadata, target: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(target)
        .is_ok_and(|now| before.dev() == now.dev() && before.ino() == now.ino())
}

#[cfg(not(unix))]
fn same_object(_: &fs::Metadata, _: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_restores_renamed_tree_and_files_and_discards_staging() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let job = Job::default();
        let mut moves = Moves::default();
        let a = src.path().join("a");
        let folder = src.path().join("dir");
        let b = src.path().join("b");
        fs::write(&a, "original").unwrap();
        fs::write(&b, "staged").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("inner"), "child").unwrap();
        fs::write(dst.path().join("a"), "other").unwrap();
        moves
            .prepare(&a, &dst.path().join("a"), &job, None)
            .unwrap();
        moves
            .prepare(&folder, &dst.path().join("dir"), &job, None)
            .unwrap();
        let target = dst.path().join("b");
        let staged = rename::stage(&b, &target, &job, true).unwrap();
        moves.0.push(Pending {
            source: b.clone(),
            target,
            action: Action::Copied(staged),
        });
        assert!(!a.exists() && !folder.exists());
        assert!(job.cancel());
        assert!(matches!(
            moves.finish(&job, Ok(()), &mut |_| panic!(
                "cancelled move reported success"
            )),
            Err(FsError::Cancelled)
        ));
        assert_eq!(fs::read(a).unwrap(), b"original");
        assert_eq!(fs::read(b).unwrap(), b"staged");
        assert_eq!(fs::read(folder.join("inner")).unwrap(), b"child");
        assert_eq!(fs::read(dst.path().join("a")).unwrap(), b"other");
        assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 1);
    }
    #[test]
    fn rollback_collision_preserves_both_and_continues() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let job = Job::default();
        let mut moves = Moves::default();
        for name in ["a", "b"] {
            let path = src.path().join(name);
            fs::write(&path, "original").unwrap();
            moves
                .prepare(&path, &dst.path().join(name), &job, None)
                .unwrap();
        }
        let conflict = src.path().join("b");
        fs::write(&conflict, "new").unwrap();
        assert!(job.cancel());
        let mut completed = vec![];
        let error = moves
            .finish(&job, Ok(()), &mut |p| completed.push(p.to_owned()))
            .unwrap_err();
        assert!(error.to_string().contains("Could not restore"));
        assert_eq!(fs::read(&conflict).unwrap(), b"new");
        assert_eq!(fs::read(dst.path().join("b")).unwrap(), b"original");
        assert_eq!(fs::read(src.path().join("a")).unwrap(), b"original");
        assert_eq!(completed, [conflict]);
    }
    #[test]
    fn finalization_closes_cancellation_window() {
        let job = Job::default();
        assert!(job.can_cancel());
        assert!(job.commit());
        assert!(!job.cancel());
        assert!(!job.can_cancel());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a writable /dev/shm on a different filesystem from the temporary directory"]
    fn cancel_real_cross_device_batch_then_retry() {
        use std::os::unix::fs::MetadataExt;
        let local = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir_in("/dev/shm").unwrap();
        assert_ne!(
            fs::metadata(local.path()).unwrap().dev(),
            fs::metadata(other.path()).unwrap().dev()
        );
        let dest = local.path().join("destination");
        fs::create_dir(&dest).unwrap();
        let sources = [
            local.path().join("local"),
            other.path().join("first"),
            other.path().join("second"),
        ];
        let mut moves = Moves::default();
        let job = Job::default();
        for (index, path) in sources.iter().enumerate() {
            fs::write(path, [index as u8; 4096]).unwrap();
            moves
                .prepare(path, &dest.join(path.file_name().unwrap()), &job, None)
                .unwrap();
        }
        assert!(!sources[0].exists());
        assert!(sources[1].exists() && sources[2].exists());
        assert!(job.cancel());
        assert!(matches!(
            moves.finish(&job, Ok(()), &mut |_| panic!(
                "cancelled move reported success"
            )),
            Err(FsError::Cancelled)
        ));
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        for (index, path) in sources.iter().enumerate() {
            assert_eq!(fs::read(path).unwrap(), [index as u8; 4096]);
        }
        let retry = Job::default();
        let targets = crate::ops::transfer_with(&sources, &dest, true, &retry).unwrap();
        assert_eq!(retry.total_bytes.load(Ordering::Relaxed), 8192);
        assert_eq!(retry.progress(), 1.0);
        assert_eq!(targets.len(), 3);
        for (index, path) in targets.iter().enumerate() {
            assert!(!sources[index].exists());
            assert_eq!(fs::read(path).unwrap(), [index as u8; 4096]);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires 1.4 GB free on /dev/shm, on a different filesystem from temp"]
    fn real_cross_device_folder_progress() {
        let local = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir_in("/dev/shm").unwrap();
        let folder = local.path().join("folder");
        fs::create_dir_all(folder.join("inner")).unwrap();
        let size = 1_400_000_000;
        fs::File::create(folder.join("inner/data"))
            .unwrap()
            .set_len(size)
            .unwrap();
        let sources = [folder];
        let job = Job::default();
        assert_eq!(estimate(&sources, local.path(), &job), [None]);
        std::thread::scope(|scope| {
            let worker =
                scope.spawn(|| crate::ops::transfer_with(&sources, other.path(), true, &job));
            let mut observed = false;
            while !worker.is_finished() {
                let fraction = job.progress();
                if fraction > 0.0 && fraction < 1.0 {
                    assert_eq!(job.total_bytes.load(Ordering::Relaxed), size as i64);
                    observed = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            worker.join().unwrap().unwrap();
            assert!(observed);
        });
        assert_eq!(job.progress(), 1.0);
        assert!(!sources[0].exists());
        assert_eq!(
            fs::metadata(other.path().join("folder/inner/data"))
                .unwrap()
                .len(),
            size
        );
    }

    #[test]
    fn replacement_at_destination_is_not_moved_back() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let job = Job::default();
        let mut moves = Moves::default();
        let source = src.path().join("file");
        let target = dst.path().join("file");
        fs::write(&source, "original").unwrap();
        moves.prepare(&source, &target, &job, None).unwrap();
        let relocated = dst.path().join("relocated");
        fs::rename(&target, &relocated).unwrap();
        fs::write(&target, "replacement").unwrap();
        assert!(job.cancel());
        let error = moves.finish(&job, Ok(()), &mut |_| {}).unwrap_err();
        assert!(error.to_string().contains("Could not restore"));
        assert!(!source.exists());
        assert_eq!(fs::read(target).unwrap(), b"replacement");
        assert_eq!(fs::read(relocated).unwrap(), b"original");
    }
}
