#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

usage() {
  cat <<'USAGE'
Usage: scripts/dht-bench.sh [extra dhtrawl-bench crawl arguments...]

Runs a real-DHT crawl benchmark with defaults:
  --duration-secs 120 --scaling-factor 10 --report-interval-secs 20 --json

Any default flag can be overridden by passing the corresponding flag in
[extra arguments], for example:
  scripts/dht-bench.sh --duration-secs 90 --scaling-factor 10
  scripts/dht-bench.sh --duration-secs 660 --report-interval-secs 30 --observe-recovery
  scripts/dht-bench.sh --duration-secs 86400 --report-interval-secs 60 --allow-ipv6 --recovery-trial --windows-jsonl trial.jsonl
  scripts/dht-bench.sh --metadata-timeout-ms 6000 --dht-query-timeout-ms 4000

--recovery-trial opts into one extra idle-only TCP attempt for half of
eligible sampled hashes. --observe-recovery alone remains passive.
Use python3 scripts/observe_yield.py trial.jsonl for the 30-minute outcome
by assignment, including denials. Short runs check overhead only.

Environment variables:
  DHTRAWL_BENCH  path to dhtrawl-bench binary
                   (default: dist/dhtrawl-bench-linux-amd64)
  OUT_FILE         output JSON path
                   (default: bench-results/dht-bench-<timestamp>.json)
  OUT_DIR          output directory used when OUT_FILE is unset

The JSON output is printed to stdout and saved to OUT_FILE.
USAGE
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  usage
  exit 0
fi

if [[ -n "${DHTRAWL_BENCH:-}" ]]; then
  BIN="$DHTRAWL_BENCH"
elif [[ -x "$ROOT_DIR/dist/dhtrawl-bench-linux-amd64" ]]; then
  BIN="$ROOT_DIR/dist/dhtrawl-bench-linux-amd64"
elif command -v dhtrawl-bench >/dev/null 2>&1; then
  BIN="$(command -v dhtrawl-bench)"
else
  echo "error: dhtrawl-bench not found; build it with: cargo build --release --bin dhtrawl-bench" >&2
  exit 1
fi

if [[ ! -x "$BIN" ]]; then
  echo "error: dhtrawl-bench is not executable: $BIN" >&2
  exit 1
fi

OUT_DIR="${OUT_DIR:-$ROOT_DIR/bench-results}"
OUT_FILE="${OUT_FILE:-${OUT:-$OUT_DIR/dht-bench-$(date +%Y%m%d-%H%M%S).json}}"
mkdir -p "$(dirname "$OUT_FILE")"

use_duration=1
use_scaling=1
use_report_interval=1
use_json=1

for arg in "$@"; do
  case "$arg" in
    --duration-secs|--duration-secs=*) use_duration=0 ;;
    --scaling-factor|--scaling-factor=*) use_scaling=0 ;;
    --report-interval-secs|--report-interval-secs=*) use_report_interval=0 ;;
    --json|--json=*) use_json=0 ;;
  esac
done

cmd=("$BIN" crawl)
if [[ $use_duration -eq 1 ]]; then cmd+=(--duration-secs 120); fi
if [[ $use_scaling -eq 1 ]]; then cmd+=(--scaling-factor 10); fi
if [[ $use_report_interval -eq 1 ]]; then cmd+=(--report-interval-secs 20); fi
if [[ $use_json -eq 1 ]]; then cmd+=(--json); fi
cmd+=("$@")

echo "binary: $BIN" >&2
echo "output: $OUT_FILE" >&2
echo "command: ${cmd[*]}" >&2

"${cmd[@]}" | tee "$OUT_FILE"
