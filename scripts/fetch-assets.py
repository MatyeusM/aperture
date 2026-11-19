#!/usr/bin/env python3
"""Vendor Aperture's fonts and generate its Material Design Icons.

This is the only script that downloads assets. The build never touches the
network; run this deliberately after cloning or after changing an icon name.

Every MDI glyph is extracted to a local cache, then only the names found in
Rust/QML sources (plus ALWAYS_INCLUDE) are emitted into assets/icons/mdi. The
build embeds only that small, tree-shaken set.

Usage:
    python3 scripts/fetch-assets.py
"""

from __future__ import annotations

import io
import re
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "assets" / "icons" / "mdi"
ALL_ICON_DIR = ROOT / "assets" / "icons" / "mdi-all"
FONT_DIR = ROOT / "assets" / "fonts" / "rajdhani"
SOURCE_DIRS = (ROOT / "crates", ROOT / "qml")

MDI_VERSION = "7.4.47"
MDI_TARBALL = f"https://registry.npmjs.org/@mdi/js/-/js-{MDI_VERSION}.tgz"
MDI_LICENSE = f"https://cdn.jsdelivr.net/npm/@mdi/js@{MDI_VERSION}/LICENSE"

RAJDHANI_BASE = "https://github.com/google/fonts/raw/main/ofl/rajdhani"
RAJDHANI_WEIGHTS = ("Regular", "Medium", "SemiBold", "Bold")

# Safety net for names that are built dynamically and would not be found by
# the source scan below. Every name is validated, so a typo fails loudly.
ALWAYS_INCLUDE = [
    # navigation and chrome
    "arrow-down",
    "arrow-left",
    "arrow-right",
    "arrow-up",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "close",
    "dots-horizontal",
    "dots-vertical",
    "menu",
    "minus",
    "plus",
    "refresh",
    "magnify",
    "magnify-close",
    "magnify-minus",
    "magnify-plus",
    "eye",
    "eye-off",
    "sort",
    "sort-ascending",
    "sort-descending",
    "view-list",
    "view-list-outline",
    "view-grid",
    "view-grid-outline",
    "fit-to-page",
    "fullscreen",
    "fullscreen-exit",
    "rotate-left",
    "rotate-right",
    "keyboard",
    "cursor-default",
    "gesture-tap",
    # places and system
    "home",
    "monitor",
    "harddisk",
    "server",
    "cloud",
    "application",
    "application-outline",
    "folder",
    "folder-outline",
    "folder-open",
    "folder-open-outline",
    "folder-plus",
    "folder-plus-outline",
    "folder-home",
    "folder-download",
    "folder-image",
    "folder-music",
    "folder-star",
    "folder-search",
    "folder-information",
    "download",
    "image",
    "music",
    "video",
    "trash-can",
    "trash-can-outline",
    "link",
    "link-variant",
    "link-variant-off",
    "alert",
    "alert-circle",
    "alert-circle-outline",
    "check",
    "check-circle",
    "check-circle-outline",
    "information",
    "information-outline",
    "lock",
    "lock-outline",
    "key",
    "shield-check",
    "clock-outline",
    "calendar-clock",
    "account-circle",
    "console",
    "console-line",
    "power",
    # file kinds
    "file",
    "file-outline",
    "file-document",
    "file-document-outline",
    "file-image",
    "file-image-outline",
    "file-music",
    "file-music-outline",
    "file-video",
    "file-video-outline",
    "file-code",
    "file-code-outline",
    "file-pdf-box",
    "file-excel",
    "file-word",
    "file-powerpoint",
    "file-table",
    "file-cabinet",
    "file-tree",
    "file-multiple",
    "file-eye",
    "file-edit",
    "file-plus",
    "file-minus",
    "file-check",
    "file-alert",
    "file-question",
    "file-lock",
    "file-key",
    "file-star",
    "file-link",
    "file-cloud",
    "file-upload",
    "file-download",
    "file-swap",
    "file-sync",
    "file-refresh",
    "file-search",
    "file-cog",
    "file-cancel",
    "file-remove",
    "file-hidden",
    "file-percent",
    "file-restore",
    "file-export",
    "file-import",
    "file-move",
    "file-xml-box",
    "format-font",
    "code-tags",
    "code-json",
    "language-cpp",
    "language-csharp",
    "language-css3",
    "language-go",
    "language-html5",
    "language-java",
    "language-javascript",
    "language-markdown",
    "language-php",
    "language-python",
    "language-ruby",
    "language-rust",
    "language-typescript",
    "powershell",
    "database",
    "book-open",
    "presentation",
    "chart-line",
    "calculator",
    "email",
    "calendar",
    # archives
    "archive",
    "archive-outline",
    "archive-arrow-down",
    "zip-box",
    "zip-box-outline",
    "folder-zip",
    "folder-zip-outline",
    "package-down",
    "package-variant",
    # image viewer
    "image-multiple",
    "image-multiple-outline",
    "image-broken-variant",
    "image-off",
    "image-search",
    "image-plus",
    "image-remove",
    "image-edit",
    "image-move",
    "image-album",
    "image-frame",
    "image-area",
    "image-auto-adjust",
    "image-lock",
    "image-check",
    "image-refresh",
    "image-sync",
    "wallpaper",
    "crop",
    "flip-horizontal",
    "flip-vertical",
    "resize",
    "ruler",
    # settings and actions
    "cog",
    "cog-outline",
    "tune",
    "palette",
    "palette-outline",
    "theme-light-dark",
    "weather-night",
    "white-balance-sunny",
    "content-copy",
    "content-cut",
    "content-paste",
    "content-save",
    "undo",
    "redo",
    "star",
    "star-outline",
    "heart",
    "share",
    "export",
    "import",
    "play",
    "pause",
    "stop",
    "skip-next",
    "skip-previous",
    "rewind",
    "fast-forward",
    "repeat",
    "shuffle",
    "playlist-music",
    "subtitles",
    "filmstrip",
    "movie",
    "television",
    "cast",
    "radio",
    "podcast",
    "microphone",
    "record",
    "camera",
    "camera-iris",
    "headphones",
    "speaker",
    "volume-high",
    "volume-off",
    "account",
    "logout",
    "window-close",
    "window-minimize",
    "window-maximize",
]


