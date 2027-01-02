#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
binary=${1:?provide the tested binary path}
python3 - "$binary" <<'PY'
from pathlib import Path
import sys,socket,json
from runner import digest
plan=json.loads(Path("plan.json").read_text())
if plan["host"] != socket.gethostname() or digest(Path(sys.argv[1])) != plan["sha256"]:
    sys.exit("Plan hostname or binary digest mismatch")
PY
getent passwd dhtrawl-lab >/dev/null || useradd --system --home-dir /var/lib/dhtrawl-lab --shell /usr/sbin/nologin --user-group dhtrawl-lab
install -d -m 755 /opt/dhtrawl-lab /etc/dhtrawl-lab
install -d -m 700 -o dhtrawl-lab -g dhtrawl-lab /var/lib/dhtrawl-lab /var/lib/dhtrawl-lab/runs
install -m 755 "$binary" /opt/dhtrawl-lab/bench.next
mv /opt/dhtrawl-lab/bench.next /opt/dhtrawl-lab/bench
install -m 644 runner.py status.py /opt/dhtrawl-lab/
install -m 644 plan.json /etc/dhtrawl-lab/plan.json
# Preserve an existing lock inode, including while another benchmark owns it.
touch /var/tmp/dhtrawl-bench.lock
install -m 644 dhtrawl-lab.service dhtrawl-lab.timer /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now dhtrawl-lab.timer
