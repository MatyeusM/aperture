# Architecture

## Shape

`apps/aperture` is the shipped binary: a thin launcher that parses an
optional initial path and calls `aperture_ui::run()`. All UI state and
painting live in `crates/ui`; all engine logic lives in `crates/core`
and `crates/archive`.

```
┌─────────────────────────────────────────────────────────────┐
│ egui views (crates/ui/src/views, app)                       │
│  title bar/tabs, toolbar, sidebar, browser (list+grid),     │
│  status bar, image/archive viewers, dialogs, keyboard       │
└───────────────┬─────────────────────────────────────────────┘
                │ worker events over mpsc (state changes only
                │ on the UI thread, in drain_events)
┌───────────────▼─────────────────────────────────────────────┐
│ workers (crates/ui/src/worker)                              │
│  scans (streamed batches + sorted final), ops, devices,     │
│  image decode, hover-preview streams, archive loads         │
└───────────────┬─────────────────────────────────────────────┘
                │ plain Rust types, Result
┌───────────────▼─────────────────────────────────────────────┐
│ aperture-core (crates/core)          aperture-archive       │
│  fs listing/ops, sorting, places,   │  (`crates/archive`,   │
│  devices, settings, theme, system   │   re-exported as      │
│                                     │   aperture_core::     │
│                                     │   archive)            │
└─────────────────────────────────────────────────────────────┘
```

## Rules that shape the code

- **Never block the UI thread.** Directory scans, archive reads, and
  file operations run on `std::thread` workers reporting over `mpsc`.
  Views never call `std::fs`/`std::process` directly.
- **Navigation never waits for storage.** A new navigation bumps the
  generation, updates path/breadcrumbs/loading immediately, and starts
  a worker; stale batches are discarded on drain. Rapid navigation
  always wins over a scan stuck on a sleeping drive.
- **Stream, don't batch up.** Scans yield batches in OS arrival order
  (`DirectoryScanner::next_batch`); the worker sends one sorted final.
- **`crates/core` is pure Rust** — no egui/eframe dependency — so engine
  logic is unit-testable without a display. Put logic there when it can
  be tested headlessly.
- **Archive paths are untrusted.** Every backend validates through
  `safe_relative_path`/`safe_join` (and the zip crate's `enclosed_name`
  / tar's `unpack_in`); links are created only after all regular files.
- **One browser tab per window**, starting at index 0; folders navigate
  it, archives/images open deduplicated viewer tabs.
- **300 lines of code max per Rust file** (comments, blanks, and test
  code excluded), enforced by `scripts/check-file-lines.py` — clippy
  cannot express the rule. Oversized files become a parent module plus
  child modules with re-exports preserving public paths.

The full working map — invariants, layering, the patched-winit
lifecycle, and definition of done — is [AGENTS.md](../AGENTS.md).
The visual language lives in [design.md](design.md).
