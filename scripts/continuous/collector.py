"""Pull private archives over SSH, publish whitelisted metrics, then acknowledge backup."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
from routes import try_routes
from runner import COUNTERS, FIELDS, TOTALS, digest, numbers, save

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
        names = [run + suffix for suffix in (".summary.json", ".jsonl", ".err")]
        if marker.exists():
            known = dict(line.split(maxsplit=1)[::-1] for line in marker.read_text().splitlines())
            if set(known) == set(names) and all((folder / n).is_file() and
                    digest(folder / n) == known[n] for n in names):
                continue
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


def phase69_snapshot(folder, plan):
    if (plan["schema"] != 1 or plan["experiment"] != folder.name
            or plan["report_interval_seconds"] != 30):
        raise ValueError("unknown Pages experiment configuration")
    runs = plan["runs"]
    if len(set(runs)) != len(runs) or set(runs) != {"120-r1", "120-r2", "660", "1800", "21600"}:
        raise ValueError("invalid Phase 6.9 stage list")
    log = (folder / "progress.log").read_text().splitlines()
    events = {}
    for line in log:
        match = re.fullmatch(r"(\S+) (start|complete) (\S+)", line)
        if match and match[3] in runs:
            events.setdefault(match[3], {})[match[2]] = match[1]
    results = {}
    for name in runs:
        stage = dict(events.get(name, {}))
        results[name] = stage
        marker = folder / (name + ".sha256")
        if "complete" not in stage or not marker.exists():
            continue
        hashes = dict(line.split(maxsplit=1)[::-1] for line in marker.read_text().splitlines())
        if set(hashes) != {name + ext for ext in (".jsonl", ".summary.json", ".err")}:
            raise ValueError("incomplete archive")
        if any(digest(folder / f) != h for f, h in hashes.items()):
            raise ValueError("archive checksum mismatch")
        summary = json.loads((folder / (name + ".summary.json")).read_text())
        rows = []
        with (folder / (name + ".jsonl")).open() as stream:
            header = json.loads(next(stream))
            if header["record_type"] != "header" or header["config"]["report_interval_secs"] != 30:
                raise ValueError("unexpected recording configuration")
            final = None
            for line in stream:
                item = json.loads(line)
                if final or item["record_type"] not in ("final", "window"):
                    raise ValueError("unexpected window sequence")
                row = numbers(item, FIELDS)
                row.update(numbers(item["crawl_stats"], COUNTERS))
                if rows and row["elapsed_s"] <= rows[-1]["elapsed_s"]:
                    raise ValueError("unordered windows")
                rows.append(row)
                if item["record_type"] == "final":
                    final = item
        if (not final or final["stop_reason"] != "duration_elapsed" or
                summary["stop_reason"] != "duration_elapsed" or
                final["unique_torrents"] != summary["unique_torrents"] or
                summary["duration_secs"] != int(name.split("-")[0])):
            raise ValueError("inconsistent run totals or duration")
        blocks = []
        for block in summary["novelty_blocks"]:
            row = numbers(block, ("unique_at_delivery", "marginal_dispatched", "marginal_new",
                                  "marginal_rpc_micros", "marginal_verified", "marginal_tracking_evictions"))
            row["candidate"] = bool(block["candidate"])
            for kind in ("fresh", "revisit"):
                row[kind] = numbers(block[kind], ("completed", "new_hashes", "rpc_micros"))
            blocks.append(row)
        if sum(b["unique_at_delivery"] for b in blocks) != summary["unique_torrents"]:
            raise ValueError("experiment block counts disagree")
        stage.update(sha256=hashes, blocks=blocks, summary=numbers(summary, TOTALS),
                     counters=numbers(summary["crawl_stats"], COUNTERS), windows=rows)
    return dict(experiment=folder.name, runs=results)


def snapshot_paths(public):
    return public / "phase69.json", public / "phase69.json.gz"


def snapshot_payload(snapshot, threshold):
    raw = json.dumps(snapshot, allow_nan=False, separators=(",", ":")).encode()
    if len(raw) <= threshold:
        return raw, False
    payload = gzip.compress(raw, compresslevel=6, mtime=0)
    if gzip.decompress(payload) != raw:
        raise ValueError("gzip round-trip verification failed")
    return payload, True


def publish_phase69(config):
    folder = Path(config["backup"]) / "imports/phase69-256d83a-20270102"
    if not (folder / "progress.log").exists():
        return
    repo = Path(config["page_clone"])
    refresh(repo)
    public = repo / "public/continuous"
    plan = json.loads((public / "config.json").read_text())
    snapshot = phase69_snapshot(folder, plan)
    plain, compressed = snapshot_paths(public)
    threshold = plan["gzip_above_bytes"]
    if type(threshold) is not int or threshold < 1:
        raise ValueError("invalid compression threshold")
    payload, zipped = snapshot_payload(snapshot, threshold)
    target, obsolete = (compressed, plain) if zipped else (plain, compressed)
    raw = gzip.decompress(payload) if zipped else payload
    manifest = {"file": target.name, "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
    manifest_path = public / "phase69-file.json"
    if compressed.exists() or plain.exists():
        old = json.loads(gzip.decompress(compressed.read_bytes()) if compressed.exists() else plain.read_bytes())
        for name, stage in old["runs"].items():
            current = snapshot["runs"][name]
            for field in ("start", "complete", "sha256"):
                if field in stage and current.get(field) != stage[field]:
                    raise ValueError("previously published evidence changed: " + name)
        if old == snapshot and manifest_path.exists() and json.loads(manifest_path.read_text()) == manifest and target.exists() and not obsolete.exists() and not command(["git", "status", "--porcelain"], repo):
            if command(["git", "rev-parse", "HEAD"], repo) == command(["git", "rev-parse", "origin/main"], repo):
                return
    tmp = target.with_suffix(".pending")
    tmp.write_bytes(payload)
    tmp.replace(target)
    save(manifest_path, manifest)
    obsolete.unlink(missing_ok=True)
    publish(repo, ["public/continuous"], folder.name)


def collect(config):
    root = Path(config["backup"])
    root.mkdir(parents=True, exist_ok=True, mode=0o700)
    def transfer(ssh):
        if config.get("import_phase69"):
            import_phase69(ssh, root)
            publish_phase69(config)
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
