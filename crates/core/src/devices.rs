//! Mounted local drives for the sidebar's Devices section.
//!
//! Network shares and pseudo filesystems are deliberately excluded for v1.
//! Enumerating disks can block on an unready volume, so the bridge must call
//! this from a worker, never from the Qt thread.
//!
//! Enumeration parses `/proc/self/mountinfo` directly and sizes mounts with
//! `statvfs` — no disk-enumeration dependency.

use std::path::{Path, PathBuf};

use serde::Serialize;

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

/// One parsed `/proc/self/mountinfo` entry (all mounts, unfiltered).
#[derive(Debug, Clone, PartialEq)]
struct MountInfo {
    mount_point: PathBuf,
    file_system: String,
    source: String,
    read_only: bool,
}

/// Enumerate mounted local drives. Blocking; call from a worker.
pub fn devices() -> Vec<Device> {
    let Ok(text) = std::fs::read_to_string("/proc/self/mountinfo") else {
        eprintln!("aperture: mountinfo unreadable; Devices section will be empty");
        return Vec::new();
    };

    devices_from_mountinfo(&text)
}

/// Enumerate the exact snapshot the sidebar observed. Capacity checks
/// can block so this must also run on a worker.
pub fn devices_from_mountinfo(text: &str) -> Vec<Device> {
    let mut collected: Vec<(String, Device)> = Vec::new();
    for mount in parse_mountinfo(text) {
        if !is_local_device(&mount.mount_point, &mount.file_system) {
            continue;
        }
        let Some((total_space, available_space)) = statfs_spaces(&mount.mount_point) else {
            continue;
        };

        let raw_name = mount.source.clone();
        let key = if raw_name.trim().is_empty() {
            format!("mount:{}", mount.mount_point.display())
        } else {
            raw_name.trim().to_string()
        };
        let device = Device::from_mount(&mount, total_space, available_space.min(total_space));

        // Btrfs subvolumes and bind mounts show up as separate entries for
        // one backing device. `key` is the mount source (the /dev source
        // other subvolume mounts of the same pool also report); keep only
        // the shortest mount point among entries with the same key whose
        // paths nest. Distinct drives have distinct sources, so two
        // drives that merely share a friendly label and nest (both called
        // "Backup") are both kept.
        if let Some((_, existing)) = collected.iter_mut().find(|(existing_key, existing)| {
            *existing_key == key
                && (existing.path.starts_with(&mount.mount_point)
                    || mount.mount_point.starts_with(&existing.path))
        }) {
            if mount.mount_point.as_os_str().len() < existing.path.as_os_str().len() {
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
    fn from_mount(mount: &MountInfo, total_space: u64, available_space: u64) -> Self {
        let removable = is_removable(&mount.source);
        let name = friendly_name(&mount.mount_point, &mount.source);

        let mut description = if mount.file_system.is_empty() {
            format!("Unknown filesystem · {}", mount.mount_point.display())
        } else {
            format!(
                "{} · {}",
                mount.file_system.to_uppercase(),
                mount.mount_point.display()
            )
        };
        if removable {
            description = format!("Removable · {description}");
        }
        if mount.read_only {
            description = format!("Read-only · {description}");
        }

        Self {
            // Debug escapes invalid UTF-8 distinctly, unlike display().
            id: format!("device:{:?}", mount.mount_point),
            name,
            path: mount.mount_point.clone(),
            icon: "harddisk".into(),
            description,
            detail: format!(
                "{} free of {}",
                human_size(available_space),
                human_size(total_space)
            ),
            total_label: human_size(total_space).replace(' ', "\u{2009}"),
            file_system: mount.file_system.clone(),
            total_space,
            available_space,
            removable,
            read_only: mount.read_only,
        }
    }
}

/// Parse mountinfo text. Lines without the ` - ` separator or with too
/// few fields are skipped; octal escapes in root/mountpoint/source are
/// decoded.
fn parse_mountinfo(text: &str) -> Vec<MountInfo> {
    let mut mounts = Vec::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let fields: Vec<&str> = left.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        let right_fields: Vec<&str> = right.split_whitespace().collect();
        if right_fields.len() < 2 {
            continue;
        }
        let read_only = fields[5].split(',').any(|option| option == "ro");
        mounts.push(MountInfo {
            mount_point: PathBuf::from(unescape_mount(fields[4])),
            file_system: right_fields[0].to_string(),
            source: unescape_mount(right_fields[1]),
            read_only,
        });
    }
    mounts
}

/// Decode mountinfo octal escapes (`\040` = space, `\011` = tab, …).
fn unescape_mount(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 3 < bytes.len() {
            let digits = &bytes[index + 1..index + 4];
            if digits.iter().all(|byte| (b'0'..=b'7').contains(byte)) {
                let value = digits.iter().fold(0u8, |acc, byte| acc * 8 + (byte - b'0'));
                out.push(value);
                index += 4;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(unix)]
pub(crate) fn statfs_spaces(mount: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(mount.as_os_str().as_bytes()).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c_path is NUL-terminated; stats is valid writable storage.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let total = (stats.f_blocks as u64).checked_mul(stats.f_bsize as u64)?;
    let available = (stats.f_bavail as u64).checked_mul(stats.f_bsize as u64)?;
    Some((total, available))
}

#[cfg(not(unix))]
pub(crate) fn statfs_spaces(_mount: &Path) -> Option<(u64, u64)> {
    None
}

/// `/sys/block` candidates for a device source: the device itself, the
/// disk with a trailing partition number stripped (`sda1` → `sda`), and
/// the nvme/mmcblk disk (`nvme0n1p2` → `nvme0n1`).
fn removable_candidates(source: &str) -> Vec<String> {
    let Some(base) = Path::new(source).file_name() else {
        return Vec::new();
    };
    let base = base.to_string_lossy().into_owned();
    let mut candidates = vec![base.clone()];
    let trimmed = base
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_string();
    if trimmed != base && !trimmed.is_empty() {
        candidates.push(trimmed);
    }
    if let Some(index) = base.rfind('p') {
        let suffix = &base[index + 1..];
        if !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()) {
            let disk = base[..index].to_string();
            if !candidates.contains(&disk) {
                candidates.push(disk);
            }
        }
    }
    candidates
}

fn is_removable(source: &str) -> bool {
    if !source.starts_with("/dev/") {
        return false;
    }
    removable_candidates(source).iter().any(|candidate| {
        std::fs::read_to_string(format!("/sys/block/{candidate}/removable"))
            .map(|value| value.trim() == "1")
            .unwrap_or(false)
    })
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

    #[test]
    fn mountinfo_parses_fields_and_unescapes() {
        let text = "\
24 1 0:22 / /sys rw,nosuid,nodev,noexec,relatime - sysfs sysfs rw
36 25 0:32 / / rw,relatime,space_cache=v2 - btrfs /dev/nvme0n1p2 rw,subvolid=257,subvol=/@
40 36 8:1 / /run/media/matth/My\\040Drive ro,relatime - exfat /dev/sda1 rw
garbage line without separator";
        let mounts = parse_mountinfo(text);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[1].mount_point, Path::new("/"));
        assert_eq!(mounts[1].file_system, "btrfs");
        assert_eq!(mounts[1].source, "/dev/nvme0n1p2");
        assert!(!mounts[1].read_only);
        assert_eq!(
            mounts[2].mount_point,
            Path::new("/run/media/matth/My Drive")
        );
        assert_eq!(mounts[2].file_system, "exfat");
        assert!(mounts[2].read_only);
    }

    #[test]
    fn removable_candidates_cover_partitions_and_nvme() {
        assert_eq!(removable_candidates("/dev/sda1"), ["sda1", "sda"]);
        assert!(removable_candidates("/dev/nvme0n1p2").contains(&"nvme0n1".to_string()));
        assert!(removable_candidates("/dev/mmcblk0p1").contains(&"mmcblk0".to_string()));
        assert!(!is_removable("tmpfs"));
        assert!(!is_removable("/dev/definitely-not-a-device-xyz"));
    }
}
