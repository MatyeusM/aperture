//! Extension/MIME classification of paths into [`FileKind`]s.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use super::FileKind;

// `mime_guess` parsing the same extension thousands of times is wasted work
// in large folders. Each listing worker gets its own small cache.
thread_local! {
    /// Cached MIME type for an extension.
    static MIME_CACHE: RefCell<HashMap<String, &'static str>> = RefCell::new(HashMap::new());
}

fn cached_mime(extension: &str, path: &Path) -> Option<&'static str> {
    MIME_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(mime) = cache.get(extension) {
            return Some(*mime);
        }
        let mime = mime_guess::from_path(path).first_raw();
        if let Some(mime) = mime {
            if cache.len() >= 4096 {
                cache.clear();
            }
            cache.insert(extension.to_string(), mime);
        }
        mime
    })
}

/// Case-insensitive extension match without allocating a lowercased copy:
/// classification runs for every entry in a listing.
fn extension_is(extension: &str, choices: &[&str]) -> bool {
    choices
        .iter()
        .any(|choice| extension.eq_ignore_ascii_case(choice))
}

/// Classify a path by extension, with a MIME fallback for unknown types.
pub fn kind_for(path: &Path, is_dir: bool, metadata: &fs::Metadata) -> FileKind {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    kind_for_extension(path, extension, is_dir, metadata)
}

pub(super) fn kind_for_extension(
    path: &Path,
    extension: &str,
    is_dir: bool,
    metadata: &fs::Metadata,
) -> FileKind {
    if is_dir {
        return FileKind::Folder;
    }

    if crate::archive::detect(path).is_some() {
        return FileKind::Archive;
    }

    if extension.eq_ignore_ascii_case("desktop") {
        return FileKind::Desktop;
    }

    if is_image_extension(extension) {
        return FileKind::Image;
    }
    if extension_is(
        extension,
        &[
            "mp4", "mkv", "webm", "mov", "avi", "m4v", "mpg", "mpeg", "ogv",
        ],
    ) {
        return FileKind::Video;
    }
    if extension_is(
        extension,
        &[
            "mp3", "flac", "ogg", "oga", "wav", "m4a", "opus", "aac", "wma", "mid",
        ],
    ) {
        return FileKind::Audio;
    }
    if extension.eq_ignore_ascii_case("pdf") {
        return FileKind::Pdf;
    }
    if extension_is(extension, &["xls", "xlsx", "ods", "csv"]) {
        return FileKind::Spreadsheet;
    }
    if extension_is(extension, &["ppt", "pptx", "odp"]) {
        return FileKind::Presentation;
    }
    if extension_is(extension, &["doc", "docx", "odt", "rtf", "pages", "epub"]) {
        return FileKind::Document;
    }
    #[cfg(unix)]
    if extension.eq_ignore_ascii_case("sh") && metadata.is_file() {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            return FileKind::Executable;
        }
    }
    if extension_is(
        extension,
        &[
            "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "c", "h", "cc", "cpp", "cxx",
            "hpp", "cs", "go", "java", "kt", "kts", "rb", "php", "sh", "bash", "zsh", "fish",
            "lua", "sql", "html", "htm", "css", "scss", "sass", "json", "yaml", "yml", "toml",
            "xml", "ini", "conf", "nix", "vue", "svelte", "swift", "dart", "zig", "ex", "exs",
            "erl", "hrl", "hs", "ml", "clj", "cljs", "vim",
        ],
    ) {
        return FileKind::Code;
    }
    if extension_is(
        extension,
        &["txt", "md", "markdown", "rst", "log", "org", "tex", "adoc"],
    ) {
        return FileKind::Text;
    }
    if extension_is(extension, &["ttf", "otf", "woff", "woff2"]) {
        return FileKind::Font;
    }
    if extension_is(extension, &["iso", "img", "dmg", "vhd", "vhdx"]) {
        return FileKind::DiskImage;
    }

    // Windows programs run here via Wine (see `launch_executable`); they
    // need no +x bit, and must not fall through to the desktop opener,
    // which resolves `.exe` to an archiver on some systems.
    if extension_is(extension, &["exe", "msi", "bat", "cmd", "com"]) {
        return FileKind::Executable;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            return FileKind::Executable;
        }
    }

    if let Some(mime) = cached_mime(extension, path) {
        if mime.starts_with("image/") {
            return FileKind::Image;
        }
        if mime.starts_with("video/") {
            return FileKind::Video;
        }
        if mime.starts_with("audio/") {
            return FileKind::Audio;
        }
        if mime.starts_with("text/") {
            return FileKind::Text;
        }
    }

    FileKind::Other
}

pub fn is_image_extension(extension: &str) -> bool {
    extension_is(
        extension,
        &[
            "png", "jpg", "jpeg", "jpe", "gif", "webp", "bmp", "tif", "tiff", "ico", "svg", "svgz",
            "avif", "heic", "heif", "qoi", "jxl", "exr", "hdr", "tga", "pnm", "ppm", "pgm", "pbm",
            "dds",
        ],
    )
}
