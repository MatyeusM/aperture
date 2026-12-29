# Roadmap

## Milestone 0 — engine (done)

- [x] Cargo-only workspace with cxx-qt 0.10 and Qt 6
- [x] pure-Rust core crate: system detection, listing, sorting, places,
      mounted devices, `.desktop` icons, settings, image metadata, file
      operations
- [x] archive detection, listing, and safe extraction for ZIP, TAR, TAR.GZ,
      TAR.XZ, TAR.BZ2, TAR.ZST, 7z, and RAR
- [x] archive path validation and symlink-escape protection
- [x] 68 core unit tests
- [x] Rajdhani + curated MDI SVGs
- [x] project docs: architecture, design, scope, theme schema

## Milestone 1 — v1 interface

- [x] cxx-qt bridge and QML module scaffolding
- [ ] one browser tab per window; deduplicated archive and image tabs
- [ ] list view with sortable columns
- [ ] icons view with large type icons
- [x] places and mounted-devices sidebar, breadcrumbs, back/forward/up, path
      entry, filter
- [x] streaming, cancellable navigation with a slow-volume state
- [x] multi-select and keyboard navigation
- [ ] copy/cut/paste with system clipboard integration
- [ ] rename, new folder, trash delete, permanent delete, trash restore, properties
- [ ] open with default app, open terminal here, copy path/name
- [ ] drag and drop: internal move/copy, external drops, drag out
- [x] current-directory watcher with debounced refresh and deferred updates
      during scans and while viewing other tabs
- [x] update growing files in place and refresh visible subfolder counts
- [x] idle Places and Devices refresh without taking over mounting
- [x] staged transfers, no-replace renames and partial cut recovery
- [ ] browsable archives with internal navigation and extraction
- [ ] single-image viewer with zoom, pan, previous/next, copy image
- [ ] theme loading, hot reload, and the Edit theme action
- [x] settings persistence and session restore
- [ ] accessibility names, focus order, reduced motion
- [ ] live Hyprland checks: list, icons, narrow window, drag/drop, clipboard

## Milestone 2 — after v1

- [ ] recursive search
- [ ] command palette
- [ ] permission and ownership editing
- [ ] mounting, unmounting, and network places
- [ ] archive creation
- [ ] opening files directly from archives
- [ ] undo journal
- [ ] overwrite/conflict dialog
- [x] image hover previews: hovering an image file for ~3 s opens a preview
      near the file, sized to what the window allows without overlapping the
      cursor resting on the cell, with an accent frame around the content
- [ ] PDF and document hover previews, reusing the same popup placement
- [ ] folder child counts, with a bounded fast pass and streamed `dataChanged`
- [ ] packaging and portal integration

## Performance budgets

- Binary: hard cap 15 MiB, target at or below 10 MiB (currently ~8.3 MiB).
- Idle memory: measure first, then target at or below 60 MiB RSS.
- First paint of a cached or local folder: under 120 ms.
- A 100k-entry directory: smooth scrolling at display refresh rate.
- A watcher event for one changed file: no full model reset.

## Known issues / TODO

- None currently tracked. (Snap scrolling now accumulates fractional
  wheel deltas into whole rows in both views; hover previews remain a
  Milestone 2 idea above.)

## Explicit non-goals

- bookmarks
- recent files
- X11 support
- split panes
- a second browser tab in the same window
- a built-in text editor
- cloud sync
- video or audio playback
- a custom file-picker portal
