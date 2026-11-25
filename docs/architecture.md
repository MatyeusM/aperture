# Architecture

## Shape

`apps/aperture` is the shipped binary. It detects the system, loads settings
and theme through `aperture-core`, hands them to `aperture-ui`, and starts the
Qt loop. It contains no file-manager logic of its own.

The layers below have one direction of control:

```
┌─────────────────────────────────────────────────────────────┐
│ QML (crates/ui/qml)                                │
│  views, keyboard map, focus, dialogs, theme                 │
└───────────────┬─────────────────────────────────────────────┘
                │ properties, invokables, list-model roles
┌───────────────▼─────────────────────────────────────────────┐
│ cxx-qt bridge (crates/ui/src)                      │
│  AppController, SystemInfo, PlacesModel, FileListModel,     │
│  ArchiveModel; Qt-thread marshalling                         │
└───────────────┬─────────────────────────────────────────────┘
                │ plain Rust types, Result
┌───────────────▼─────────────────────────────────────────────┐
│ aperture-core                                               │
│  fs listing/ops, sorting, archives, images, system, settings │
└─────────────────────────────────────────────────────────────┘
```

`aperture-core` has no Qt dependency. That is deliberate: it is fast to test,
easy to reason about, and reusable by future frontends.

## Thread model

The Qt thread owns every QObject, model, and property. Work that can block is
spawned with `std::thread`. Directory navigation is a streaming pipeline:

1. UI calls an invokable such as `FileListModel::load`.
2. The bridge updates the browser path, breadcrumbs, and loading state
   immediately, bumps an `AtomicU64` generation, and clones a `CxxQtThread`
   handle.
3. The worker creates a `DirectoryScanner` and loops `next_batch(128)`. Creating
   the scanner and each `next()` call may block in the kernel; that is why they
   never run on the Qt thread.
4. After each batch the worker checks the generation and exits early when the
   navigation is stale.
5. The worker queues the batch with `qt_thread.queue(...)`.
6. The closure checks the generation, appends rows with
   `beginInsertRows`/`endInsertRows`, and updates the counts.
7. On completion, the accumulated entries are sorted once and the model is
   reset (or sorted incrementally) while preserving selection by path.

The generation check is the cancellation mechanism. A newer navigation makes
older results irrelevant; they are dropped without touching the model. The old
worker may remain blocked inside a kernel call on an unready drive, but it
cannot block the UI or the new scan. It exits at the next batch boundary.

No filesystem call may run on the Qt thread: not `read_dir`, not `metadata`,
not `exists`, not `is_dir`, not `canonicalize`. On a sleeping external SSD
these can take 5–10 seconds.

### Fast and slow scans

- **Fast scan:** buffer the first batches for a short window (roughly 120 ms)
  and present the sorted result once. This avoids a visible reshuffle on normal
  folders.
- **Slow scan:** flush the buffered entries and keep streaming in arrival
  order. The status bar shows progress; after about 400 ms the content area
  says “Waiting for drive…” and offers Cancel. Back, Up, and `Ctrl+L` remain
  usable.
- **Unready drive:** the kernel call may block for seconds. The worker is
  abandoned, not joined. Results that arrive later fail the generation check
  and are discarded.
- **No global scan queue.** Serializing scans behind one worker would let a
  single sleeping drive block every folder. Each navigation gets its own
  worker; stale workers are detached.

Never use a model that performs synchronous filesystem access from the Qt
thread, including `QFileSystemModel` defaults that stat paths eagerly.

## Models

- `PlacesModel` is a QML singleton `QAbstractListModel`. Home is pinned first;
  the XDG folders are ordered by persisted usage counts with the default order
  as a stable tie-break. It never stats a path while building the list.
- `DevicesModel` lists mounted local drives. Disk enumeration can block on an
  unready volume, so it runs on a worker and is applied on the Qt thread.
- `TabsModel` is a QML singleton `QAbstractListModel`. A window always has
  exactly one browser tab at index 0. Archive and image viewers are additional
  tabs, deduplicated by `(kind, path)`. There is no second browser tab and no
  split-pane mode; a second browser means a second application instance.
