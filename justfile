# Aperture — convenience recipes. `cargo` aliases work without `just`.

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

run:
    cargo dev

build:
    cargo build -p aperture

test:
    cargo test-all

check:
    cargo fmt-all -- --check
    just file-lines
    cargo lint
    cargo test-all

fmt:
    cargo fmt-all

lint:
    python3 scripts/check-file-lines.py
    cargo lint

# 300-lines-of-code-per-file rule (comments, blanks, and test code
# do not count). Clippy cannot express it, so this script gates it.
file-lines:
    python3 scripts/check-file-lines.py

assets:
    python3 scripts/fetch-assets.py

smoke:
    ./scripts/smoke.sh

clean:
    cargo clean
