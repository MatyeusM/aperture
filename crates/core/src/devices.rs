//! Mounted local drives for the sidebar's Devices section.
//!
//! Network shares and pseudo filesystems are deliberately excluded for v1.
//! Enumerating disks can block on an unready volume, so the bridge must call
//! this from a worker, never from the Qt thread.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sysinfo::Disks;

use crate::entry::human_size;

/// A mounted local drive.
#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub icon: String,
    pub description: String,
    /// Free/total summary suitable for a sidebar subtitle.
    pub detail: String,
    /// Total capacity only, e.g. `916 GiB`. The sidebar shows this on the bar.
    pub total_label: String,
    pub file_system: String,
    pub total_space: u64,
    pub available_space: u64,
    pub removable: bool,
    pub read_only: bool,
}

/// Enumerate mounted local drives. Blocking; call from a worker.
pub fn devices() -> Vec<Device> {
    let Ok(disks) = Disks::new_with_refreshed_list() else {
        eprintln!("aperture: disk enumeration failed; Devices section will be empty");
        return Vec::new();
    };

    let mut collected: Vec<(String, Device)> = Vec::new();
    for disk in &disks {
        let mount = disk.mount_point();
        let file_system = disk.file_system().to_string_lossy().to_string();
        if !is_local_device(mount, &file_system) {
            continue;
        }

        let raw_name = disk.name().to_string_lossy().to_string();
        let key = if raw_name.trim().is_empty() {
            format!("mount:{}", mount.display())
        } else {
            raw_name.trim().to_string()
        };
        let device = Device::from_disk(disk, &raw_name);

        // Btrfs subvolumes and bind mounts show up as separate entries for
        // one backing device. `key` is sysinfo's device name for the share
        // (the /dev source other subvolume mounts of the same pool also
        // report); keep only the shortest mount point among entries with
        // the same key whose paths nest. Distinct drives have distinct
        // device sources, so two drives that merely share a friendly
        // label and nest (both called "Backup") are both kept.
        if let Some((_, existing)) = collected.iter_mut().find(|(existing_key, existing)| {
            *existing_key == key
                && (existing.path.starts_with(mount) || mount.starts_with(&existing.path))
        }) {
            if mount.as_os_str().len() < existing.path.as_os_str().len() {
                *existing = device;
            }
        } else {
            collected.push((key, device));
        }
    }

    let mut devices: Vec<Device> = collected.into_iter().map(|(_, device)| device).collect();
    devices.sort_by(|a, b| {
        let a_root = a.path == Path::new("/");
        let b_root = b.path == Path::new("/");
        b_root
            .cmp(&a_root)
            .then_with(|| natord::compare(&a.name.to_lowercase(), &b.name.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    devices
}

impl Device {
    fn from_disk(disk: &sysinfo::Disk, raw_name: &str) -> Self {
        let mount = disk.mount_point();
        let file_system = disk.file_system().to_string_lossy().to_string();
        let total_space = disk.total_space();
        // Some filesystems (quotas, subvolume views) report more available
        // than total; clamp so the sidebar never shows >100% free.
        let available_space = disk.available_space().min(total_space);
        let name = friendly_name(mount, raw_name);

        let mut description = if file_system.is_empty() {
            format!("Unknown filesystem · {}", mount.display())
        } else {
            format!("{} · {}", file_system.to_uppercase(), mount.display())
        };
        if disk.is_removable() {
            description = format!("Removable · {description}");
        }
        if disk.is_read_only() {
            description = format!("Read-only · {description}");
        }

        Self {
            // Debug escapes invalid UTF-8 distinctly, unlike display().
            id: format!("device:{mount:?}"),
            name,
            path: mount.to_path_buf(),
            icon: "harddisk".into(),
            description,
            detail: format!(
                "{} free of {}",
                human_size(available_space),
                human_size(total_space)
            ),
            total_label: human_size(total_space).replace(' ', "\u{2009}"),
            file_system,
            total_space,
            available_space,
            removable: disk.is_removable(),
            read_only: disk.is_read_only(),
        }
    }
}

fn friendly_name(mount: &Path, raw_name: &str) -> String {
    if mount == Path::new("/") {
        return "System".into();
    }
    if dirs::home_dir().as_deref() == Some(mount) {
        return "Home".into();
    }

    let raw_name = raw_name.trim();
    if !raw_name.is_empty()
        && !raw_name.starts_with("/dev/")
        && raw_name != mount.display().to_string()
    {
        return raw_name.to_string();
    }

    mount
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| mount.display().to_string())
}

fn is_local_device(mount: &Path, file_system: &str) -> bool {
    let fs = file_system.to_ascii_lowercase();

    const PSEUDO_FS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "securityfs",
        "debugfs",
        "tracefs",
        "configfs",
        "fusectl",
        "mqueue",
        "hugetlbfs",
        "pstore",
        "bpf",
        "autofs",
        "efivarfs",
        "binfmt_misc",
        "overlay",
        "squashfs",
        "ramfs",
        "rpc_pipefs",
        "nsfs",
    ];
    const NETWORK_FS: &[&str] = &[
        "nfs",
        "nfs4",
        "cifs",
        "smb3",
        "sshfs",
        "fuse.sshfs",
        "davfs",
        "9p",
        "ceph",
        "glusterfs",
    ];

    if PSEUDO_FS.contains(&fs.as_str()) || NETWORK_FS.contains(&fs.as_str()) {
        return false;
    }
    if fs.starts_with("fuse.") && fs != "fuse.ntfs-3g" {
        return false;
    }

    // The boot partition is local but not a browsable drive for the sidebar.
    if mount == Path::new("/boot") || mount.starts_with("/boot/") {
        return false;
    }

    if mount == Path::new("/proc")
        || mount.starts_with("/proc/")
        || mount == Path::new("/sys")
        || mount.starts_with("/sys/")
        || mount == Path::new("/dev")
        || mount.starts_with("/dev/")
        || mount == Path::new("/snap")
        || mount.starts_with("/snap/")
        || mount.starts_with("/var/lib/docker/")
        || mount.starts_with("/var/lib/containers/")
    {
        return false;
    }

    // External drives usually live under /run/media. Only the session's
    // runtime plumbing is excluded.
    if mount == Path::new("/run")
        || mount.starts_with("/run/user/")
        || mount.starts_with("/run/credentials/")
        || mount.starts_with("/run/systemd/")
        || mount.starts_with("/run/udev/")
        || mount.starts_with("/run/lock/")
    {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudo_and_network_mounts_are_filtered() {
        assert!(!is_local_device(Path::new("/proc"), "proc"));
        assert!(!is_local_device(Path::new("/sys"), "sysfs"));
        assert!(!is_local_device(Path::new("/run/user/1000"), "tmpfs"));
        assert!(!is_local_device(Path::new("/mnt/nfs"), "nfs4"));
        assert!(!is_local_device(Path::new("/mnt/share"), "cifs"));
        assert!(!is_local_device(
            Path::new("/run/user/1000/gvfs"),
            "fuse.gvfsd-fuse"
        ));
        assert!(!is_local_device(Path::new("/snap/firefox"), "squashfs"));
        assert!(!is_local_device(Path::new("/boot"), "ext4"));
        assert!(!is_local_device(Path::new("/boot/efi"), "vfat"));
    }

    #[test]
    fn local_mounts_are_kept() {
        assert!(is_local_device(Path::new("/"), "btrfs"));
        assert!(is_local_device(Path::new("/home"), "btrfs"));
        assert!(is_local_device(Path::new("/mnt/ssd"), "ext4"));
        assert!(is_local_device(
            Path::new("/run/media/matth/Elements"),
            "exfat"
        ));
    }

    #[test]
    fn names_are_friendly() {
        assert_eq!(friendly_name(Path::new("/"), "/dev/nvme0n1p2"), "System");
        assert_eq!(
            friendly_name(Path::new("/run/media/matth/Elements"), "Elements"),
            "Elements"
        );
        assert_eq!(friendly_name(Path::new("/mnt/ssd"), "/dev/sda1"), "ssd");
        assert_eq!(friendly_name(Path::new("/mnt/ssd"), ""), "ssd");
    }

    #[test]
    fn total_label_uses_a_thin_space_before_the_unit() {
        let label = human_size(916_000_000_000).replace(' ', "\u{2009}");
        assert!(label.contains('\u{2009}'));
        assert!(!label.contains(' '));
    }
}