- `FileListModel` is instantiated by the browser. It appends streamed
  `DirectoryScanner` batches, then owns the full listing and a filtered/sorted
  view. Roles are intentionally presentation-ready (`name`, `sizeLabel`,
  `modifiedLabel`, `icon`, `customIcon`, `description`) so QML does not parse
  paths or format bytes. `customIcon` is only set for a `.desktop` file whose
  `Icon=` value resolves through the system icon theme.
- `ArchiveModel` mirrors the file model but for archive entries, with
  `needsPassword`, `format`, and an async `extractTo`.

## Tabs

Tabs are content-typed, not generic documents:

| Kind | Count | Closable | State |
| --- | --- | --- | --- |
| `browser` | exactly one | no | path, history, view mode, selection |
| `archive` | any | yes | archive path, scroll position, extraction state |
| `image` | any | yes | current image, zoom, pan |

Opening a file from the browser never creates a second browser tab. Folders
navigate the existing browser tab. Archives and images create a viewer tab, or
focus the existing tab for that path. Viewer tabs own their page instance
through a QML `Loader`, so switching tabs preserves zoom and scroll state.
Closing the last viewer returns to the browser; closing the browser closes the
window.

The browser tab is always present in the model, but the tab strip is hidden
while it is the only tab. The strip appears when the first viewer tab opens and
disappears again when the last one closes.

Role names are part of the QML contract. Rename a role only with a matching QML
change.

## System awareness

`aperture-core::system::detect` reads environment variables, not a desktop
library:

- `HYPRLAND_INSTANCE_SIGNATURE`, `SWAYSOCK`, `NIRI_SOCKET` identify common
  tiling compositors.
- `XDG_CURRENT_DESKTOP`, `XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, `DISPLAY`
  fill in the rest.
- A tiling compositor means `has_desktop = false`.

That flag controls three things:

1. the `Desktop` place is omitted from the sidebar;
2. `~/Desktop` is hidden in the Home listing by default;
3. the first-run view mode is list rather than icons.

Both list and icon views are always available. There is no “details” mode; the
two views are the product.

## Archives

Format detection is extension-based and ordered longest-first
(`.tar.gz` before `.gz`).

| Format | Listing | Extraction |
| --- | --- | --- |
| ZIP | `zip` crate | `zip` crate |
| TAR, TAR.GZ, TAR.XZ, TAR.BZ2, TAR.ZST | `tar` + decoder | `tar` |
| 7z | `sevenz-rust2` | `sevenz-rust2` |
| RAR | external `7z` (fallback `unrar`) | external tool |

Safety rules:

- names are sanitized for display (control characters removed);
- extraction rejects absolute paths, drive prefixes, `..`, and empty names;
- ZIP uses `enclosed_name`;
- TAR uses `unpack_in`, which validates traversal and symlink escapes;
- 7z entries go through `safe_relative_path`;
- RAR is delegated to a mature external extractor; the UI reports a missing
  tool instead of silently failing.

Single-stream `.gz`/`.xz`/`.bz2`/`.zst` files are not treated as archives yet;
they have no tree to browse.

## Images

`imagesize` probes dimensions from headers without decoding pixels. QML's
`Image` does the rendering, which keeps memory in Qt's image pipeline and
supports the platform's image plugins. `images_in_directory` supplies the
viewer's next/previous order.

## Settings

Settings are TOML at `$XDG_CONFIG_HOME/aperture/settings.toml` (or the platform
equivalent from `dirs`). Writes are atomic: temp file then rename. Missing or
malformed settings fall back to system-aware defaults; a corrupt file never
prevents startup.

## Resources

`build.rs` embeds:

- every registered QML file in the `Aperture` QML module;
- `assets/fonts/**/*.ttf` at `qrc:/assets/fonts/...`;
- `assets/icons/mdi/*.svg` at `qrc:/assets/icons/mdi/...`.

MDI SVGs are generated, not committed. `scripts/fetch-assets.py` caches every
glyph from `@mdi/js` into `assets/icons/mdi-all/`, scans Rust/QML sources for
icon names, and emits only those (plus `ALWAYS_INCLUDE`) into
`assets/icons/mdi/`, which `build.rs` embeds. Run the script after cloning,
before the first build. Fonts are tracked; both icon directories are ignored.
