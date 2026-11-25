//! Archive entry roles for QML.

use aperture_core::archive::{ArchiveEntry, detect};
use aperture_core::entry::{format_modified, human_size, is_image_extension};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QVariant};

use crate::variant;

use crate::archive_model::qobject::ArchiveModel;

const ROLE_NAME: i32 = 0x0500;
const ROLE_PATH: i32 = 0x0501;
const ROLE_IS_DIR: i32 = 0x0502;
const ROLE_SIZE: i32 = 0x0503;
const ROLE_SIZE_LABEL: i32 = 0x0504;
const ROLE_MODIFIED: i32 = 0x0505;
const ROLE_KIND: i32 = 0x0506;
const ROLE_ICON: i32 = 0x0507;
const ROLE_SAFE: i32 = 0x0508;
const ROLE_ENCRYPTED: i32 = 0x0509;
const ROLE_IS_SYMLINK: i32 = 0x050A;
const ROLE_DESCRIPTION: i32 = 0x050B;

fn icon_for(entry: &ArchiveEntry) -> &'static str {
    if entry.is_dir {
        return "folder";
    }
    if entry.is_symlink {
        return "link-variant";
    }
    let path = std::path::Path::new(&entry.path);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if is_image_extension(&extension) {
        return "file-image";
    }
    if detect(path).is_some() {
        return "zip-box";
    }
    "file"
}

fn kind_label(entry: &ArchiveEntry) -> &'static str {
    if entry.is_dir {
        "Folder"
    } else if entry.is_symlink {
        "Symbolic link"
    } else {
        "File"
    }
}

impl ArchiveModel {
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(entry) = self.listing.entries.get(index.row() as usize) else {
            return QVariant::default();
        };
        match role {
            ROLE_NAME => variant::text(&entry.name),
            ROLE_PATH => variant::text(&entry.path),
            ROLE_IS_DIR => variant::flag(entry.is_dir),
            ROLE_SIZE => variant::number(entry.size as i64),
            ROLE_SIZE_LABEL => {
                if entry.is_dir {
                    variant::text("")
                } else {
                    variant::text(&human_size(entry.size))
                }
            }
            ROLE_MODIFIED => variant::text(&format_modified(entry.modified)),
            ROLE_KIND => variant::text(kind_label(entry)),
            ROLE_ICON => variant::text(icon_for(entry)),
            ROLE_SAFE => variant::flag(entry.safe),
            ROLE_ENCRYPTED => variant::flag(entry.encrypted),
            ROLE_IS_SYMLINK => variant::flag(entry.is_symlink),
            ROLE_DESCRIPTION => variant::text(if !entry.safe {
                "Unsafe path"
            } else if entry.encrypted {
                "Encrypted"
            } else if entry.is_dir {
                "Folder inside archive"
            } else {
                "File inside archive"
            }),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (ROLE_NAME, "name"),
            (ROLE_PATH, "path"),
            (ROLE_IS_DIR, "isDir"),
            (ROLE_SIZE, "size"),
            (ROLE_SIZE_LABEL, "sizeLabel"),
            (ROLE_MODIFIED, "modified"),
            (ROLE_KIND, "kindLabel"),
            (ROLE_ICON, "iconName"),
            (ROLE_SAFE, "safe"),
            (ROLE_ENCRYPTED, "encrypted"),
            (ROLE_IS_SYMLINK, "isSymlink"),
            (ROLE_DESCRIPTION, "description"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.listing.entries.len() as i32
    }
}
