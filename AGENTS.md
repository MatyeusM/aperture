# AGENTS.md — working on Aperture

This file is the map. Read it before changing code. The project optimizes for
**agent experience (AX)**, **user experience (UX)**, and **developer experience
(DX)** in that order of decision-making when trade-offs are real.

## Fast commands

```sh
cargo dev                 # build and run the app
cargo test-all            # workspace tests
cargo check-all           # type-check every target
cargo lint                # clippy with warnings denied
cargo fmt-all             # format
python3 scripts/fetch-assets.py   # refresh Rajdhani + curated MDI SVGs
./scripts/smoke.sh        # launch on the live session and capture a screenshot
```

Do not use Qt's `offscreen` platform for visual checks. Hyprland can suppress
the window entirely (0×0). Use the real session and `grim`/`hyprctl`.

## Layering (do not break this)

```
QML  ──►  cxx-qt bridge (crates/ui/src)  ──►  aperture-core
```

- `crates/core` is pure Rust and must not depend on Qt or cxx-qt.
- QML never calls `std::fs`, `std::process`, or archive libraries directly.
- The bridge translates Qt types to core types, runs slow work on a worker
  thread, and updates models/properties only on the Qt thread.
- Put logic in core when it can be tested without Qt. Add a unit test there.

## Where things live

| Area | Path |
| --- | --- |
| filesystem listing, sorting, file ops | `crates/core/src/{listing,sort,ops,entry}.rs` |
| system/compositor detection, places | `crates/core/src/{system,places}.rs` |
| mounted drives for the sidebar | `crates/core/src/devices.rs` |
| `.desktop` parsing and icon resolution | `crates/core/src/desktop.rs` |
| archive detection, listing, extraction | `crates/core/src/archive/` |
| image metadata and image directory lists | `crates/core/src/image.rs` |
| persisted settings | `crates/core/src/settings.rs` |
| QAbstractListModels and app controller | `crates/ui/src/` |
| QML module and screens | `crates/ui/qml/` |
| design tokens and visual rules | `crates/ui/qml/Theme.qml`, `docs/design.md` |
| vendored assets | `assets/` |
| desktop entry and app icon | `packaging/` |

## Invariants

1. **Never block the Qt thread.** Directory scans, archive reads/extractions,
   and file operations run on `std::thread` workers. Use the cxx-qt
   `Threading`/`qt_thread().queue(...)` pattern already used by
   `FileListModel` and `ArchiveModel`. This includes *all* filesystem calls:
   never call `std::fs`, `Path::exists`, `Path::is_dir`, or `canonicalize` on
   the Qt thread. An unready external drive can block for 5–10 seconds inside
   the kernel, and that must never freeze navigation.
2. **Navigation never waits for storage.** Changing location updates the path,
   breadcrumbs, and loading state immediately, then starts a worker. A new
   navigation always wins; it must not wait for an old scan, even one stuck on
   a sleeping drive. Bump the generation before spawning, stream results in
   batches, and discard stale batches on the Qt thread. A slow scan shows a
   loading state and, after a short delay, “Waiting for drive…” with a cancel
   action. Back, up, and typing another path stay available the whole time.
3. **Stream, don’t batch up.** Use `DirectoryScanner::next_batch` and append
   rows with insert signals. Do not hold the first batch until the whole
   directory is read. A fast scan may be buffered briefly so it appears sorted;
   a slow scan must show entries as they arrive.
4. **Models reset on the Qt thread.** Call `beginResetModel`/`endResetModel`
   (or insert/remove signals) only from a queued closure, never from a worker.
5. **Stale loads must lose.** Increment the model generation before spawning a
   worker and check it again in the queued closure. Rapid navigation is normal.
6. **Archive paths are untrusted.** Reject absolute paths, `..`, and escaping
   symlinks. Use `safe_relative_path`/`safe_join`; prefer
   `ZipFile::enclosed_name` and `tar::Entry::unpack_in`. External RAR tools are
   a documented fallback, not a place to relax validation.
7. **No desktop folder on tiling WMs.** `SystemInfo.hasDesktop` drives both the
   sidebar and the default hiding of `~/Desktop` inside Home. Do not hard-code
   `~/Desktop`.
8. **One browser tab per window.** `TabsModel` always starts with the browser
   at index 0. Folders navigate that tab; archives and images open deduplicated
   viewer tabs. The tab strip is hidden while the browser is the only tab. A
   second browser means a second application instance.
