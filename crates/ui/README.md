# aperture-ui (egui frontend)

The egui frontend for Aperture: same `aperture-core` engine as the
former Qt/QML UI, with no bridge — views read the listing model
directly, filesystem work runs on worker threads, and rendering is
glow-only.

```sh
cargo dev                                   # build and run (apps/aperture)
./scripts/install-local.sh                  # release install to ~/.local/bin
cargo run -p aperture -- /path/to/folder    # initial folder/file argument
```

Settings and theme files are shared with the former Qt build
(`$XDG_CONFIG_HOME/aperture/settings.toml`, `theme.toml`); palettes
come from the same `aperture_core::Theme` values.

## Design choices

- **Glow renderer only.** eframe is built with
  `default-features = false` + `glow`/`wayland`/`clipboard`
  (no wgpu, no x11, and no `default_fonts` — egui's bundled fonts
  are never used; `fonts.rs` starts from empty definitions and
  warns if any appear); verified with
  `cargo tree` and `ldd`). `accesskit` and `x11` were dropped for
  binary size — see Measurements.
- **Colours mix in Oklch** (`src/color.rs`): hover fills, button
  fills and shade operations interpolate perceptual lightness,
  chroma and shortest-arc hue instead of gamma-space RGB.
- **Hand-rolled easing** (`src/anim.rs`): frame-rate-independent
  exponential hover fades, retargetable ease-out-cubic animations
  for the tab bulge and snap scrolling, all gated by the settings
  motion preference. Animations request repaints only while
  unsettled; idle polling is a 100 ms channel drain.
- **Windowed views.** List and icons views paint only rows/cells
  intersecting the viewport at the animated scroll offset, clipped
  to the content rect. Wheel input accumulates into whole-row snap
  targets; the scroll anchor is a pixel offset chasing a target
  row (grid names capped at two lines — see gaps).
- **No filesystem work on the UI thread.** `src/worker.rs` runs
  scans (streamed batches + sorted final), operations, device
  enumeration, folder recounts, image decode and archive listing
  on `std::thread` workers reporting over `mpsc`, generation-tagged
  like the former bridge's scan workers. The inotify watcher
  (`FolderWatcher`) triggers quiet reloads.

Icons are the curated MDI set from `assets/icons/mdi`, embedded at
build time (`build.rs`) and rasterized with resvg at 2× display
size, tinted per use — never the system icon theme. Fonts are the
vendored Rajdhani weights. Sizes render with a thin space
(`state::format_size`): `543 MiB`, devices included.

## Parity status

Working, verified live against the former Qt build side by side:
title bar and wordmark (tracked, square aligned to the cap),
tab strip with sliding bulge outline on the accent rule, toolbar +
breadcrumbs/location-filter editor, sidebar Places + Devices with
usage bars, list view, icons view (windowed, snap scroll,
marquee), status bar
(`50 folders · 30 files · 47 hidden · 543 MiB`), empty/error/
waiting-for-drive states, inline rename/new folder/new file,
context menus, confirm/text/properties/shortcuts dialogs, toasts,
image viewer tab (fit/zoom/pan/prev-next), archive tab
(browse/extract/open), keyboard map from `docs/design.md`,
hidden-file toggle, sorting, theme switching, folder item counts,
in-app drag-and-drop (move/copy between folders, folder drop
targets, drag ghost), busy cursor while a launched window is
pending.

Known gaps vs the former Qt build:

- **Drag-out to other applications.** winit/eframe expose no
  outgoing Wayland data drag (no reachable wl_display/seat serial
  from an egui frame; a separate sctk client cannot mint the press
  serial for eframe's surface). Releasing an in-app drag outside
  the window falls back to copying `text/uri-list` paths to the
  clipboard. In-app drags (move/copy between folders) work.
  Incoming OS drops work: the window opens through Xwayland when
  `$DISPLAY` is set (winit 0.30 has no file drops on Wayland), and
  dropped files copy into the current folder.
- Frameless resize handles (tiling-WM use is unaffected).
- Hover image previews and full-name hover bubbles (only native
  tooltips on truncated names).
- Archive parsing runs in-process on a worker thread; the former
  build isolated it in the `--archive-helper` process.
- Watcher reloads replace the listing (fingerprint-final) instead
  of single-file insert/remove diffs.
- Grid row pitch is uniform (two-line name box reserved; the
  size/count text sits on the first free line after the name,
  like Qt, but rows don't shrink for one-line names).
- Sidebar does not scroll; tab strip clips instead of scrolling.
- Clipboard paste is internal + plain-text paths out; no
  `text/uri-list` paste from other apps.

## Measurements (2026-12-15, Hyprland/Wayland)

| | former Qt build | egui frontend |
| --- | --- | --- |
| Binary | 8.6 MiB | 21 MiB full features; **16.0 MiB shipped** |
| Idle PSS (home) | 122.3 MiB | **38.4 MiB** (release) |
| Idle RSS | 178.6 MiB | 90.3 MiB (release) |

The shipped build drops eframe's `accesskit` and `default_fonts`
features (egui's bundled fonts are never used; `fonts.rs` audits
for them) and embeds only the subsetted Rajdhani weights. It does
enable the `x11` backend and opens through Xwayland when `$DISPLAY`
is set, because winit 0.30 delivers no file drops on native
Wayland (photocraft does the same); that costs ~1.2 MiB over the
14.9 MiB native-only build, putting the binary at 16.0 MiB, over
the old 15 MiB budget (temporarily waived). Further size work
(build-time icon rasterization, smaller decoders,
`opt-level = "s"` package overrides) is future work.

`/usr/bin` (3,426 entries) scrolls windowed in the icons view;
only visible rows are painted, icons rasterize lazily per glyph
size, and PgUp/PgDn/Home/End drive the caret with
`ensure_visible` snapping.

## Tests

```sh
cargo test -p aperture-ui       # colour/anim/theme/shapes unit tests
cargo clippy -p aperture-ui --all-targets -- -D warnings
```
