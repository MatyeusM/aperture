//! Only regular files in different directories are eligible for skipping.
//! Compare the actual bytes using bounded memory, never just size or dates.
use super::super::first_matching_path;
use super::{FsError, Job, resolved, taken, unique_path};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub(super) fn copy_target(
    source: &Path,
    base: &Path,
    job: &Job,
) -> Result<Option<PathBuf>, FsError> {
    let (target, duplicate) = candidate(source, base, job)?;
    if let Some(size) = duplicate {
        job.skipped.fetch_add(1, Ordering::Relaxed);
        job.done.fetch_add(1, Ordering::Relaxed);
        job.bytes.fetch_add(size as i64, Ordering::Relaxed);
        Ok(None)
    } else {
        Ok(Some(target))
    }
}

fn candidate(source: &Path, base: &Path, job: &Job) -> Result<(PathBuf, Option<u64>), FsError> {
    if !taken(base) {
        return Ok((base.into(), None));
    }
    let meta = fs::symlink_metadata(source).map_err(|e| FsError::io(source, e))?;
    if !meta.is_file() || source.parent().map(resolved) == base.parent().map(resolved) {
        return Ok((unique_path(base)?, None));
    }
    let mut matched = None;
    let path = first_matching_path(base, |path| {
        if job.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        let other = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            Err(e) => return Err(FsError::io(path, e)),
        };
        if other.is_file() && meta.len() == other.len() && equal(source, path, meta.len(), job)? {
            matched = Some(meta.len());
            return Ok(true);
        }
        Ok(false)
    })?;
    Ok((path, matched))
}

fn equal(source: &Path, target: &Path, size: u64, job: &Job) -> Result<bool, FsError> {
    let mut a = fs::File::open(source).map_err(|e| FsError::io(source, e))?;
    // An unreadable destination cannot establish equality. Keep both.
    let Ok(mut b) = fs::File::open(target) else {
        return Ok(false);
    };
    let mut left = vec![0; 65536];
    let mut right = vec![0; 65536];
    let mut remaining = size;
    while remaining > 0 {
        if job.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        let n = remaining.min(left.len() as u64) as usize;
        a.read_exact(&mut left[..n])
            .map_err(|e| FsError::io(source, e))?;
        if b.read_exact(&mut right[..n]).is_err() || left[..n] != right[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(matches!(a.read(&mut left[..1]), Ok(0)) && matches!(b.read(&mut right[..1]), Ok(0)))
}

// Only invoked if the initial estimate exceeds the available capacity.
pub fn required_copy_space(
    sources: &[PathBuf],
    dest: &Path,
    mut bytes: u64,
    job: &Job,
) -> Result<u64, FsError> {
    for source in sources {
        if job.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        if let Some(name) = source.file_name()
            && let Some(size) = candidate(source, &dest.join(name), job)?.1
        {
            bytes = bytes.saturating_sub(size);
        }
    }
    Ok(bytes)
}