def fetch(url: str) -> bytes:
    request = urllib.request.Request(
        url,
        headers={"User-Agent": "aperture-asset-fetch/1.0"},
    )
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def camel(name: str) -> str:
    return "mdi" + "".join(part.capitalize() for part in name.split("-"))


def kebab(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()


def parse_mdi(source: str) -> dict[str, str]:
    paths: dict[str, str] = {}
    for match in re.finditer(r'export var (mdi\w+) = "([^"]*)";', source):
        paths[kebab(match.group(1)[3:])] = match.group(2)
    return paths


def source_text() -> str:
    """All Rust/QML source text, used to discover icon names in literals."""
    chunks = []
    for directory in SOURCE_DIRS:
        for path in directory.rglob("*"):
            if path.is_file() and path.suffix in {".rs", ".qml"}:
                chunks.append(path.read_text(encoding="utf-8", errors="ignore"))
    return "\n".join(chunks)


def used_icon_names(available: set[str]) -> set[str]:
    tokens = set(re.findall(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*", source_text()))
    return (tokens & available) | set(ALWAYS_INCLUDE)


def write_svg(path: Path, data: str) -> None:
    path.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">'
        f'<path d="{data}"/></svg>\n',
        encoding="utf-8",
    )


def vendor_icons() -> None:
    print(f"Downloading Material Design Icons {MDI_VERSION}…")
    archive = tarfile.open(fileobj=io.BytesIO(fetch(MDI_TARBALL)), mode="r:gz")
    try:
        member = archive.extractfile("package/mdi.js")
        if member is None:
            raise SystemExit("package/mdi.js not found in the @mdi/js tarball")
        paths = parse_mdi(member.read().decode("utf-8"))
    finally:
        archive.close()

    missing = [name for name in ALWAYS_INCLUDE if name not in paths]
    if missing:
        raise SystemExit(
            "Unknown MDI icon(s): " + ", ".join(sorted(missing)) +
            "\nAdd a valid name to ALWAYS_INCLUDE or remove the typo."
        )

    # Cache every glyph locally; nothing here is embedded by the build.
    ALL_ICON_DIR.mkdir(parents=True, exist_ok=True)
    for old in ALL_ICON_DIR.glob("*.svg"):
        old.unlink()
    for name, data in paths.items():
        write_svg(ALL_ICON_DIR / f"{name}.svg", data)

    # Tree-shake: only names referenced by the source are embedded.
    selected = used_icon_names(set(paths))
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    for old in ICON_DIR.glob("*.svg"):
        old.unlink()
    for name in selected:
        write_svg(ICON_DIR / f"{name}.svg", paths[name])

    (ICON_DIR / "LICENSE").write_bytes(fetch(MDI_LICENSE))
    (ICON_DIR / "SOURCE.md").write_text(
        "# Material Design Icons\n\n"
        f"- Source: https://github.com/Templarian/MaterialDesign\n"
        f"- Package: `@mdi/js` {MDI_VERSION}\n"
        "- License: Pictogrammers Free License (see `LICENSE`)\n"
        f"- Full cache: {len(paths)} glyphs in `assets/icons/mdi-all/`\n"
        f"- Embedded icons: {len(selected)} (source scan + ALWAYS_INCLUDE)\n\n"
        "Regenerate with `python3 scripts/fetch-assets.py`. Both icon\n"
        "directories are git-ignored.\n",
        encoding="utf-8",
    )
    print(f"  {len(paths)} glyphs cached; {len(selected)} used -> {ICON_DIR.relative_to(ROOT)}")


def vendor_fonts() -> None:
    print("Downloading Rajdhani…")
    FONT_DIR.mkdir(parents=True, exist_ok=True)
    for weight in RAJDHANI_WEIGHTS:
        data = fetch(f"{RAJDHANI_BASE}/Rajdhani-{weight}.ttf")
        (FONT_DIR / f"Rajdhani-{weight}.ttf").write_bytes(data)
    (FONT_DIR / "OFL.txt").write_bytes(fetch(f"{RAJDHANI_BASE}/OFL.txt"))
    (FONT_DIR / "SOURCE.md").write_text(
        "# Rajdhani\n\n"
        "- Source: https://github.com/google/fonts/tree/main/ofl/rajdhani\n"
        "- Designer: Indian Type Foundry\n"
        "- License: SIL Open Font License 1.1 (see `OFL.txt`)\n"
        f"- Vendored weights: {', '.join(RAJDHANI_WEIGHTS)}\n",
        encoding="utf-8",
    )
    print(f"  {len(RAJDHANI_WEIGHTS)} weights -> {FONT_DIR.relative_to(ROOT)}")


def main() -> int:
    vendor_icons()
    vendor_fonts()
    print("Assets updated. Review and commit the changes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
