# Handoff

## Current state

The v1 interface is implemented and launches on the live Wayland session.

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
cargo build --release -p aperture-ui   # 7.6 MB binary (Qt linked dynamically)
cargo run -p aperture-ui
```

The app was launched without a virtual/hidden Qt platform and produced no QML
errors. Visual checks were provided by the user. Qt is assumed to be present
(Wayland/Quickshell desktop); it is linked dynamically.

## Still open / deferred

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

## Commits

- `98675e5` — initial v1 interface and archive/image support
- `216d9e8` — generate (do not track) MDI SVGs
- `704088c` — tree-shake generated icons from source usage
- `b22efad` — trim the icon safety net to source detection
- `9ba8a0d` — ignore Python bytecode
