#!/bin/bash
# Install on the authorized build/archive machine with its existing SSH access.
set -euo pipefail
cd "$(dirname "$0")"
store=${XDG_DATA_HOME:-"$HOME/.local/share"}/dhtrawl-lab
units=${XDG_CONFIG_HOME:-"$HOME/.config"}/systemd/user
install -d -m 700 "$store" "$store/bin" "$store/private"
install -d "$units"
install -m 644 collector.py runner.py "$store/bin/"
for pair in 'core:dhtrawl-core' 'page:page'; do
  name=${pair%%:*}; repo=${pair#*:}
  if [[ ! -d "$store/$name/.git" ]]; then
    git clone --depth 1 --branch main --single-branch "git@github.com:dhtrawl/$repo.git" "$store/$name"
  fi
done
python3 - "$store" <<'PY'
import json,sys
from pathlib import Path
p=Path(sys.argv[1])
(p/'collector.json').write_text(json.dumps(dict(host="root@107.172.148.221",port=2222,
    backup=str(p/'private'),page_clone=str(p/'page'),core_clone=str(p/'core'))))
PY
cat >"$units/dhtrawl-lab-collect.service" <<UNIT
[Unit]
Description=Back up and publish completed DHT runs
[Service]
Type=oneshot
UMask=0077
ExecStart=/usr/bin/python3 -B "$store/bin/collector.py" "$store/collector.json"
TimeoutStartSec=infinity
UNIT
cat >"$units/dhtrawl-lab-collect.timer" <<'UNIT'
[Unit]
Description=Collect completed DHT measurements
[Timer]
OnBootSec=2min
OnUnitInactiveSec=10min
AccuracySec=30s
[Install]
WantedBy=timers.target
UNIT
systemctl --user daemon-reload
systemctl --user enable --now dhtrawl-lab-collect.timer
