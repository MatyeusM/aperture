# Theme file

Aperture reads a single TOML file:

```
$XDG_CONFIG_HOME/aperture/theme.toml
```

`XDG_CONFIG_HOME` defaults to `~/.config`, so the usual path is
`~/.config/aperture/theme.toml`.

The file is optional. Missing keys and missing palettes fall back to the
built-in theme, so a small file can change only the accent color. The app never
executes QML, CSS, or scripts from this file; it only reads tokens.

The built-in palette follows
[zerodyne-shell](https://github.com/MatyeusM/zerodyne-shell): near-black layered
surfaces, muted blue-grey text, and a neon cyan accent on Rajdhani.

## Format

```toml
# ~/.config/aperture/theme.toml
name = "Aperture"
default = "dark" # dark | light; used when the desktop preference is unknown

[typography]
family = "Rajdhani"
mono_family = "monospace"
scale = 1.0

[metrics]
row_height = 38
icon_size = 96
sidebar_width = 220
# Accepted for config compatibility; the UI is square-edged and ignores these.
radius_small = 6
radius_medium = 10
radius_large = 14

[motion]
fast_ms = 120
slow_ms = 180

[dark.colors]
background = "#020307"
surface = "#090B12"
surface_raised = "#13161D"
border = "#232936"
text = "#DADEE8"
text_muted = "#8B8F99"
accent = "#2BFDF4"
accent_text = "#020307"
danger = "#FF6B81"
selection = "#0E2E33"
focus = "#2BFDF4"

[light.colors]
background = "#F4F7F8"
surface = "#FFFFFF"
surface_raised = "#E8EFF1"
border = "#CBD6DA"
text = "#10161B"
text_muted = "#5B6870"
accent = "#007C78"
accent_text = "#FFFFFF"
danger = "#B3261E"
selection = "#CCF3F0"
focus = "#007C78"
```

## Rules

- Colors are `#RRGGBB` or `#RRGGBBAA`.
- QML receives the same color with alpha first (`#AARRGGBB`); the bridge
  converts it, so theme authors never write Qt's ordering.
- `default` is `dark` or `light`; unknown values fall back to `dark`.
- `scale` is clamped to `0.8..=1.4`.
- `icon_size` is clamped to `32..=256`.
- `row_height` is clamped to `28..=64`.
- `sidebar_width` is clamped to `160..=360`.
- radii are clamped to `0..=32`.
- motion durations are clamped to `0..=1000` ms; `0` disables that transition.
- Only `Rajdhani` is bundled. A custom `family` must be installed system-wide;
  otherwise Qt falls back to its default sans-serif.
- Unknown keys are ignored so older Aperture versions can read newer files
  without failing.

## Loading

1. Read the file at startup.
2. Parse and validate it.
3. Merge the result over the built-in theme.
4. If parsing fails, keep the last good theme and show a toast with the path
   and the parser message.
5. Watch the file while the app runs. A valid save applies immediately; an
   invalid save keeps the last good theme and reports the error.

`settings.toml` still owns `theme = "system" | "dark" | "light"`. The theme file
supplies both palettes; the setting chooses which one is active. `System`
follows the desktop's color scheme.

## Editing

The settings screen has an **Edit theme** action. If `theme.toml` does not
exist, Aperture writes the built-in theme to that path first, then opens it with
the user's default editor. This gives new users a complete, valid file to edit
instead of a blank page.
