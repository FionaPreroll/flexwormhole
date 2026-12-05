#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
# Regenerates crates/app/licenses.txt, the licence list shown in the app
# (Einstellungen > Verwendete Bibliotheken). Needs: cargo install cargo-about --features cli
set -euo pipefail
cd "$(dirname "$0")/.."
cargo about generate --locked --manifest-path crates/app/Cargo.toml \
    -c about.toml scripts/licenses.hbs -o crates/app/licenses.txt
