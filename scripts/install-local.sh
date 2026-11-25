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
