# Design

## Idea

An aperture is a precise opening that lets light through. The interface should
feel like that: dark, quiet, and exact, with one electric accent that marks the
active thing. Chrome recedes; files are the content.

The default look follows
[zerodyne-shell](https://github.com/MatyeusM/zerodyne-shell), the author's
Quickshell desktop configuration: near-black layered surfaces, Rajdhani,
muted blue-grey text, and a neon cyan primary. The local checkout lives in
`.references/zerodyne-shell` while designing; it is not part of the build.

## Visual language

- **Dark by default**, with a cool paper light theme available.
- **Graphite layers** rather than pure black. Elevation is shown by surface
  color and a 1 px border, not by heavy shadows.
- **Neon cyan accent** (`#2BFDF4` dark, `#007C78` light) for selection,
  dialog focus, and primary actions. It is never used for large fills.
- **Rajdhani** for the entire interface. Use weight and size for hierarchy:
  Medium for body, SemiBold for titles, Bold sparingly. Letter spacing is
  slightly positive at small sizes.
- **MDI SVGs** for UI and file-type icons. Icons are monochrome and inherit the
  text color; only the brand mark keeps its own color. Aperture never asks the
  Linux icon theme for files, folders, or UI icons — `.desktop` files included:
  they show the generic MDI application icon, never their declared `Icon=`.
- **Restrained motion**: 120 ms for hover/press, 180 ms for panels and page
  changes. No bounce, no parallax. All motion is gated by `Theme.animations`.
- **Chamfered or square geometry.** v1 uses square corners everywhere: controls,
  rows, panels, and dialogs have no rounded corners. A chamfer token can be
  added later without changing the layout. Elevation comes from surface color
  and a 1 px border.

## Layout

```
┌──────────────────────────────────────────────────────────────┐
│ title bar: mark · tabs · window controls                     │
├──────────────────────────────────────────────────────────────┤
│ browser toolbar: nav · breadcrumbs · filter · view · actions │
├──────────────┬───────────────────────────────────────────────┤
│ places       │ content                                       │
│ (collapsible)│  list or icon view                            │
├──────────────┴───────────────────────────────────────────────┤
│ status bar: selection / item summary · platform              │
└──────────────────────────────────────────────────────────────┘
```

Viewer tabs replace the browser toolbar and sidebar with their own toolbar and
content; the title bar stays put. The tab strip is hidden while the browser is
the only tab, so a plain browsing session has no tab chrome. It appears when
the first archive or image tab opens. The tabs sit on a 1 px accent bottom
rule that is always laid out but transparent until then, so its appearance
never shifts the layout. The active tab is outlined in accent on the top,
left, and right (open at the bottom over the rule) with accent text; that
outline slides to the newly active tab when selection changes. Inactive tabs
are muted and rise to a raised surface with full-strength text on hover. The window is frameless with a custom
title bar on stacking desktops, and borderless under tiling compositors.
Window controls appear only when the desktop expects them. Resize handles
appear only when the window is not tiled.

Minimum usable width is 760 px. At narrow widths the filter collapses to an
icon, the sidebar can be hidden, and metadata columns drop in this order:
modified → kind → size.

## Sidebar

The browser sidebar has two sections:

- **Places** — Hide empty and missing folders, except Trash. Home appears first when visible, then the XDG folders (Documents, Downloads,
  Pictures, Music, Videos, Public, Templates). The XDG folders are ordered by
  how often they have been opened, with the default order as the stable
  tie-break. Desktop appears only when the session has one. Trash is pinned
  last; its context menu restores all items or empties the trash. There is no
  root shortcut.
- **Devices** — mounted local drives, including removable media, with a small
  free-space line. Network shares are deferred; unmounted drives are not
  listed in v1.

Section labels are small, uppercase, and low-emphasis. Rows are 34 px high with
a 20 px icon, and the active place gets a cyan left marker rather than a filled
block. The sidebar is keyboard-reachable and can be collapsed without losing
the current location.

## Views

**List** is the default on tiling WMs. One row per entry: type icon, name
(flex), size, modified, kind. Rows are 38 px high, with a subtle selection
fill. The current row is the only keyboard caret — there is no focus ring
in tab content (see `docs/decisions/0001-no-focus-states-in-tabs.md`).

**Icons** is the default on desktop environments and is the app’s only image
grid. A responsive grid with large icons — 96 px by default, selectable at
64, 96, or 128 px. Every file uses its MDI
type icon. Cells have two-line names and a small size label; a 96 px cell is
roughly 168×150 px.

Both views support type-ahead filtering, natural sort, hidden-file toggle,
multi-selection (click, Ctrl-click, Shift-click), and drag and drop. Internal
drags move by default; holding Ctrl copies.

## Image viewer

An image opens in its own tab, one image at a time. There is no filmstrip or
gallery inside the viewer; the icons view is where images are browsed as a
grid. The viewer is a calm canvas: the image is centered, zoom and pan are
direct, and the toolbar carries only the filename, dimensions, zoom percentage,
previous/next, copy, and close. Left/right arrows and horizontal trackpad
swipes move through the folder and wrap at the ends.

## Type scale

| Token | Size | Use |
| --- | --- | --- |
| `fontSm` | 14 | compact metadata, medium weight only |
| `fontBase` | 16 | body, file names, and all other text |
| `fontLg` | 18 | section titles |
| `fontXl` | 20 | page titles |
| `fontDisplay` | 30 | empty-state titles |

The scale follows Tailwind's naming. `fontSm` is the only size below 16 px
and must always be paired with `Font.Medium` weight; regular-weight text uses
`fontBase` or larger.

## Spacing and shape

4 px base scale: 4, 8, 12, 16, 24, 32. Square corners everywhere. Borders are
1 px, never heavier than the text.

## Keyboard map

| Key | Action |
| --- | --- |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | next / previous tab |
| `Ctrl+W` | close viewer tab, or the window on the browser tab |
| `Ctrl+L` | edit path |
| `Ctrl+H` | toggle hidden files |
| `Ctrl+1` / `Ctrl+2` | list / icons view |
| `Alt+Left` / `Alt+Right` | back / forward |
| `Alt+Up` / `Backspace` | parent folder |
| `Enter` | open selection |
| `Space` | open selection; images open the viewer |
| `F2` | rename |
| `Delete` | move to trash |
| `Shift+Delete` | delete permanently |
| `Ctrl+Shift+N` | new folder |
| `Ctrl+A` | select all |
| `Escape` | close overlay or viewer tab |
| `?` | keyboard shortcuts |

In the image viewer:

| Key | Action |
| --- | --- |
| `Left` / `Right` | previous / next image |
| `+` / `-` / wheel | zoom in / out |
| `Ctrl+wheel` | zoom around the pointer; 100% is a zoom step |
| `0` | fit to window, the minimum zoom |
| `Ctrl+C` | copy the image as PNG |
| `Escape` | close the viewer tab |

The shortcut map is also shown in the in-app shortcuts dialog so it is
discoverable without documentation.

## Accessibility

- Every icon-only control has `Accessible.name` and a tooltip.
- File and place delegates expose name, description, and selected state.
- Inside tabs there are no focus states and no Tab stops on chrome
  controls: the current item is the only keyboard caret, and a widget
  never combines an indicator fill with a focus ring. See
  `docs/decisions/0001-no-focus-states-in-tabs.md`.
- Dialogs are the exception: visible focus (accent, 2 px outline, both
  themes), trapped, deterministic safe default, `Enter`/`Escape`
  accepted, and closing returns to the tab's current item.
- Status changes and errors are announced through a toast with an accessible
  name; destructive actions require confirmation.
- Animations can be disabled; the interface remains fully usable without them.
- Text contrast targets WCAG AA: 4.5:1 for body, 3:1 for large text and
  dialog focus indicators.

## Empty, loading, and error states

- Empty folder: icon, “This folder is empty”, and the two primary actions
  (new folder, show hidden files if any are hidden). Only show this after the
  scan has actually completed.
- Loading: the new path and breadcrumbs appear immediately; the previous
  listing is cleared. A thin indeterminate bar sits under the toolbar. Fast
  scans are buffered briefly and revealed sorted, so they do not flash. Slow
  scans stream entries as they arrive.
- Slow volume: after roughly 400 ms, “Waiting for drive…” until the scan finishes or navigation supersedes it.
  The toolbar and navigation remain fully usable; Back, Up, and `Ctrl+L` never
  wait for the scan.
- Error: plain-language message, the path, and a retry action. Permission
  errors include the folder that was denied.
- Archive errors distinguish “needs a password”, “tool missing”, and
  “corrupt/unsupported”.

## Copy voice

Short, concrete, no exclamation marks. Buttons are verbs (“Extract”, “Move to
trash”), errors say what happened and what the user can do next.
