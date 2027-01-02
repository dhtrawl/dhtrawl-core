#!/bin/bash
# Install on the authorized build/archive machine with its existing SSH access.
set -euo pipefail
cd "$(dirname "$0")"
store=${XDG_DATA_HOME:-"$HOME/.local/share"}/dhtrawl-lab
units=${XDG_CONFIG_HOME:-"$HOME/.config"}/systemd/user
install -d -m 700 "$store" "$store/bin" "$store/private"
install -d "$units"
install -d -m 700 "$store/install-bundle"
install -m 644 runner.py status.py plan.json install-host.sh dhtrawl-lab.service dhtrawl-lab.timer "$store/install-bundle/"
install -m 644 collector.py runner.py routes.py tunnel.py "$store/bin/"
for pair in 'core:dhtrawl-core' 'page:page'; do
  name=${pair%%:*}; repo=${pair#*:}
  if [[ ! -d "$store/$name/.git" ]]; then
    git clone --depth 1 --branch main --single-branch "git@github.com:dhtrawl/$repo.git" "$store/$name"
  fi
done
python3 - "$store" "${1:-}" <<'PY'
import json,sys
from pathlib import Path
p=Path(sys.argv[1])
path=p/'collector.json'
cfg=json.loads(path.read_text()) if path.exists() else {}
defaults=dict(host="root@107.172.148.221",port=2222,expected_hostname="vps164985-7yd",
    backup=str(p/'private'),page_clone=str(p/'page'),core_clone=str(p/'core'),
    import_phase69=True, install_bundle=str(p/'install-bundle'),routes=[{"name":"direct"},
    {"name":"local-proxy","http":"127.0.0.1:61090"},
    {"name":"small-mss","mss":536},
    {"name":"hk-proxy","jump":"root@nathk1.bytevirt.net","jump_port":35751,"http":"127.0.0.1:61090"},
    {"name":"hk","jump":"root@nathk1.bytevirt.net","jump_port":35751},
    {"name":"alternate","jump":"tux@31-2773-6557-2402-f8e9-0.d.heiyu.space"}])
for key,value in defaults.items(): cfg.setdefault(key,value)
if sys.argv[2]=="--provision-host": cfg["install_once"]=True
tmp=path.with_suffix(".tmp")
tmp.write_text(json.dumps(cfg,indent=2)+"\n")
tmp.replace(path)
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
