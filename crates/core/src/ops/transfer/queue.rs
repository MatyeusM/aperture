//! One comparison reader and one copy worker per batch. Only indices
//! and paths travel through the queues. The writer owns publication.
use super::{FsError, Job, collision, eligible, rename, resolved, taken};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const PARALLEL_BYTES: u64 = 8 * 1024 * 1024;

pub(super) fn copy_batch(
    sources: &[PathBuf],
    dest: &Path,
    job: &Job,
    completed: &mut impl FnMut(&Path),
) -> Result<Vec<PathBuf>, FsError> {
    run(sources, dest, job, completed, collision::copy_target)
}

fn run(
    sources: &[PathBuf],
    dest: &Path,
    job: &Job,
    completed: &mut impl FnMut(&Path),
    compare: impl Fn(&Path, &Path, &Job) -> Result<Option<PathBuf>, FsError> + Send,
) -> Result<Vec<PathBuf>, FsError> {
    let resolved_dest = resolved(dest);
    let mut created = Vec::new();
    let mut write = |index: usize, target: PathBuf| -> Result<(), FsError> {
        let source = &sources[index];
        if job.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        // A previous item may have claimed this name during comparison.
        let target = if taken(&target) {
            let base = dest.join(source.file_name().expect("eligible file"));
            let Some(path) = collision::copy_target(source, &base, job)? else {
                return Ok(());
            };
            path
        } else {
            target
        };
        rename::stage(source, &target, job, false)?.publish(&target)?;
        completed(source);
        created.push((index, target));
        Ok(())
    };

    std::thread::scope(|scope| -> Result<(), FsError> {
        let (send, requests) = mpsc::channel::<(usize, PathBuf)>();
        let (ready, results) = mpsc::channel();
        let mut reader = Some(move || {
            for (index, base) in requests {
                if job.is_cancelled() {
                    break;
                }
                let result = compare(&sources[index], &base, job);
                let failed = result.is_err();
                if ready.send((index, result)).is_err() || failed {
                    break;
                }
            }
        });
        for (index, source) in sources.iter().enumerate() {
            let Some(name) = eligible(source, &resolved_dest, false, job)? else {
                continue;
            };
            let base = dest.join(name);
            if sources.len() > 1
                && taken(&base)
                && std::fs::symlink_metadata(source)
                    .is_ok_and(|m| m.is_file() && m.len() >= PARALLEL_BYTES)
            {
                if let Some(task) = reader.take() {
                    scope.spawn(task);
                }
                if send.send((index, base)).is_err() {
                    break;
                }
            } else if let Some(target) = collision::copy_target(source, &base, job)? {
                write(index, target)?;
            }
        }
        drop(send);
        drop(reader);
        for (index, result) in results {
            if let Some(target) = result? {
                write(index, target)?;
            }
        }
        if job.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        Ok(())
    })?;
    created.sort_unstable_by_key(|(index, _)| *index);
    Ok(created.into_iter().map(|(_, target)| target).collect())
}

#[cfg(test)]
mod tests {
    use super::super::transfer_with;
    use super::*;
    use std::{fs, sync::atomic::Ordering, time::Duration};

    #[test]
    fn independent_copy_finishes_before_comparison_returns() {
        for identical in [true, false] {
            let src = tempfile::tempdir().unwrap();
            let dst = tempfile::tempdir().unwrap();
            let big = src.path().join("big");
            let small = src.path().join("small");
            fs::write(&small, "ready").unwrap();
            for path in [&big, &dst.path().join("big")] {
                fs::File::create(path)
                    .unwrap()
                    .set_len(PARALLEL_BYTES)
                    .unwrap();
            }
            if !identical {
                use std::io::{Seek, Write};
                let mut file = fs::OpenOptions::new().write(true).open(&big).unwrap();
                file.seek(std::io::SeekFrom::End(-1)).unwrap();
                file.write_all(&[1]).unwrap();
            }
            let job = Job::default();
            let (tx, rx) = mpsc::channel();
            let mut completed = vec![];
            let created = run(
                &[big.clone(), small.clone()],
                dst.path(),
                &job,
                &mut |path| {
                    completed.push(path.to_owned());
                    if path == small {
                        tx.send(()).unwrap();
                    }
                },
                move |source, base, job| {
                    rx.recv_timeout(Duration::from_secs(5))
                        .expect("comparison blocked the next copy");
                    collision::copy_target(source, base, job)
                },
            )
            .unwrap();
            assert_eq!(completed[0], small);
            assert_eq!(fs::read(dst.path().join("small")).unwrap(), b"ready");
            assert_eq!(job.skipped.load(Ordering::Relaxed), i32::from(identical));
            let numbered = dst.path().join("big (2)");
            if identical {
                assert!(!numbered.exists());
                assert_eq!(created, [dst.path().join("small")]);
            } else {
                assert_eq!(fs::read(&numbered).unwrap(), fs::read(&big).unwrap());
                assert_eq!(created, [numbered, dst.path().join("small")]);
            }
        }
    }

    #[test]
    fn repeated_copy_skips_original_and_numbered_matches() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let file = src.path().join("a.txt");
        let paths = std::slice::from_ref(&file);
        fs::write(&file, "first").unwrap();
        fs::write(dst.path().join("a.txt"), "first").unwrap();
        for bytes in ["first", "other", "third"] {
            fs::write(&file, bytes).unwrap();
            let copy = || transfer_with(paths, dst.path(), false, &Job::default()).unwrap();
            assert_eq!(copy().len(), usize::from(bytes != "first"));
            let job = Job::default();
            assert_eq!(
                collision::required_copy_space(paths, dst.path(), 5, &job).unwrap(),
                0
            );
            assert!(
                transfer_with(paths, dst.path(), false, &job)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(job.progress(), 1.0);
            assert_eq!(job.skipped.load(Ordering::Relaxed), 1);
        }
        assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 3);
        assert_eq!(fs::read(dst.path().join("a.txt")).unwrap(), b"first");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_collision_is_not_a_duplicate() {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let file = src.path().join("a");
        fs::write(&file, []).unwrap();
        std::os::unix::fs::symlink(&file, dst.path().join("a")).unwrap();
        let created = transfer_with(&[file], dst.path(), false, &Job::default()).unwrap();
        assert_eq!(created, [dst.path().join("a (2)")]);
    }
}
