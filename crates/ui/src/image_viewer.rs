//! Single-image viewer state for one tab.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name = Camel]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, image_path)]
        #[qproperty(QString, image_url)]
        #[qproperty(QString, file_name)]
        #[qproperty(QString, info)]
        #[qproperty(QString, position_label)]
        #[qproperty(QString, error)]
        #[qproperty(QString, message)]
        #[qproperty(QString, message_kind)]
        #[qproperty(bool, loading)]
        #[qproperty(i32, count)]
        #[qproperty(i32, index)]
        type ImageViewer = super::ImageViewerRust;

        #[qinvokable]
        fn open(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn next(self: Pin<&mut Self>);

        #[qinvokable]
        fn previous(self: Pin<&mut Self>);

        #[qinvokable]
        fn copy(self: Pin<&mut Self>);

        #[qinvokable]
        fn clear_message(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for ImageViewer {}
}

use core::pin::Pin;
use std::path::{Path, PathBuf};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::image_copy::copy_image;
use crate::shared::file_uri;

/// Qt's WebP plugin is optional. Convert WebP to a cached PNG so the viewer
/// always has something it can display.
fn preview_path(path: &Path) -> (PathBuf, Option<String>) {
    let webp = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"));
    if !webp {
        return (path.to_path_buf(), None);
    }
    match aperture_core::image_convert::webp_preview(path) {
        Ok(preview) => (preview, None),
        Err(error) => (path.to_path_buf(), Some(error)),
    }
}

pub struct ImageViewerRust {
    /// Bumped on every open/show. Worker completions with an older token
    /// are stale and must not overwrite the current image's URL/info.
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    images: Vec<PathBuf>,
    image_path: QString,
    image_url: QString,
    file_name: QString,
    info: QString,
    position_label: QString,
    error: QString,
    message: QString,
    message_kind: QString,
    loading: bool,
    count: i32,
    index: i32,
}

impl Default for ImageViewerRust {
    fn default() -> Self {
        Self {
            generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            images: Vec::new(),
            image_path: QString::default(),
            image_url: QString::default(),
            file_name: QString::default(),
            info: QString::default(),
            position_label: QString::default(),
            error: QString::default(),
            message: QString::default(),
            message_kind: QString::from("info"),
            loading: false,
            count: 0,
            index: 0,
        }
    }
}

impl qobject::ImageViewer {
    pub fn open(mut self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        if path.as_os_str().is_empty() {
            return;
        }
        self.as_mut().set_loading(true);
        self.as_mut().set_error(QString::default());
        self.as_mut().set_message(QString::default());
        self.as_mut()
            .set_image_path(QString::from(path.to_string_lossy().as_ref()));
        // WebP previews are converted by the worker below; pointing the
        // Image at the raw WebP first only logs a decode error on systems
        // without Qt's WebP plugin. Leave the source empty until applied.
        let is_webp = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"));
        self.as_mut().set_image_url(if is_webp {
            QString::default()
        } else {
            QString::from(file_uri(&path))
        });
        use std::sync::atomic::Ordering;
        let generation = self.generation.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let handler_thread = thread.clone();
            let handler_generation = generation.clone();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let parent = path.parent().map(PathBuf::from).unwrap_or_default();
                let images = aperture_core::image::images_in_directory(&parent);
                let index = images.iter().position(|item| item == &path).unwrap_or(0);
                let info = aperture_core::image::info(&path)
                    .map(|info| info.label)
                    .unwrap_or_else(|| "Image".into());
                let (preview, preview_error) = preview_path(&path);
                let _ = thread.queue(move |mut object| {
                    if generation.load(Ordering::SeqCst) != token {
                        return; // superseded by a newer open/show
                    }
                    object
                        .as_mut()
                        .apply(images, index, path, preview, info, preview_error);
                });
            }));
            if outcome.is_err() && handler_generation.load(Ordering::SeqCst) == token {
                let _ = handler_thread.queue(move |mut object| {
                    object.as_mut().set_loading(false);
                    object
                        .as_mut()
                        .set_error(QString::from("The image could not be loaded"));
                });
            }
        });
    }

    pub fn next(mut self: Pin<&mut Self>) {
        if self.images.is_empty() {
            return;
        }
        let index = (self.index + 1) % self.images.len() as i32;
        self.as_mut().show(index);
    }

    pub fn previous(mut self: Pin<&mut Self>) {
        if self.images.is_empty() {
            return;
        }
        let len = self.images.len() as i32;
        let index = (self.index + len - 1) % len;
        self.as_mut().show(index);
    }

    pub fn copy(self: Pin<&mut Self>) {
        let path = PathBuf::from(self.image_path.to_string());
        if path.as_os_str().is_empty() {
            return;
        }
        use std::sync::atomic::Ordering;
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| copy_image(&path)))
                    .unwrap_or_else(|_| {
                        Err(aperture_core::error::FsError::message(
                            "Copying the image failed unexpectedly",
                        ))
                    });
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return; // the message would belong to another image now
                }
                match result {
                    Ok(()) => {
                        object.as_mut().set_message(QString::from("Image copied"));
                        object.as_mut().set_message_kind(QString::from("info"));
                    }
                    Err(error) => {
                        object
                            .as_mut()
                            .set_message(QString::from(error.to_string()));
                        object.as_mut().set_message_kind(QString::from("error"));
                    }
                }
            });
        });
    }

    pub fn clear_message(self: Pin<&mut Self>) {
        self.set_message(QString::default());
    }

    fn apply(
        mut self: Pin<&mut Self>,
        images: Vec<PathBuf>,
        index: usize,
        path: PathBuf,
        preview: PathBuf,
        info: String,
        preview_error: Option<String>,
    ) {
        let count = images.len() as i32;
        let position = if count > 0 {
            format!("{} of {}", index + 1, count)
        } else {
            String::new()
        };
        self.as_mut().rust_mut().images = images;
        self.as_mut().rust_mut().index = index as i32;
        self.as_mut()
            .set_image_path(QString::from(path.to_string_lossy().as_ref()));
        self.as_mut()
            .set_image_url(QString::from(file_uri(&preview)));
        self.as_mut().set_file_name(QString::from(
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ));
        self.as_mut()
            .set_error(QString::from(preview_error.unwrap_or_default().as_str()));
        self.as_mut().set_info(QString::from(&info));
        self.as_mut().set_position_label(QString::from(&position));
        self.as_mut().set_count(count);
        self.as_mut().set_index(index as i32);
        self.as_mut().set_loading(false);
    }

    fn show(mut self: Pin<&mut Self>, index: i32) {
        let Some(path) = self.images.get(index as usize).cloned() else {
            return;
        };
        let count = self.images.len() as i32;
        self.as_mut().rust_mut().index = index;
        self.as_mut().set_index(index);
        self.as_mut()
            .set_position_label(QString::from(format!("{} of {}", index + 1, count)));
        self.as_mut()
            .set_image_path(QString::from(path.to_string_lossy().as_ref()));
        self.as_mut().set_file_name(QString::from(
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ));
        self.as_mut().set_info(QString::from("Loading…"));
        use std::sync::atomic::Ordering;
        let generation = self.generation.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let handler_thread = thread.clone();
            let handler_generation = generation.clone();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let info = aperture_core::image::info(&path)
                    .map(|info| info.label)
                    .unwrap_or_else(|| "Image".into());
                let (preview, preview_error) = preview_path(&path);
                let _ = thread.queue(move |mut object| {
                    if generation.load(Ordering::SeqCst) != token {
                        return; // a slower load for a previous image lost the race
                    }
                    object
                        .as_mut()
                        .set_image_url(QString::from(file_uri(&preview)));
                    object
                        .as_mut()
                        .set_error(QString::from(preview_error.unwrap_or_default().as_str()));
                    object.as_mut().set_info(QString::from(&info));
                });
            }));
            if outcome.is_err() && handler_generation.load(Ordering::SeqCst) == token {
                let _ = handler_thread.queue(move |mut object| {
                    object
                        .as_mut()
                        .set_info(QString::from("Image metadata unavailable"));
                });
            }
        });
    }
}
