#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

usage() {
  cat <<'USAGE'
Usage: scripts/dht-bench-observe.sh [options]

Samples a running crawl target from /proc every N seconds and writes CSV:
  timestamp,elapsed_s,rss_kb,cpu_percent,fd_count,net_rx_bytes,net_tx_bytes,net_rx_bps,net_tx_bps

Options:
  -p, --pid PID         Target process PID. If omitted, auto-detects a running
                        dhtrawl-bench crawl or dhtrawl process.
  -i, --interval SEC    Sampling interval in seconds (default: 5).
  -d, --duration SEC    Total observation duration in seconds (default: 150).
                        0 means observe until the target process exits.
  -o, --output FILE     CSV output path
                        (default: bench-results/observe-<pid>-<timestamp>.csv).
  -h, --help            Show this help.

Notes:
  * CPU percent is computed from utime+stime deltas in /proc/<pid>/stat.
  * RSS comes from VmRSS in /proc/<pid>/status.
  * fd_count is the number of entries in /proc/<pid>/fd.
  * Network bytes are summed over non-loopback interfaces from
    /proc/<pid>/net/dev (network namespace totals, not strictly per-process).
USAGE
}

PID=""
INTERVAL=5
DURATION=150
OUT_FILE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    -p|--pid)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a value" >&2; exit 2; }
      PID="$2"; shift 2 ;;
    --pid=*) PID="${1#*=}"; shift ;;
    -i|--interval)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a value" >&2; exit 2; }
      INTERVAL="$2"; shift 2 ;;
    --interval=*) INTERVAL="${1#*=}"; shift ;;
    -d|--duration)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a value" >&2; exit 2; }
      DURATION="$2"; shift 2 ;;
    --duration=*) DURATION="${1#*=}"; shift ;;
    -o|--output)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a value" >&2; exit 2; }
      OUT_FILE="$2"; shift 2 ;;
    --output=*) OUT_FILE="${1#*=}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

[[ "$INTERVAL" =~ ^[0-9]+$ ]] && [[ "$INTERVAL" -gt 0 ]] || { echo "error: interval must be a positive integer" >&2; exit 2; }
[[ "$DURATION" =~ ^[0-9]+$ ]] || { echo "error: duration must be a non-negative integer" >&2; exit 2; }

if [[ -z "$PID" ]]; then
  if command -v pgrep >/dev/null 2>&1; then
    PID="$(pgrep -n -f 'dhtrawl-bench.*crawl' || true)"
    if [[ -z "$PID" ]]; then
      PID="$(pgrep -n -x dhtrawl-bench || pgrep -n -x dhtrawl || true)"
    fi
  fi
fi

if [[ -z "$PID" ]]; then
  echo "error: no target PID found; pass --pid <pid>" >&2
  exit 1
fi
if [[ ! -d "/proc/$PID" ]]; then
  echo "error: process not found: /proc/$PID" >&2
  exit 1
fi

OUT_FILE="${OUT_FILE:-$ROOT_DIR/bench-results/observe-$PID-$(date +%Y%m%d-%H%M%S).csv}"
mkdir -p "$(dirname "$OUT_FILE")"

CLK_TCK="$(getconf CLK_TCK 2>/dev/null || echo 100)"

cpu_ticks() {
  awk '{print $14 + $15}' "/proc/$PID/stat" 2>/dev/null || echo 0
}
rss_kb() {
  awk '/^VmRSS:/{print $2}' "/proc/$PID/status" 2>/dev/null || echo 0
}
fd_count() {
  local count
  count="$(ls -1 "/proc/$PID/fd" 2>/dev/null | wc -l | tr -d ' ')"
  echo "${count:-0}"
}
net_totals() {
  awk 'NR>2 {gsub(":", "", $1); if ($1 != "lo") {rx += $2; tx += $10}} END {printf "%d %d", rx, tx}' "/proc/$PID/net/dev" 2>/dev/null || echo "0 0"
}

header="timestamp,elapsed_s,rss_kb,cpu_percent,fd_count,net_rx_bytes,net_tx_bytes,net_rx_bps,net_tx_bps"
printf '%s\n' "$header" | tee "$OUT_FILE"

start_time="$(date +%s)"
prev_time="$start_time"
prev_ticks="$(cpu_ticks)"
prev_rx="$(net_totals | awk '{print $1}')"
prev_tx="$(net_totals | awk '{print $2}')"

echo "observing pid=$PID interval=${INTERVAL}s duration=${DURATION}s -> $OUT_FILE" >&2

while true; do
  if [[ ! -d "/proc/$PID" ]]; then
    echo "target process exited: pid=$PID" >&2
    break
  fi
  now="$(date +%s)"
  elapsed=$((now - start_time))
  dt=$((now - prev_time))

  ticks="$(cpu_ticks)"
  rss="$(rss_kb)"
  fds="$(fd_count)"
  read -r rx tx < <(net_totals)

  if [[ "$dt" -le 0 ]]; then
    cpu="0.00"; rx_bps="0"; tx_bps="0"
  else
    cpu="$(awk -v ct="$CLK_TCK" -v d="$dt" -v a="$prev_ticks" -v b="$ticks" 'BEGIN{printf "%.2f", (b - a) / ct / d * 100}')"
    rx_bps="$(awk -v d="$dt" -v a="$prev_rx" -v b="$rx" 'BEGIN{printf "%.0f", (b - a) / d}')"
    tx_bps="$(awk -v d="$dt" -v a="$prev_tx" -v b="$tx" 'BEGIN{printf "%.0f", (b - a) / d}')"
  fi

  iso="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  line="$iso,$elapsed,$rss,$cpu,$fds,$rx,$tx,$rx_bps,$tx_bps"
  printf '%s\n' "$line" | tee -a "$OUT_FILE"

  prev_time="$now"
  prev_ticks="$ticks"
  prev_rx="$rx"
  prev_tx="$tx"

  if [[ "$DURATION" -gt 0 && "$elapsed" -ge "$DURATION" ]]; then
    break
  fi
  sleep "$INTERVAL"
done

echo "csv saved: $OUT_FILE" >&2
