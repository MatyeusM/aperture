//! Human-readable file properties, computed on a worker.

use std::fs;
use std::path::Path;

use aperture_core::entry::{FileEntry, format_modified, human_size};

pub fn properties_text(path: &Path) -> String {
    let mut lines = vec![format!("Path: {}", path.display())];

    match FileEntry::from_path(path) {
        Some(entry) => {
            lines.push(format!("Type: {}", entry.kind.label()));
            if entry.is_dir {
                lines.push("Size: —".into());
            } else {
                lines.push(format!("Size: {}", human_size(entry.size)));
            }
            lines.push(format!("Modified: {}", format_modified(entry.modified)));
        }
        None => lines.push("Type: unavailable".into()),
    }

    if let Ok(metadata) = fs::symlink_metadata(path) {
        if let Ok(created) = metadata.created() {
            lines.push(format!("Created: {}", format_modified(Some(created))));
        }
        if let Ok(accessed) = metadata.accessed() {
            lines.push(format!("Accessed: {}", format_modified(Some(accessed))));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let mode = metadata.permissions().mode() & 0o777;
            lines.push(format!("Permissions: {mode:o}"));
            lines.push(format!(
                "Owner: {} ({})",
                name_for_uid(metadata.uid()),
                metadata.uid()
            ));
            lines.push(format!(
                "Group: {} ({})",
                name_for_gid(metadata.gid()),
                metadata.gid()
            ));
        }
    }

    if let Ok(target) = fs::read_link(path) {
        lines.push(format!("Link target: {}", target.display()));
    }

    lines.join("\n")
}

#[cfg(unix)]
fn name_for_uid(uid: u32) -> String {
    lookup_id("/etc/passwd", uid, 2).unwrap_or_else(|| uid.to_string())
}

#[cfg(unix)]
fn name_for_gid(gid: u32) -> String {
    lookup_id("/etc/group", gid, 2).unwrap_or_else(|| gid.to_string())
}

#[cfg(unix)]
fn lookup_id(file: &str, id: u32, field: usize) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    text.lines().find_map(|line| {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() > field && parts[field].parse::<u32>().ok() == Some(id) {
            Some(parts[0].to_string())
        } else {
            None
        }
    })
}
