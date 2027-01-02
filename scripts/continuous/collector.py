"""Pull private archives over SSH, publish whitelisted metrics, then acknowledge backup."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
from routes import try_routes
from runner import digest, save

RUN_ID = re.compile(r"[0-9]{8}T[0-9]{6}Z-[0-9a-f]{8}")
FILES = {"result.json", "summary.json.gz", "stderr.log.gz", "windows.jsonl.gz"}
REMOTE = "/var/lib/dhtrawl-lab/runs"


def command(args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def fetch(ssh, remote, path):
    tmp = path.with_suffix(".download")
    with tmp.open("wb") as f:
        subprocess.run([*ssh, "cat " + remote], stdout=f, check=True)
    os.replace(tmp, path)


def archive(ssh, root, identifier):
    remote = REMOTE + "/" + identifier
    folder = root / identifier
    folder.mkdir(exist_ok=True)
    fetch(ssh, remote + "/ready.json", folder / "ready.json")
    hashes = json.loads((folder / "ready.json").read_text())
    if not ("result.json" in hashes and hashes.keys() <= FILES):
        raise ValueError("invalid archive listing")
    for name, checksum in hashes.items():
        if not re.fullmatch("[a-f0-9]{64}", checksum):
            raise ValueError("invalid checksum")
        p = folder / name
        if not p.exists() or digest(p) != checksum:
            fetch(ssh, remote + "/" + name, p)
            if digest(p) != checksum:
                raise ValueError("backup checksum mismatch")
    result = json.loads((folder / "result.json").read_text())
    assert result["id"] == identifier
    return result


def hourly(result):
    rows = result["windows"]
    segments = []
    start = dict(elapsed_s=0, unique_torrents=0, sample_hashes_new=0, sample_hashes_ignored=0)
    for hour in range(1, result["duration"] // 3600 + 1):
        if not rows or rows[-1]["elapsed_s"] < hour * 3600 - 70:
            break
        end = min(rows, key=lambda row: abs(row["elapsed_s"]-hour*3600))
        if abs(end["elapsed_s"] - hour*3600) > 70:
            break
        def diff(key):
            return end[key] - start[key]
        dt = diff("elapsed_s")
        if dt <= 0:
            break
        new = diff("sample_hashes_new")
        seen = new + diff("sample_hashes_ignored")
        segments.append(dict(hour=hour, seconds=dt, unique_per_s=diff("unique_torrents")/dt,
                             new_per_s=new/dt, new_share=new/seen if seen else None))
        start = end
    return segments


def refresh(repo):
    if command(["git", "status", "--porcelain"], repo):
        # The only writer of this dedicated clone is this collector. Recover a
        # generated but uncommitted update by regenerating the same run below.
        return
    command(["git", "pull", "--rebase", "origin", "main"], repo)


def publish(repo, paths, identifier):
    command(["git", "add", "--", *paths], repo)
    if subprocess.run(["git", "diff", "--cached", "--quiet"], cwd=repo).returncode == 1:
        command(["git", "-c", "user.name=dhtrawl-bench", "-c", "user.email=bench@localhost",
                 "commit", "-m", "Archive continuous DHT run " + identifier], repo)
    command(["git","pull","--rebase","origin","main"], repo)
    command(["git","push","origin","HEAD:main"], repo)


def add_record(text, heading, line):
    # Put a unique record in its own history table. Both languages link
    # directly to the raw numeric windows and hourly cohorts.
    if line.split(" | ")[0] in text:
        return text
    if heading not in text:
        text += "\n\n" + heading + "\n\n| Run (UTC) | Profile | Seconds | State | Unique/s | CPU % | Peak MiB |\n|---|---|---:|---|---:|---:|---:|\n"
    table = text.index("|---|---|---:|---|---:|---:|---:|", text.index(heading))
    i = text.index("\n", table)
    return text[:i] + "\n" + line + text[i:]


def publish_run(config, result):
    page, core = (Path(config[k]) for k in ("page_clone", "core_clone"))
    identifier = result["id"]
    refresh(page)
    public = page / "public/continuous"
    public.mkdir(parents=True, exist_ok=True)
    result["hourly"] = hourly(result)
    save(public / (identifier + ".json"), result)
    index = public / "index.json"
    entries = json.loads(index.read_text()) if index.exists() else {}
    keys = ["started","status","profile","duration","commit","phase","plan","summary"]
    entries[identifier] = {k: result[k] for k in keys}
    save(index, entries)
    publish(page, ["public/continuous"], identifier)
    refresh(core)
    s = result["summary"]
    def num(k):
        return f"{s[k]:.2f}" if k in s else "—"
    url = "https://dhtrawl.github.io/page/continuous/" + identifier + ".json"
    line = (f"| [{identifier}]({url}) | {result['profile']} | {result['duration']} | {result['status']} | "
            f"{num('unique_torrents_per_sec')} | {num('cpu_percent_approx')} | {num('peak_rss_mib')} |")
    paths = []
    for stem in ("benchmark","optimization-history"):
        for en in (False,True):
            rel = "docs/" + stem + (".en.md" if en else ".md")
            path = core / rel
            path.write_text(add_record(path.read_text(), "## Continuous benchmark history" if en else "## 持续基准测试记录", line))
            paths.append(rel)
    publish(core, paths, identifier)


def import_phase69(ssh, root):
    experiment = "phase69-256d83a-20270102"
    directory = "/var/tmp/" + experiment
    log = command([*ssh, f"if test -f {directory}/progress.log; then cat {directory}/progress.log; fi"])
    if not log:
        return
    folder = root / "imports" / experiment
    folder.mkdir(parents=True, exist_ok=True)
    progress = folder / "progress.tmp"
    progress.write_text(log + "\n")
    progress.replace(folder / "progress.log")
    for run in re.findall(r"^\S+ complete (120-r[12]|660|1800|21600)$", log, re.M):
        marker = folder / (run + ".sha256")
        if marker.exists():
            continue
        names = [run + suffix for suffix in (".summary.json", ".jsonl", ".err")]
        sums = command([*ssh, f"cd {directory} && sha256sum " + " ".join(names)])
        entries = dict(line.split(maxsplit=1)[::-1] for line in sums.splitlines())
        if set(entries) != set(names):
            raise ValueError("incomplete historical run manifest")
        for name in names:
            fetch(ssh, directory + "/" + name, folder / name)
            if digest(folder / name) != entries[name]:
                raise ValueError("historical run checksum mismatch")
        tmp = marker.with_suffix(".tmp")
        tmp.write_text(sums + "\n")
        tmp.replace(marker)


def collect(config):
    root = Path(config["backup"])
    root.mkdir(parents=True, exist_ok=True, mode=0o700)
    def transfer(ssh):
        if config.get("import_phase69"):
            import_phase69(ssh, root)
        if config.get("install_once") and not (root.parent/"provisioned").exists():
            provision(config, ssh)
            (root.parent/"provisioned").touch()
        collect_connected(config, ssh, root)
    try_routes(config, transfer)


def provision(config, ssh):
    # Explicit first-install opt-in. Use only the immutable checked-out install
    # bundle and the previously pinned artifact on the authorized host.
    bundle=Path(config["install_bundle"])
    names=["runner.py","status.py","plan.json","install-host.sh","dhtrawl-lab.service","dhtrawl-lab.timer"]
    with tempfile.TemporaryFile() as f:
        with tarfile.open(fileobj=f,mode="w") as tar:
            for name in names:
                tar.add(bundle/name,arcname=name,recursive=False)
        f.seek(0)
        script=("set -eu; if ! test -f /etc/dhtrawl-lab/installed; then "
                "d=$(mktemp -d /var/tmp/dhtrawl-lab-install.XXXXXXXX); cd \"$d\"; "
                "tar xf -; bash install-host.sh /tmp/bitmagnet-bench13; "
                "touch /etc/dhtrawl-lab/installed; else cat >/dev/null; fi; "
                "systemctl is-enabled dhtrawl-lab.timer; systemctl is-active dhtrawl-lab.timer")
        subprocess.run(ssh+[script],stdin=f,check=True,timeout=90)


def collect_connected(config, ssh, root):
    listing = command([*ssh, f"find {REMOTE} -mindepth 2 -maxdepth 2 -name ready.json -printf '%h\\n'"])
    for remote in sorted(listing.splitlines()):
        identifier = Path(remote).name
        if not RUN_ID.fullmatch(identifier):
            raise ValueError("invalid run identifier")
        done = root / identifier / "published"
        if done.exists():
            continue
        result = archive(ssh, root, identifier)
        publish_run(config, result)
        # Acknowledge only this previously transferred and verified manifest.
        # Raw files in this run are the only files eligible for remote removal.
        checksum = digest(root / identifier / "ready.json")
        command([*ssh, f"cd {REMOTE}/{identifier} && echo '{checksum}  ready.json' | sha256sum -c - "
                 "&& rm -f -- windows.jsonl.gz summary.json.gz stderr.log.gz && touch backed-up"])
        done.touch()
        print("archived and published", identifier, flush=True)


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("config",type=Path)
    collect(json.loads(parser.parse_args().config.read_text()))
