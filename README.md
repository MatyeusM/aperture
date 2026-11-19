# Aperture

Aperture is a Wayland-only, keyboard-first file manager with browsable archives
and an internal image viewer built with Rust, Qt 6, and QML.

Aperture is designed around three priorities:

- **UX** — fast navigation, clear focus, keyboard-first workflows, and an
  interface that respects the desktop it runs on.
- **AX** — the repository is set up so an agent (or a new contributor) can find
  the right layer, make a change, and verify it without guesswork.
- **DX** — one command to run, one command to test, no CMake required.

## Status

Early foundation. The first milestone is a usable browser with:

- list view and large-thumbnail icons view, natural sorting, filtering, hidden
  files
- streaming, non-blocking navigation that never waits for a sleeping drive
- places and mounted-devices sidebar with usage-ordered XDG folders
  (tiling WMs hide `Desktop`)
- copy/cut/paste, rename, new folder, trash delete, properties, open terminal
- drag and drop inside the app and to/from other applications
- browsable archives and extraction for ZIP, TAR/TAR.GZ, 7z, and RAR
- a single-image viewer with zoom, pan, next/previous, and copy to clipboard
- a TOML theme file with dark and light palettes
- keyboard shortcuts and accessible controls

See [docs/scope.md](docs/scope.md) for the product scope and
[docs/roadmap.md](docs/roadmap.md) for what is intentionally deferred.

## Build

Requirements:

- Rust stable (1.93+)
- Qt 6.8+ development packages (`Core`, `Gui`, `Qml`, `Quick`, `QuickControls2`,
  `Svg`)
- `libwebp` development files (WebP images are decoded in Rust; no Qt WebP
  plugin is required)
- a C++ compiler and pkg-config

On Arch Linux:

```sh
sudo pacman -S --needed rust qt6-base qt6-declarative qt6-svg
```

Run:

```sh
cargo dev
```

Useful aliases:

```sh
cargo test-all     # unit tests for core + UI crate
cargo lint         # clippy, warnings are errors
cargo fmt-all
```

`just` users can use the `justfile` instead.

## Architecture

```
crates/aperture-core   pure Rust: filesystem, sorting, archives, images, system detection
crates/aperture-ui     cxx-qt bridge, QAbstractListModels, QML module, main binary
assets/                vendored fonts and the curated MDI icon set
```

The UI never touches the filesystem directly. QML asks the Rust bridge for
data; the bridge delegates to `aperture-core`. Directory and archive listings
run off the Qt thread and return through a queued Qt connection.

Read [docs/architecture.md](docs/architecture.md) before changing the bridge,
and [AGENTS.md](AGENTS.md) before changing anything.

## Fonts and icons

- **Rajdhani** (SIL Open Font License) for the interface.
- **Material Design Icons** (Apache-2.0), curated to the SVGs the UI uses.
  The icon source and license live in `assets/icons/mdi/`.

Fonts are tracked in `assets/fonts/`. The script caches all `@mdi/js` glyphs
in `assets/icons/mdi-all/` and emits only the icons referenced by Rust/QML
sources into `assets/icons/mdi/` for the build to embed. Both icon directories
are git-ignored, so run this once after cloning and before the first build:

```sh
python3 scripts/fetch-assets.py
```

## License

MIT. Bundled fonts and icons keep their own licenses; see
`assets/fonts/` and `assets/icons/mdi/LICENSE`.
