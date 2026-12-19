#!/usr/bin/env bash
# Build Aperture in release mode and install it into ~/.local/bin.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
destination="${APERTURE_INSTALL_TO:-$HOME/.local/bin/aperture}"

echo "Building Aperture (release)…"
cargo build --release --manifest-path "$root/Cargo.toml" -p aperture

mkdir -p "$(dirname "$destination")"
install -m 0755 "$root/target/release/aperture" "$destination"
echo "Installed $destination"

# Desktop entry + icon, so launchers/taskbars see Aperture as a
# registered file manager (inode/directory handler, app icon).
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
desktop_dir="$data_home/applications"
icon_dir="$data_home/icons/hicolor/scalable/apps"
mkdir -p "$desktop_dir" "$icon_dir"
install -m 0644 "$root/packaging/aperture.desktop" "$desktop_dir/aperture.desktop"
install -m 0644 "$root/packaging/aperture.svg" "$icon_dir/aperture.svg"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$desktop_dir" >/dev/null 2>&1 || true
fi
echo "Installed $desktop_dir/aperture.desktop and $icon_dir/aperture.svg"
