# Handoff

## Current state

The backend and core interactions are in good shape. The interface is a
functional but **visually unfinished first pass** — large parts of the design
still need work. This document is a snapshot, not a declaration of done.

- `Main.qml` owns the window, title bar, tab strip, page stack, global
  shortcuts, toast, and dialog layer.
- Browser page: toolbar with breadcrumbs/path edit, filter, hidden toggle,
  list/icons views, sorting, refresh, new folder, sidebar, status bar,
  loading/waiting/error states, context menus, multi-select, and drag/drop.
- Archive page: internal folder navigation, whole-archive extraction, password
  prompt, unsafe-entry warning, and status message toast. Double-clicking an
  image opens the image viewer, a nested archive opens a new tab, and any other
  file opens with its default application. Each entry is extracted to a private
  cache for this. Dragging an entry into a browser folder extracts just that
  file into the destination.
- Image viewer page: one image per tab, zoom, pan, wheel/trackpad swipe,
  previous/next, copy, fit/actual-size, and arrow-key navigation. WebP is
  decoded in Rust to a uniquely named cached PNG, so switching between WebP
  images works even without Qt's optional WebP plugin.
- Sidebar: Places (Home, XDG folders including Projects, usage-ordered) and
  mounted Devices (boot mounts skipped). Device rows show a capacity bar with
  the total size label.
- Icons are generated from `@mdi/js`: `scripts/fetch-assets.py` caches all
  7,447 glyphs in the git-ignored `assets/icons/mdi-all/` and emits only the
  166 names referenced by Rust/QML source into `assets/icons/mdi/`, which the
  build embeds. They are tinted with `ColorOverlay`. All text uses the bundled
  Rajdhani weights (14 px medium minimum, 16 px base). No rounded corners.

Verified:

```sh
cargo check-all
cargo lint
cargo test-all   # 71 tests
./scripts/install-local.sh   # release build -> ~/.local/bin/aperture (7.6 MB)
cargo dev                    # = cargo run -p aperture
```

The app was launched without a virtual/hidden Qt platform and produced no QML
errors. Visual checks were provided by the user. Qt is assumed to be present
(Wayland/Quickshell desktop); it is linked dynamically.

## Visual design work still needed

The list/icons views, sidebar, toolbar, dialogs, and viewer are functional but
have only been polished in spots. Do not treat the current appearance as final:

- Overall visual pass: spacing, density, hierarchy, and alignment across all
  screens. The user has repeatedly corrected these (font weights and sizes,
  device-row geometry, outline icons, square corners, menu sizing, dialog
  chrome) and more refinements are expected.
- The icons view, image viewer, archive page, tab strip, breadcrumbs, status
  bar, context menus, and dialogs each need a proper design review. Only the
  browser list and sidebar device rows have been looked at closely so far.
- Narrow-window layout (~760 px) has not been checked.
- Loading, waiting-for-drive, empty, and error states are implemented but not
  visually reviewed.
- Window chrome for stacking desktops (title bar, controls, resize handles)
  needs a real design pass; only tiling-WM behavior has been observed.

## Open question — image thumbnails in the icons view

The user is **considering removing file previews** (e.g. PNG/WebP thumbnails
in the icons view) because they feel the previews do not add much. No decision
yet: they want to keep using the app for a while first. Do not remove them
without a follow-up; if they go, `FileGridCell.qml`'s `Image` preview path and
the WebP preview conversion usage should be revisited together.

## Known visual artifact — grey line under the toolbar

On folder change a 1–2 px line sweeps left-to-right between the toolbar and
the content. This is the indeterminate loading bar in `BrowserPage.qml`: a
full-width track colored `Theme.border` with a moving accent third. It is not
a layout bug — the row is intentionally kept at a fixed 2 px height and only
its opacity changes. If it stays distracting, remove the track `Rectangle`
(or make it transparent) and keep only a subtle accent, or drop the
indeterminate animation entirely.

## Functional gaps still open

- Viewer tabs keep the path of the image that opened them; after
  next/previous the tab title may lag. `TabsModel::sync_active` could fix it.
- Touch swipe in the image viewer is not implemented; trackpad horizontal
  wheel and arrow keys work.
- Window controls are shown only when `browser.isTiling` is false. Resize
  handles for stacking desktops are not implemented.
- `ThemeBridge.animations` is still hard-coded to true; it does not yet follow
  a reduced-motion setting.
- Git is initialized at the workspace root; work is committed in small commits
  that will be squashed before the first release.
- The user considers the backend stable but the frontend far from finished.
  Prioritize design/visual work next, not more backend features.

## Commits

- `98675e5` — initial v1 interface and archive/image support (further commits
  are listed with `git log`; the workspace was later split into
  `apps/aperture`, `crates/core`, and `crates/ui`)
- `216d9e8` — generate (do not track) MDI SVGs
- `704088c` — tree-shake generated icons from source usage
- `b22efad` — trim the icon safety net to source detection
- `9ba8a0d` — ignore Python bytecode
