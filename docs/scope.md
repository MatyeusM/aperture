# Scope

Aperture is a Wayland-only, keyboard-first file manager with browsable archives
and a single-image viewer. One window owns exactly one browser tab; archives and
images open as additional, deduplicated tabs.

This document is the product scope. `docs/roadmap.md` tracks delivery;
`docs/design.md` covers the visual language.

## v1 — must ship

### Session

- **Wayland only.** No X11 code paths and no X11 guarantees. The app may still
  start under XWayland, but that is untested and unsupported.
- Detect the compositor to choose chrome behavior. Tiling compositors get no
  window controls; stacking compositors get a custom title bar with
  `startSystemMove` / `startSystemResize`.
- Restore window size and UI state. Window position is compositor-owned and is
  never restored.

### Browser

**List view** is compact and keyboard-first:

- rows with a small file-type icon;
- columns: name, size, modified, kind;
- at narrow widths hide kind, then modified, then size;
- click a column header to sort; show the direction.

**Icons view** is the large-icon view:

- default icon size 96 px; settings offer 64 / 96 / 128;
- every file uses its MDI type icon; image previews are deferred;
- two-line names with a small size label;
- responsive grid.

The icons view is the only image grid in the application. Both views share
selection, sorting, filtering, hidden-file handling, and drag and drop.

**Icons**

Aperture ships a curated MDI set and never consults the Linux icon theme for
files, folders, or UI. The one exception is a `.desktop` file: when its `Icon=`
value resolves to a real application icon (an absolute path or a themed icon
name), that icon is shown. Otherwise the file gets the generic application
icon. This keeps the interface consistent without hiding the identity of
installed applications.

**Navigation and selection**

- places sidebar:
  - **Places** — Home pinned first, then the XDG folders ordered by how often
    they have been opened (stable default order on ties); Desktop only when
    the session has one;
  - **Devices** — mounted local drives with a free-space summary; network
    places are deferred and unmounted drives are not listed in v1;
- breadcrumbs, back, forward, up, and `Ctrl+L` path entry; changes in the
  current folder are watched and reload automatically, so there is no refresh
  button;
- **navigation never waits for storage**: the new path and loading state appear
  immediately, entries stream in batches, and Back/Up/`Ctrl+L` stay usable
  while a scan is in flight;
- a slow or unready volume (for example a sleeping external SSD) shows
  “Waiting for drive…” with Cancel instead of freezing; stale scans are
  discarded when the user navigates away;
- location-bar filtering: typing non-path text in the location editor
  filters the current folder (there is no separate search field), plus
  the hidden-file toggle;
- click, `Ctrl`-click, `Shift`-click, `Ctrl+A`, and keyboard range selection;
- status bar with item count, selection, and platform.

**File operations**

- copy, cut, and paste, with the internal clipboard mirrored to the system
  clipboard as `text/uri-list`;
- rename (`F2`), new folder (`Ctrl+Shift+N`), open with the default app;
- move to trash with `Delete`, permanent delete with `Shift+Delete` and
  confirmation, restore from the Trash place or a file's context menu, and
  empty or restore the whole trash from its sidebar context menu;
- properties: name, path, type, size, modified, created, accessed, permissions,
  owner/group, and symlink target; folder size is computed asynchronously with
  a cancel action;
- copy path and copy name;
- open terminal here, using `$TERMINAL`, then `xdg-terminal-exec`, then common
  Wayland terminals; disabled inside archives;
- long operations run on workers with progress and cancel;
- name collisions keep both files and auto-rename to `name (2)`.

**Drag and drop**

- internal drag moves by default; `Ctrl` copies; the drop accepts the proposed
  action so the cursor reflects copy versus move;
- drop onto the content area (more targets are deferred);
- external file-URL drops copy into the current folder;
- dropping an item into its own folder is a no-op;
- dragging out publishes `text/uri-list`;
- dragging out of an archive extracts just that entry.

**Watcher**

- watch the current directory only (non-recursive), debounce changes, and
  reload automatically; selection and scroll position are not preserved
  across those reloads yet.

### Archives

- Native ZIP, TAR, TAR.GZ, TAR.XZ, TAR.BZ2, TAR.ZST, and 7z.
- RAR through `7z`, falling back to `unrar`; missing tools produce an
  actionable message.
- **Browsable:** enter folders inside the archive, with breadcrumbs and up.
  The archive is not presented as a flat dump.
- Extract all or the current selection, to the sibling folder by default or a
  chosen folder.
- Password prompt with retry for encrypted archives.
- Unsafe entries are marked and block extraction.
- No archive creation.

### Image viewer

- Opens as its own deduplicated tab, one image at a time.
- Zoom, pan, fit, and 100%; double-click toggles fit and 100%.
- Previous/next with arrow keys and horizontal trackpad swipe, wrapping at the
  ends.
- `Ctrl+C` copies the image as PNG and the file URI.
- Toolbar: filename, dimensions, zoom percentage, previous/next, copy, close.
- No filmstrip, gallery, slideshow, or video/audio playback in the tab.

### Theme

- TOML at `$XDG_CONFIG_HOME/aperture/theme.toml`.
- Both dark and light palettes in one file, plus shared typography, metrics, and
  motion.
- Missing file uses the built-in theme; malformed file keeps the last good
  theme and reports the parse error.
- Hot-reload when the file changes.
- Settings action creates the default file and opens it for editing.
- See [theme.md](theme.md) for the schema.

### Settings

- TOML at `$XDG_CONFIG_HOME/aperture/settings.toml`.
- View mode, icon size, hidden files, sort key and direction, theme mode,
  sidebar visibility, delete confirmation, animations, last path, window size,
  and per-place usage counts.
- Writes are atomic; malformed settings fall back to system-aware defaults.

### Accessibility and motion

- Every interactive custom item has an `Accessible.name`; icon-only controls
  have a text alternative.
- No focus states inside tabs: keys route by mode and act on the current
  item, and every action is reachable without a pointer via current-item
  commands and shortcuts. See `docs/decisions/0001-no-focus-states-in-tabs.md`.
- Dialogs keep visible, trapped focus with a deterministic safe default,
  accept `Enter` / `Escape`, and return to the tab's current item on close.
- Animations respect `Theme.animations` and reduced-motion preferences.

## Deferred

These are wanted eventually but are not part of v1:

- recursive search (the location-bar filter is current-directory only);
- command palette;
- permission and ownership editing;
- mounting, unmounting, and network places;
- archive creation;
- opening files directly from inside an archive without extracting;
- undo journal;
- overwrite/conflict dialog (v1 keeps both);
- drag out of archives;
- image, PDF and document previews (hover previews considered first);
- packaging and portal integration.

## Explicit non-goals

- **Bookmarks** — not planned.
- **Recent files** — not planned.
- X11 support.
- split panes.
- a second browser tab in the same window; a second browser means a second
  application instance.
- a built-in text editor.
- cloud sync.
- video or audio playback.
- a custom file-picker portal.
