//! Viewer tabs: the image viewer (fit/zoom/pan, prev/next) and a
//! basic archive browser over `aperture-archive`. Archive listing
//! runs in-process on a worker thread.

mod archive;
mod archive_view;
mod image;

const VIEWER_BAR_H: f32 = 46.0;