9. **One source of truth for settings.** UI state that survives restart goes
   through `aperture-core::settings::Settings`. QML only mirrors it.
10. **Accessible by construction.** Every interactive custom item needs
    `Accessible.name` (and a useful description when the name is not enough).
    Icon-only buttons must have a text alternative. Keyboard operation
    follows `docs/decisions/0001-no-focus-states-in-tabs.md`: no focus
    states or Tab stops inside tabs (keys route by mode and act on the
    current item); dialogs keep visible, trapped focus. Every action
    must remain reachable without a pointer.
11. **Respect motion preferences.** Use `Theme.duration` and
    `Theme.animations`; never scatter raw animation durations.
12. **The app must run without optional tools.** ZIP, TAR/TAR.GZ, and 7z work
    natively. RAR uses `7z`/`unrar` if present; missing tools produce a friendly,
    actionable message, not a crash.
13. **Generated assets only.** The build must not fetch fonts or icons at
    compile time. Fonts are tracked in `assets/fonts/`. `scripts/fetch-assets.py`
    caches every glyph from `@mdi/js` into the git-ignored
    `assets/icons/mdi-all/`, then emits only the names found in Rust/QML source
    into `assets/icons/mdi/` for the build to embed. Both directories are
    ignored; run the script after cloning and commit only generator changes.
14. **No Linux icon theme, with one exception.** Files, folders, places, devices,
    and UI use the curated MDI set. Only a `.desktop` file may show the icon its
    `Icon=` value names; resolve it in `desktop.rs`, never by asking Qt for a
    generic theme icon.

## Adding a feature

1. Add the smallest core API that expresses the operation, with an error type
   and a unit test.
2. Add a bridge invokable/property/model role. Keep Qt type conversion at the
   edge.
3. Add QML using existing components (`AppIcon`, `IconButton`, `Toast`,
   `ConfirmDialog`, `TextInputDialog`) before creating a new primitive.
4. Wire keyboard access and an `Accessible.name`.
5. Run `cargo fmt-all`, `cargo lint`, `cargo test-all`.
6. Run the app on the live session and check list view, icon view, keyboard
   focus, and the narrow-window layout.

## cxx-qt notes for this repo

- Build is **Cargo-only**. `build.rs` uses
  `CxxQtBuilder::new_qml_module(QmlModule::new("Aperture")...)`; do not introduce
  CMake.
- Every Rust file with a `#[cxx_qt::bridge]` must be listed in
  `crates/ui/build.rs` via `.files([...])`.
- QML files are registered with `QmlFile`; `Theme.qml` and `Icons.qml` are
  singletons. Any new uppercase QML file in the module becomes a component.
- Resource paths are rooted at `qrc:/assets/...` (see `build.rs`).
- `QAbstractListModel` overrides need the exact `#[cxx_override]` signatures
  from `file_model.rs`/`archive_model.rs`; copy them rather than inventing new
  ones.
- Generated C++ lives in `target/`; never edit it.

## QML style

- Use `Theme` tokens for color, spacing, radius, type, and motion.
- Prefer `Button`, `ItemDelegate`, and `ListView` primitives over raw
  `MouseArea` for focus and accessibility.
- Use `qsTr()` for user-facing strings.
- Use `AppIcon { name: "..." }`; only curated MDI names exist. Add a name to
  `scripts/fetch-assets.py`, rerun it, and commit the SVG. The sole exception is
  a `.desktop` file's resolved `customIcon`, which may be a file URL.
- Keep bindings declarative. Use functions for user actions, not for state that
  can be a binding.
- Animations are 120–180 ms and must be disabled when `Theme.animations` is
  false.

## Visual checks

```sh
cargo dev &
sleep 2
hyprctl clients -j | jq '.[] | select(.title|test("Aperture"))'
grim -g "$(hyprctl clients -j | jq -r '.[] | select(.title|test("Aperture")) | "\(.at[0]),\(.at[1]) \(.size[0])x\(.size[1])"')" /tmp/aperture.png
```

Inspect the screenshot before declaring UI work done. Check both list and icon
views and a narrow window (roughly 760 px wide).

## Definition of done

- `cargo check-all`, `cargo lint`, and `cargo test-all` pass.
- New core logic has tests.
- Keyboard-only path works for the change.
- Accessible names exist for new controls.
- Live screenshot checked when visuals changed.
- Docs/roadmap updated if behavior or scope changed.
