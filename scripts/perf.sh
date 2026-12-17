#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --release --test perf_guard -- --nocapture
cargo bench --bench protocol
