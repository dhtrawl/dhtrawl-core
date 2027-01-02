"""One durable measurement per invocation. The system service owns the host-wide flock."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import time
import uuid
from datetime import datetime, timezone


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def save(path, value):
    tmp = path.with_suffix(".tmp")
    with tmp.open("w") as f:
        json.dump(value, f, allow_nan=False, separators=(",", ":"))
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for buf in iter(lambda: f.read(1 << 20), b""):
            h.update(buf)
    return h.hexdigest()


COUNTERS = """sample_ok sample_fail sample_hashes_new sample_hashes_ignored get_peers_ok
metadata_success metadata_processed hash_queue_dropped nodes_evicted""".split()
FIELDS = """elapsed_s unique_torrents total_torrents rss_mib peak_rss_mib cpu_percent_approx
ktable_nodes ktable_hashes""".split()
TOTALS = """unique_torrents torrents actual_duration_secs unique_torrents_per_sec
cpu_percent_approx rss_mib peak_rss_mib ktable_nodes_end ktable_hashes_end duplicate_torrents""".split()


def numbers(data, keys):
    return {k: data[k] for k in keys if type(data.get(k)) in (float, int)}


def read_measurement(folder, meta, exit_code):
    rows, summary = [], {}
    last = header = {}
    try:
        with (folder / "windows.jsonl").open() as stream:
            for line in stream:
                item = json.loads(line)
                if item["record_type"] == "header":
                    header = item["config"]
                elif item["record_type"] in ("window", "final"):
                    row = numbers(item, FIELDS)
                    row.update(numbers(item["crawl_stats"], COUNTERS))
                    if rows and row["elapsed_s"] < rows[-1]["elapsed_s"]:
                        raise ValueError("non-monotonic time")
                    rows.append(row)
                    last = item
        summary = json.loads((folder / "summary.json").read_text())
        duration = meta["duration"]
        if not (exit_code == 0 and header["scaling_factor"] == 10
                and header["allow_ipv6"] and header["report_interval_secs"] == 60
                and summary["duration_secs"] == duration and summary["actual_duration_secs"] >= duration
                and last.get("record_type") == "final" and last["stop_reason"] == "duration_elapsed"
                and summary["stop_reason"] == "duration_elapsed"
                and last["unique_torrents"] == summary["unique_torrents"]):
            raise ValueError("completion or configuration mismatch")
        status = "complete"
    except (OSError, ValueError, KeyError, TypeError) as error:
        status = "interrupted"
        meta["reason"] = type(error).__name__
    result = dict(meta, status=status, finished=utc(), exit_code=exit_code,
                  summary=numbers(summary, TOTALS), counters=numbers(summary.get("crawl_stats", {}), COUNTERS),
                  windows=rows)
    if summary.get("revisit_budget_trial") and status == "complete":
        result["blocks"] = [
            dict(numbers(b, ["unique_at_delivery", "marginal_dispatched", "marginal_new",
                             "marginal_rpc_micros", "marginal_verified", "marginal_tracking_evictions"]),
                 candidate=b["candidate"], fresh=numbers(b["fresh"], ["completed", "new_hashes", "rpc_micros"]),
                 revisit=numbers(b["revisit"], ["completed", "new_hashes", "rpc_micros"]))
            for b in summary["novelty_blocks"]]
        if sum(b["unique_at_delivery"] for b in result["blocks"]) != summary["unique_torrents"]:
            result.update(status="interrupted", reason="block total mismatch")
    return result


RAW = ("windows.jsonl", "summary.json", "stderr.log")


def seal(folder, result):
    # Resume compression after a power failure before publishing the ready marker.
    hashes = {}
    for name in RAW:
        src = folder / name
        dst = folder / (name + ".gz")
        if src.exists():
            tmp = folder / (name + ".partial")
            with src.open("rb") as inp, gzip.open(tmp, "wb", compresslevel=1) as out:
                shutil.copyfileobj(inp, out, 1 << 20)
            os.replace(tmp, dst)
            src.unlink()
        if dst.exists():
            hashes[dst.name] = digest(dst)
    save(folder / "result.json", result)
    hashes["result.json"] = digest(folder / "result.json")
    save(folder / "ready.json", hashes)


def history(root):
    # Small scheduling records are retained after raw archives are transferred.
    return [json.loads(p.read_text()) for p in sorted(root.glob("*/schedule.json"))]


def select(plan, records):
    completed = [r for r in records if r["status"] == "complete" and r["plan"] == plan["version"]]
    profiles = plan["profiles"]
    for duration in plan["qualification"]:
        for name in profiles:
            done = [r for r in completed if r["profile"] == name and r["duration"] == duration]
            if duration == 1800 and done and done[-1]["rate"] < plan["floor"]:
                raise RuntimeError("30-minute gate failed for " + name)
            if len(done) < plan["qualification"].count(duration):
                return name, duration, "qualification"
    series = [r for r in completed if r["phase"] == "series"]
    # Counterbalance the order of profiles on each repeat of the duration cycle.
    cycle, offset = divmod(len(series), len(plan["durations"]) * len(profiles))
    bin_index, arm = divmod(offset, len(profiles))
    names = list(profiles)
    if cycle % 2:
        names.reverse()
    return names[arm], plan["durations"][bin_index], "series"


def finish(folder, result):
    result_path = folder / "pending.json"
    save(result_path, result)
    seal(folder, result)
    write_schedule(folder, result)
    result_path.unlink(missing_ok=True)


def write_schedule(folder, result):
    keys = ["plan", "profile", "duration", "phase", "status", "finished"]
    save(folder / "schedule.json", dict({k: result[k] for k in keys},
         rate=result["summary"].get("unique_torrents_per_sec")))


def recover(root):
    for folder in sorted(root.iterdir()):
        if not folder.is_dir() or (folder / "schedule.json").exists():
            continue
        if (folder / "ready.json").exists():
            write_schedule(folder, json.loads((folder / "result.json").read_text()))
        elif (folder / "pending.json").exists():
            finish(folder, json.loads((folder / "pending.json").read_text()))
        elif (folder / "meta.json").exists():
            meta = json.loads((folder / "meta.json").read_text())
            code = json.loads((folder / "exit.json").read_text()) if (folder / "exit.json").exists() else None
            finish(folder, read_measurement(folder, meta, code))


def occupied():
    for p in Path("/proc").glob("[0-9]*/comm"):
        try:
            name = p.read_text().strip()
        except OSError:
            continue
        if name.startswith(("bitmagnet-bench", "dhtrawl-bench")) or name == "dhtrawl":
            return True
    return False


def run(config):
    plan = json.loads(config.read_text())
    if socket.gethostname() != plan["host"]:
        raise RuntimeError("host mismatch")
    root = Path(plan["store"])
    root.mkdir(parents=True, exist_ok=True)
    if occupied() or (root.parent / "PAUSE").exists():
        return
    recover(root)
    records = history(root)
    # Bind all decisions to the exact binary and configuration, even when
    # the operator edits the file without changing its human-readable label.
    plan_hash = hashlib.sha256(json.dumps(plan, sort_keys=True).encode()).hexdigest()
    plan["version"] += "-" + plan_hash[:12]
    profile, duration, phase = select(plan, records)
    prev = [r for r in records if r["plan"] == plan["version"]]
    if len(prev) >= 3 and all(r["status"] == "interrupted" for r in prev[-3:]):
        raise RuntimeError("three consecutive interruptions; inspect evidence and revise plan version")
    binary = Path(plan["binary"])
    if digest(binary) != plan["sha256"]:
        raise RuntimeError("binary checksum mismatch")
    # The measured 6h source was 421 MiB. Include space for compression and shutdown.
    reserve = plan["reserve_mib"] << 20
    if shutil.disk_usage(root).free < reserve + duration * plan["bytes_per_second"]:
        print("waiting for storage", flush=True)
        return
    run_id = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + uuid.uuid4().hex[:8]
    folder = root / run_id
    folder.mkdir()
    args = [str(binary), "crawl", "--duration-secs", str(duration), "--scaling-factor", "10",
            "--allow-ipv6", "--get-peers-timeout-ms", "2000", "--report-interval-secs", "60",
            "--windows-jsonl", "windows.jsonl", "--json", *plan["profiles"][profile]]
    meta = dict(id=run_id, started=utc(), host=plan["host"], boot_id=Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                plan=plan["version"], profile=profile, duration=duration, phase=phase, plan_sha256=plan_hash,
                commit=plan["commit"], binary_sha256=plan["sha256"], args=args[1:])
    save(folder / "meta.json", meta)
    print("starting", run_id, profile, duration, flush=True)
    with (folder / "summary.json").open("xb") as out, (folder / "stderr.log").open("xb") as err:
        child = subprocess.Popen(args, cwd=folder, stdout=out, stderr=err,
                                 env=dict(os.environ, TOKIO_WORKER_THREADS="1"))
        save(folder / "process.json", dict(pid=child.pid, started=meta["started"]))
        forced = False
        while child.poll() is None:
            if shutil.disk_usage(root).free < reserve // 2 and not forced:
                child.send_signal(signal.SIGINT)
                forced = True
                meta["reason"] = "disk reserve"
            try:
                child.wait(timeout=15)
            except subprocess.TimeoutExpired:
                pass
    save(folder / "exit.json", child.returncode)
    result = read_measurement(folder, meta, child.returncode)
    finish(folder, result)
    print(result["status"], run_id, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("config", type=Path)
    run(parser.parse_args().config)
