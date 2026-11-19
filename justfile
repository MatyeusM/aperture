# Aperture — convenience recipes. `cargo` aliases work without `just`.

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

run:
    cargo dev

build:
    cargo build -p aperture-ui

test:
    cargo test-all

check:
    cargo fmt-all -- --check
    cargo lint
    cargo test-all

fmt:
    cargo fmt-all

lint:
    cargo lint

assets:
    python3 scripts/fetch-assets.py

smoke:
    ./scripts/smoke.sh

clean:
    cargo clean
