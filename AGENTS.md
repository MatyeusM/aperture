# AGENTS.md — working on Aperture

This file is the map. Read it before changing code. The project optimizes for
**agent experience (AX)**, **user experience (UX)**, and **developer experience
(DX)** in that order of decision-making when trade-offs are real.

## Check the winit patch every 7 days

**Last verified 2026-12-28** — patch still needed. Stable eframe and
egui-winit 0.38.1 still depend on winit 0.30.13.

While `patches/winit` exists, compare the local date with the date above
at the start of each session. If fewer than 7 days have passed, skip the
routine check. Otherwise, check whether upstream can replace the patch.
After verification, update the date and finding above. Leave the date
unchanged if verification fails so the next session retries.

Run `cargo tree -p aperture-ui -i winit` and compare the resolved
versions with the latest stable releases of [eframe](https://docs.rs/crate/eframe/latest),
[egui-winit](https://docs.rs/crate/egui-winit/latest) and
[winit](https://docs.rs/crate/winit/latest). Check the released dependency
manifests and APIs for both incoming drops and outgoing native Wayland drags.
A winit release alone is insufficient.

If migration looks viable, flag it to the user and follow the **Patched winit**
checklist below before removing anything. Keep the patch until both directions
pass live testing. If upstream is unreachable, mark the check unverified and
continue the requested task. Remove this reminder when the patch is retired.

## Fast commands

```sh
cargo dev                 # build and run the app
cargo test-all            # workspace tests
cargo check-all           # type-check every target
cargo lint                # clippy with warnings denied
cargo fmt-all             # format
python3 scripts/check-file-lines.py   # 300-lines-of-code-per-file rule
python3 scripts/fetch-assets.py   # refresh Rajdhani + curated MDI SVGs
./scripts/smoke.sh        # launch on the live session and capture a screenshot
```

Do visual checks on the real session with `grim`/`hyprctl`, never headless:
Hyprland can suppress a headless window entirely (0×0).

## Layering (do not break this)

```
egui views (crates/ui/src)  ──►  aperture-core
```

- `crates/core` is pure Rust and must not depend on egui/eframe.
- Views never call `std::fs`, `std::process`, or archive libraries directly.
- Workers (`crates/ui/src/worker.rs` + `worker/` children) run slow work on
  `std::thread`s and report over `mpsc`; all state changes happen on the UI
  thread when the events are drained.
- Put logic in core when it can be tested without a GUI. Add a unit test there.

## Where things live

| Area | Path |
| --- | --- |
| filesystem listing, sorting, file ops | `crates/core/src/{listing,sort,ops,entry}.rs` |
| system/compositor detection, places | `crates/core/src/{system,places}.rs` |
| places, trash and mounted drive refresh | `crates/ui/src/worker/sidebar.rs`, `crates/core/src/{devices,places}.rs` |
| folder viewer regression tests | `crates/ui/src/app/tests.rs` |
| `.desktop` parsing and icon resolution | `crates/core/src/desktop.rs` |
| archive detection, listing, extraction | `crates/core/src/archive/` |
| image metadata and image directory lists | `crates/core/src/image.rs` |
| persisted settings | `crates/core/src/settings.rs` |
| egui app state, workers, views | `crates/ui/src/` (`app.rs`, `worker.rs`, `views/`) |
| design tokens and visual rules | `crates/ui/src/theme.rs`, `docs/design.md` |
| vendored assets | `assets/` |
| desktop entry and app icon | `packaging/` |

## Invariants

1. **Never block the UI thread.** Directory scans, archive reads/extractions,
   and file operations run on `std::thread` workers reporting over `mpsc`
   (see `crates/ui/src/worker.rs`). This includes *all* filesystem calls:
   never call `std::fs`, `Path::exists`, `Path::is_dir`, or `canonicalize` on
   the UI thread. An unready external drive can block for 5–10 seconds inside
   the kernel, and that must never freeze navigation.
2. **Navigation never waits for storage.** Changing location updates the path,
   breadcrumbs, and loading state immediately, then starts a worker. A new
   navigation always wins; it must not wait for an old scan, even one stuck on
   a sleeping drive. Bump the generation before spawning, stream results in
   batches, and discard stale batches on the UI thread. A slow scan shows a
   loading state and, after a short delay, “Waiting for drive…” until navigation supersedes the scan.
   Back, up, and typing another path stay available the whole time.
3. **Stream, don’t batch up.** Use `DirectoryScanner::next_batch` and append
   rows as batches arrive. Do not hold the first batch until the whole
   directory is read. The worker then sends one sorted final listing; a
   slow scan shows entries as they arrive, a fast scan ends sorted.
4. **State changes only on the UI thread.** Workers send messages; the UI
   applies them in `drain_events` and paints. Never mutate app state from a
   worker thread.
5. **Stale loads must lose.** Increment the model generation before spawning a
   worker and check it again when draining events. Rapid navigation is normal.
6. **Archive paths are untrusted.** Reject absolute paths, `..`, and escaping
   symlinks. Use `safe_relative_path`/`safe_join`; prefer
   `ZipFile::enclosed_name` and `tar::Entry::unpack_in`. External RAR tools are
   a documented fallback, not a place to relax validation.
7. **No desktop folder on tiling WMs.** `SystemInfo.hasDesktop` drives both the
   sidebar and the default hiding of `~/Desktop` inside Home. Do not hard-code
   `~/Desktop`.
8. **One browser tab per window.** The tab list always starts with the browser
   at index 0. Folders navigate that tab; archives and images open deduplicated
   viewer tabs. The tab strip is hidden while the browser is the only tab. A
   second browser means a second application instance.
9. **One source of truth for settings.** UI state that survives restart goes
   through `aperture-core::settings::Settings`. Views only mirror it.
10. **Accessible by construction.** Every icon-only button needs a text
    alternative (hover label today; the accesskit tree is a known gap —
    see `crates/ui/README.md`). Keyboard operation
    follows `docs/decisions/0001-no-focus-states-in-tabs.md`: no focus
    states or Tab stops inside tabs (keys route by mode and act on the
    current item); dialogs keep visible, trapped focus. Every action
    must remain reachable without a pointer.
11. **Respect motion preferences.** Use `Tokens::duration` (gated by
    `Settings.animations`); never scatter raw animation durations.
12. **The app must run without optional tools.** ZIP, TAR/TAR.GZ, and 7z work
    natively. RAR uses `7z`/`unrar` if present; missing tools produce a friendly,
    actionable message, not a crash.
13. **Generated assets only.** The build must not fetch fonts or icons at
    compile time. Fonts are tracked in `assets/fonts/`. `scripts/fetch-assets.py`
    caches every glyph from `@mdi/js` into the git-ignored
    `assets/icons/mdi-all/`, then emits only the names found in Rust source
    into `assets/icons/mdi/` for the build to embed. Both directories are
    ignored; run the script after cloning and commit only generator changes.
14. **No Linux icon theme, no exceptions.** Files, folders, places, devices,
    and UI — `.desktop` files included — use the curated MDI set. A `.desktop`
    file's `Icon=` value is for launching only, never for display; never ask
    the system icon theme for a generic theme icon.
15. **Max 300 lines of code per file.** Clippy cannot express this, so
    `scripts/check-file-lines.py` gates it (wired into `just check`/`just
    lint` and CI). Counting skips blank lines, comments (markers inside
    strings/raw strings/char literals are not comments), and test code
    (`#[cfg(test)]`/`#[test]` items). Scope is Rust under `apps/` and
    `crates/`; vendored `patches/` is out of scope. A file over the limit
    becomes a parent module plus child modules (keep type definitions in
    the parent so children can still see parent privates; re-export the
    children's public items from the parent so existing paths keep
    working). Do not game the count by collapsing lines or moving code
    into comments/strings.

## Folder viewer

- Quiet refreshes preserve active edits, filters and cursor identity.
  Coalesce watcher events during scans and while another tab is active.
  Only explicit file opens may launch programs. Restore and history
  navigation are directory-only.
- Transfer cleanup owns only private staging paths. Publish without
  replacement and retain published copies if source cleanup fails.
- Cancelled moves restore earlier renames without replacement and discard
  cross-device staging. Keep rollback data in memory only. Verify with
  `cargo test -p aperture-core cancel_real_cross_device_batch_then_retry -- --ignored`
  when /dev/shm and the temporary directory are writable on different devices.
- Keep mount observation read-only. Independent workers probe places
  and monitor mount changes even when the folder viewer is idle.

## Adding a feature

1. Add the smallest core API that expresses the operation, with an error type
   and a unit test.
2. Add a worker function (`crates/ui/src/worker/` children) if the feature
   can block, plus a `MenuAction`/view hook in `crates/ui/src/app/`.
3. Paint with existing helpers (`views/mod.rs` buttons, `shapes::chamfer`,
   `paint_tracked_text`) before creating a new primitive.
4. Wire keyboard access and a text alternative for icon-only controls.
5. Run `cargo fmt-all`, `cargo lint`, `cargo test-all`.
6. Run the app on the live session and check list view, icon view, keyboard
   focus, and the narrow-window layout.

## egui notes for this repo

- Build is **Cargo-only**. `apps/aperture` is binding glue: it parses
  the optional initial path and calls `aperture_ui::run()`; all UI
  state and painting live in `crates/ui`.
- eframe is **glow-only**: `default-features = false` plus
  `glow`/`wayland`/`clipboard` in `crates/ui/Cargo.toml`. Do not
  enable `wgpu` (binary size) or `default_fonts` (egui's bundled
  fonts must never be used; `fonts.rs` audits for them). Native
  Wayland drag-and-drop comes from the vendored patched winit in
  `patches/winit` (workspace `[patch.crates-io]`) — drop it when
  eframe moves to winit 0.31.
- The window is frameless (`ViewportBuilder::with_decorations(false)`);
  title-bar drag and window controls go through `ViewportCommand`.
- egui 0.38: `eframe::App` is `logic()` (drain worker events, no
  painting) + `ui(&mut Ui, &mut Frame)` (paint). `FontId` is not
  `Copy`; helpers take `&FontId`. `Id::new` is deprecated in favour
  of `Id::unique`.
- Fonts are embedded with `include_bytes!` from `assets/fonts/`;
  icons are embedded by `crates/ui/build.rs` from
  `assets/icons/mdi/` (see `scripts/fetch-assets.py`).
- Views paint with the immediate `Painter` and clipped child UIs;
  only visible rows/cells are drawn (windowed list/grid). Repaint
  requests must stop when animations settle (`anim.rs`).

## Patched winit (Wayland drag-and-drop) — remove when eframe moves to 0.31

Native Wayland drag-and-drop (incoming drops and outgoing drags)
comes from a **vendored, patched winit 0.30.13** in `patches/winit`,
wired via `[patch.crates-io]` in the workspace `Cargo.toml`.
Stock winit 0.30 (what eframe 0.38 pins) has no Wayland DnD at all:
no incoming `DroppedFile` events, and no way to start an outgoing
drag (the seat serial needed for `wl_data_device.start_drag` is
not reachable through eframe/winit public APIs). The patch is
[FairyHmm/winit](https://github.com/FairyHmm/winit) commit
`96547a07cb946e19b1ad56007dafa0a890f38cf2` (based directly on
0.30.13; see emilk/egui#8805), vendored so the build is offline
and reproducible. App code uses exactly two entry points:
`winit::start_drag_files(paths, None)` in
`crates/ui/src/views/browser/drag.rs` (`start_external_drag`) and
egui's `raw.dropped_files`/`hovered_files` for incoming drops.

**Before removing it, check:**

1. The eframe version in `crates/ui/Cargo.toml` — look at what
   winit version its `egui-winit` requires
   (`cargo tree -p aperture-ui -i winit`, or the egui-winit
   manifest). The patch is obsolete only once that is winit 0.31+
   (upstream DnD landed there; egui main was still on 0.30 when
   this was written).
2. What the 0.31 API looks like in the version you now depend on:
   it is a different design (`ActiveEventLoop::start_drag` with
   `DataTransferSendBuilder`, async fetch for incoming data — see
   the `dnd.rs` example in winit 0.31). Check whether egui-winit
   surfaces outgoing drags at all, or whether `start_external_drag`
   must be ported to the new builder API.
3. Test on the live Hyprland session both ways: drag a file out
   of Aperture into another app, and drag a file in from another
   app. Screenshots alone cannot prove DnD works.

**Removal steps:**

1. Delete the `[patch.crates-io]` `winit` entry from the workspace
   `Cargo.toml` and delete `patches/` entirely.
2. In `crates/ui/Cargo.toml`: drop the direct `winit` dependency
   if `start_drag_files` no longer exists upstream (or port the
   call site); eframe features stay `glow`/`wayland`/`clipboard`.
3. Port `start_external_drag` to the new API if needed, keeping
   the trigger semantics: internal egui drag first (move/copy
   between folders), native drag only once the pointer leaves
   the window.
4. `cargo update`, build, test both drag directions live,
   `cargo lint` + `cargo test-all`, live screenshot.
5. Update this section and `crates/ui/README.md` (DnD bullets,
   measurements) in the same commit.

**Regenerating the patch** (only if it must change before 0.31
lands): copy the fork tree at the pinned commit into
`patches/winit` (just `Cargo.toml`, `build.rs`, `src/`, `LICENSE`,
`README.md`), strip the trailing `[[example]]`/`[workspace]`
sections from its `Cargo.toml`, and inline the
`[workspace.package]` values (`edition = "2021"`,
`rust-version = "1.70.0"`, `license = "Apache-2.0"`, the
`rust-windowing/winit` repository URL, and a concrete `serde`
dependency). `diff -r` against the registry `winit-0.30.13` copy
shows exactly the DnD additions (six files). Never hand-edit
`patches/winit` for app features.

## UI style

- Use `Tokens` for color, spacing, type, and motion
  (`crates/ui/src/theme.rs`, sourced from `aperture_core::Theme`).
- Mix colours in Oklch (`color::mix`), never egui's gamma-space
  lerp. Chamfered/square geometry via `shapes::chamfer`; tracked
  text (`paint_tracked_text`) for the wordmark and section labels.
- Sizes always go through `state::format_size` (thin-space units).
- Animations are 120–180 ms, eased in `anim.rs`, and must be
  disabled when `Settings.animations` is false.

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
- `python3 scripts/check-file-lines.py` passes (≤300 lines of code/file).
- New core logic has tests.
- Keyboard-only path works for the change.
- Text alternatives exist for new icon-only controls.
- Live screenshot checked when visuals changed.
- Docs/roadmap updated if behavior or scope changed.
