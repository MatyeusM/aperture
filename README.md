# Aperture

Aperture is a Wayland-only, keyboard-first file manager with browsable archives
and an internal image viewer, written in Rust with an [egui](https://github.com/emilk/egui)
(eframe/glow) frontend. No Qt, no C++, no CMake — a single static binary.

Aperture is designed around three priorities:

- **UX** — fast navigation that never waits for a sleeping drive, clear
  keyboard-first workflows, and an interface that respects the desktop it
  runs on (tiling WMs included).
- **AX** — the repository is set up so an agent (or a new contributor) can find
  the right layer, make a change, and verify it without guesswork.
  See [AGENTS.md](AGENTS.md).
- **DX** — one command to run, one command to test.

## Status

A working daily-driver build for Hyprland/Wayland:

- list view and icons view, natural sorting, filtering, hidden files
- streaming, non-blocking navigation (scans run on worker threads and
  stream in batches; a slow drive shows a loading state, never a freeze)
- Growing downloads update in place. Visible subfolders are checked once
  a second and keep their current item counts while a recount runs.
- places and mounted-devices sidebar with usage-ordered XDG folders
  (tiling WMs hide `Desktop`). Empty places reappear when populated
  (checked every five seconds). The folder viewer checks for mounted
  and unmounted drives every two seconds. Mounting stays with udiskie
  or your preferred tool.
- copy/cut/paste, rename, new folder/file, trash/restore, properties,
  open-in-terminal, context menus, keyboard shortcuts throughout
- Cross-filesystem moves show byte progress after measuring the files to copy.
  Same-filesystem renames skip the directory walk.
- Executable `.sh` files and AppImages launch directly. Scripts without
  execute permission open in the associated application.
- drag and drop inside the app, and natively to/from other apps
  (Wayland data drag via a vendored, patched winit — see `patches/README.md`)
- browsable archives and safe extraction for ZIP, TAR and its compressed
  variants (gz/xz/bz2/zst), and 7z, all natively; RAR via `7z`/`unrar`
  when installed
- ZIP “Extract here” keeps a single top-level folder under its own name.
  Multiple roots share a folder named after the ZIP.
- single-image viewer with zoom, pan, next/previous; hover previews
  (2 s dwell) for images and videos — videos play via an `ffmpeg`
  frame stream when `ffmpeg` is installed
- TOML theme file with dark and light palettes (`aperture theme.toml`,
  see [docs/theme.md](docs/theme.md))

See [docs/scope.md](docs/scope.md) for the product scope and
[docs/roadmap.md](docs/roadmap.md) for what is intentionally deferred.

## Transfers

Use the × on a transfer or Ctrl+Escape in the folder viewer to cancel
the latest active transfer. Cancelling a move restores earlier renames
and discards staged copies. If a name is taken, Aperture keeps both
files and reports the conflict. Cancellation ends when finalization
begins. The rollback list lives only in memory and cannot recover a
crash or power loss. Cancelling a copy keeps completed files.

Copying a file within its folder creates a numbered duplicate. Across
folders, a collision with identical contents is skipped. Different
contents get a numbered name. Large collisions (8 MiB and up) can be
compared while other files copy.

## Build

Requirements:

- Rust stable (the repo's `rust-toolchain.toml` pins stable + rustfmt/clippy)
- a Wayland session to run in
- system libraries for the glow/Wayland build (`pkg-config`, Wayland,
  xkbcommon, OpenGL development files)

On Arch Linux:

```sh
sudo pacman -S --needed rust pkgconf wayland libxkbcommon mesa
```

First build only — fetch the curated icon set the build embeds
(the generated icon directories are git-ignored):

```sh
python3 scripts/fetch-assets.py
```

Run:

```sh
cargo dev
```

Useful aliases:

```sh
cargo test-all     # workspace unit tests
cargo lint         # clippy, warnings are errors
cargo fmt-all
python3 scripts/check-file-lines.py   # ≤300 lines of code per Rust file
```

`just` users can use the `justfile` instead. To install a release build into
`~/.local/bin/aperture` (plus its desktop entry and icon into
`~/.local/share/applications` and the hicolor icon theme, so launchers
and "Open with" see it as a file manager):

```sh
./scripts/install-local.sh
```

### Optional desktop file reveal

Firefox and other applications can ask `org.freedesktop.FileManager1`
to reveal a local download. This is separate from the default handler
for `inode/directory`. Try `aperture --select "/path/to/download"` to
open its parent and select the file without launching it.

For a standard local install, the optional PyGObject helper can take
over this desktop service for the current user. The regular installer
leaves this choice alone.

```sh
install -Dm755 packaging/aperture-filemanager1 ~/.local/libexec/aperture-filemanager1
mkdir -p ~/.local/share/dbus-1/services
sed "s|@HOME@|$HOME|" packaging/org.freedesktop.FileManager1.service > ~/.local/share/dbus-1/services/org.freedesktop.FileManager1.service
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig
```

The helper accepts local file URIs only. If another provider already
owns the bus name, sign out and back in. To return to the system
provider, remove the user service file and sign out and back in.

## Architecture

```
apps/aperture          shipped binary: thin launcher (optional initial path)
crates/ui              egui frontend: app state, worker threads, views
crates/core            pure Rust engine: filesystem, listing, ops, places,
                       devices, settings, theme, system detection
crates/archive         native archive engine (re-exported as
                       aperture_core::archive): detection, listing,
                       safe extraction, creation
assets/                tracked fonts; MDI SVGs generated by scripts/fetch-assets.py
patches/winit          vendored winit 0.30.13 + Wayland drag-and-drop backport
                       (remove when eframe moves to winit 0.31; see AGENTS.md)
```

`crates/core` has no egui/eframe dependency and is fast to test without a
display. The UI never touches the filesystem on its thread: scans, archive
reads, and file operations run on `std::thread` workers reporting over
`mpsc`, and all state changes happen on the UI thread when events drain.
Read [docs/architecture.md](docs/architecture.md) for the layering and
[AGENTS.md](AGENTS.md) before changing anything.

## Fonts and icons

- **Rajdhani** (SIL Open Font License) for the interface, embedded subsetted.
- **Material Design Icons** (Pictogrammers Free License), curated to the
  SVGs the UI uses. The script caches all `@mdi/js` glyphs in
  `assets/icons/mdi-all/` and emits only the icons referenced by Rust
  sources into `assets/icons/mdi/` for the build to embed (with the
  upstream LICENSE alongside, `assets/icons/mdi/LICENSE`).

Fonts are tracked in `assets/fonts/`; both icon directories are generated
and git-ignored, so run the fetch script once after cloning (above).

## License

MIT. Bundled fonts and icons keep their own licenses; see
`assets/fonts/` and the MDI license fetched into `assets/icons/mdi/`.
