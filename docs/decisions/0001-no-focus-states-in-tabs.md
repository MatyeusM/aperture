# 1. No focus states inside tabs; dialogs keep focus

Status: accepted, 2026-12-10. Implementation is part of the UX pass;
until it lands, existing focus rings/stops in tabs are legacy behavior
on the way out, not a pattern to copy.

## Context

Focus indicators repeatedly caused problems in this UI:

- Widgets that double as indicators (toggle buttons whose fill shows
  state) became unreadable when a focus ring competed with the active
  fill — two persistent visual languages on one control.
- The file views conflated three states per row/cell: `currentIndex`,
  selection, and delegate `activeFocus`.
- Focus was routinely lost after dialogs, inline editing, navigation,
  and tab switches, leaving arrow keys dead until the user clicked.

Each fix for one surfaced another interaction. The root cause is
keeping a general-purpose widget-focus system inside tab pages at all.

## Decision

**Inside tabs (browser list/grid, sidebar, toolbar, tab strip, archive
page, image viewer):**

- No visible focus states. No focus rings, no `activeFocusOnTab`
  Tab stops on chrome controls.
- Keyboard input routes by *mode*, not by which widget holds focus:
  - browsing: keys act on the current item — the single caret is the
    view's current index / selection anchor;
  - editing: only the text caret is shown;
  - viewer/archive: keys act on the current entry/image.
- A control carries at most one persistent visual state: selection /
  current fill for items, active fill for toggles. Hover is transient
  pointer feedback and is never persisted as state. Indicator and
  focus indication are never combined on the same widget.
- Every tab action must still be reachable without a pointer — via
  current-item commands and global shortcuts, since Tab traversal
  through chrome is gone. `Accessible.name`/selected state remain.

**Dialogs are the exception:**

- Modal dialogs keep visible, trapped keyboard focus with a
  deterministic initial target (the safe default for destructive
  confirmations), because navigating a dialog by keyboard must be
  clear. Closing a dialog returns to the tab's browsing mode with its
  current item unchanged — there is no widget focus to restore.

## Consequences

- `IconButton` in tabs drops its focus outline; dialog-local buttons
  keep theirs. Chrome buttons become pointer + shortcut targets.
- View `Keys` handlers keyed on delegate `activeFocus` are replaced
  by commands acting on the current index, so arrows work immediately
  on tab activation, after navigation, and after dialogs close.
- This supersedes the "focus is always visible" guidance previously
  stated in `docs/design.md` and `docs/scope.md` for tab content.
  AGENTS.md invariant 10 points here.
