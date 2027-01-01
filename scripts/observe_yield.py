"""Read one bench windows JSONL stream offline. Emit aggregate counts only."""
import argparse
import json
import math
import sys
from pathlib import Path

BASE = ("get_peers_ok", "get_peers_with_values", "metadata_processed",
        "metadata_duplicate_skipped", "metadata_retry_success")
SKIPS = ("success", "active", "unknown", "cooldown", "repeat", "untried", "truncated")
PROBE = ("queries", "queries_after_success", "untried_values", "untried_announce",
         "untried_followed", "untried_followed_success", "history_overflow",
         "overflow_events") + tuple("skips_" + key for key in SKIPS)


def ratio(n, d):
    return n / d if d else None


def metrics(seconds, counts):
    q, v, m = (counts[k] for k in BASE[:3])
    u = counts["unique_torrents"]
    out = dict(seconds=seconds, counts=counts, unique_per_s=ratio(u, seconds),
               queries_per_s=ratio(q, seconds), values_per_query=ratio(v, q),
               completions_per_values=ratio(m, v), unique_per_completion=ratio(u, m),
               sampled=None)
    if "recovery_queries" in counts:
        s = {k: counts["recovery_" + k] for k in PROBE}
        skips = sum(s["skips_" + k] for k in SKIPS)
        candidates = s["untried_values"] + s["untried_announce"]
        followed = s["untried_followed"]
        recovered = s["untried_followed_success"]
        if (s["queries_after_success"] > s["queries"] or recovered > followed
                or candidates > s["skips_untried"]):
            raise ValueError("inconsistent recovery counters")
        out["sampled"] = dict(
            query_after_success_share=ratio(s["queries_after_success"], s["queries"]),
            skip_events=skips, skip_after_success_share=ratio(s["skips_success"], skips),
            first_untried_hashes=candidates,
            natural_success_share_30m=ratio(recovered, followed))
    return out


def trial_report(stats, early=False, scheduled=False):
    """ITT analysis. A budget denial stays in its assigned arm."""
    def count(key):
        n = stats["recovery_trial_" + key]
        if type(n) is not int or n < 0:
            raise ValueError("invalid trial counter " + key)
        return n

    def arm(row):
        n, f, y = (row[k] for k in ("assigned", "followed", "successful"))
        if not (all(type(v) is int for v in (n, f, y)) and 0 <= y <= f <= n):
            raise ValueError("invalid trial arm")
        return dict(assigned=n, followed=f, successful=y, pending=n-f, rate=ratio(y, f))

    totals = {k: arm(dict(assigned=count(k), followed=count(k+"_followed"),
                          successful=count(k+"_success"))) for k in ("control", "treatment")}
    treatment = totals["treatment"]["assigned"]
    if scheduled != ("recovery_trial_schedule" in stats) or (early and scheduled):
        raise ValueError("schedule does not match trial configuration")
    capacity = totals["control"]["assigned"] + 3 * treatment if scheduled else treatment
    if not (count("verified") <= count("tcp_starts") <= count("started") and
            count("started") + count("stale") + count("budget_denied") <= capacity):
        raise ValueError("inconsistent trial dispatch")
    lookup = {}
    if early or scheduled:
        lookup = {k: count(k) for k in ("lookups", "lookup_ok", "lookup_values", "lookup_untried")}
        if not (count("started") <= lookup["lookup_untried"] <= lookup["lookup_values"]
                <= lookup["lookup_ok"] <= lookup["lookups"] <= capacity):
            raise ValueError("inconsistent early recovery funnel")
    if scheduled:
        rounds = stats["recovery_trial_schedule"]
        if set(rounds) != {"control", "reactive", "after_10m", "after_20m"}:
            raise ValueError("invalid recovery rounds")
        for name, r in rounds.items():
            limit = totals["control"]["assigned"] if name == "control" else treatment
            if not (all(type(n) is int and n >= 0 for n in r.values())
                    and r["verified_without_signal"] <= r["verified"] <= r["tcp_starts"]
                    <= r["lookups"] <= limit and r["verified_without_signal"]
                    <= r["lookups_without_signal"] <= r["lookups"]
                    and (name.startswith("after_") or not r["lookups_without_signal"])):
                raise ValueError("inconsistent recovery round")
        for k in ("lookups", "tcp_starts", "verified"):
            if sum(r[k] for r in rounds.values()) != count(k):
                raise ValueError("round totals disagree")
        if sum(r["verified"] for name, r in rounds.items() if name != "control") > treatment:
            raise ValueError("more recoveries than treatment hashes")
        lookup["schedule"] = rounds
    groups, weighted, weight, unsupported = [], 0.0, 0, 0
    for row in stats["recovery_trial_strata"]:
        sources = {"scheduled_failure"} if scheduled else ({"ignored_sample"} if early else {"announce", "values"})
        if row["source"] not in sources:
            raise ValueError("trial source does not match trigger")
        a, b = arm(row["control"]), arm(row["treatment"])
        if abs(a["assigned"] - b["assigned"]) > 1:
            raise ValueError("unbalanced assignments")
        size = a["followed"] + b["followed"]
        diff = None
        if a["followed"] and b["followed"]:
            diff = b["rate"] - a["rate"]
            weight += size
            weighted += size * diff
        else:
            unsupported += size
        groups.append(dict(source=row["source"], from_hour=row["from_hour"],
                           control=a, treatment=b, difference=diff))
    for name, result in totals.items():
        for key in ("assigned", "followed", "successful"):
            if sum(g[name][key] for g in groups) != result[key]:
                raise ValueError("trial stratum totals disagree")
    return dict(**totals, **lookup, strata=groups, unmatched_followed=unsupported,
                stratified_difference=ratio(weighted, weight) if not unsupported else None,
                matched_difference=ratio(weighted, weight), matched_followed=weight,
                **{k: count(k) for k in ("budget_denied", "stale", "started", "tcp_starts", "verified")})


def analyze(lines, period=3600):
    if period <= 0:
        raise ValueError("interval must be positive")
    windows = []
    boundary = period
    start = last_t = 0
    previous = last = {}
    header = reason = None

    def emit(t, current):
        nonlocal previous, start
        delta = {k: n - previous.get(k, 0) for k, n in current.items()}
        windows.append(dict(end_s=t, **metrics(t - start, delta)))
        start, previous = t, current

    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        r = json.loads(line)
        kind = r["record_type"]
        if reason is not None:
            raise ValueError(f"line {number}: data after final record")
        if kind == "header" and header is None:
            header = r["config"]
            continue
        if header is None or kind not in ("window", "final"):
            raise ValueError(f"line {number}: expected one header then windows and final")
        t, stats = r["elapsed_s"], r["crawl_stats"]
        if not math.isfinite(t) or t <= last_t:
            raise ValueError(f"line {number}: expected increasing elapsed_s")
        if bool(header.get("recovery_trial")) != ("recovery_trial_strata" in stats):
            raise ValueError("trial configuration and counters disagree")
        counts = {k: stats[k] for k in BASE}
        counts["unique_torrents"] = r["unique_torrents"]
        counts["total_torrents"] = r["total_torrents"]
        if "recovery_queries" in stats:
            counts.update({"recovery_" + k: stats["recovery_" + k] for k in PROBE})
        if last and counts.keys() != last.keys():
            raise ValueError(f"line {number}: counters changed mid-run")
        for k, n in counts.items():
            if type(n) is not int or n < last.get(k, 0):
                raise ValueError(f"line {number}: invalid or reset {k}")
        if counts["unique_torrents"] > counts["total_torrents"]:
            raise ValueError("more unique results than total results")
        if t >= boundary:
            # Use the closest observed boundary. Never split or extrapolate a counter.
            if last_t > start and boundary - last_t < t - boundary:
                emit(last_t, last)
            else:
                emit(t, counts)
            boundary = (int(t // period) + 1) * period
        last_t, last = t, counts
        if kind == "final":
            reason = r["stop_reason"]
            if not reason:
                raise ValueError("missing stop reason")
    if not last:
        raise ValueError("no usable windows")
    if last_t > start:
        emit(last_t, last)
    total = metrics(last_t, last)
    warnings = []
    if reason != "duration_elapsed" or last_t < header["duration_secs"]:
        warnings.append("incomplete_run")
    if total["sampled"] is None:
        warnings.append("detailed_probe_unavailable")
    else:
        sample = total["sampled"]
        pending = sample["first_untried_hashes"] - last["recovery_untried_followed"]
        if pending < 0:
            raise ValueError("more followed hashes than candidates")
        sample["short_follow_up"] = pending
        if last["recovery_history_overflow"] or last["recovery_overflow_events"]:
            warnings.append("cohort_overflow")
        if last["recovery_skips_truncated"]:
            warnings.append("endpoint_history_truncated")
    if header.get("recovery_trial"):
        total["trial"] = trial_report(stats, header.get("early_recovery_trial", False),
                                      header.get("scheduled_recovery_trial", False))
        for report in [total, *windows]:
            sampled = report["sampled"]
            sampled["combined_success_share_30m"] = sampled.pop("natural_success_share_30m")
        if total["trial"]["unmatched_followed"]:
            warnings.append("trial_incomplete_strata")
        if not total["trial"]["matched_followed"]:
            warnings.append("trial_no_matched_follow_up")
    return dict(stop_reason=reason, warnings=warnings, total=total, windows=windows)


def validate_model(result, reference):
    """Freeze Phase 4.3 coefficients before observing a new 24h run."""
    windows = result["windows"]
    if ("incomplete_run" in result["warnings"] or len(windows) != 24
            or any(abs(w["end_s"] - i * 3600) > 65
                   for i, w in enumerate(windows, 1))):
        raise ValueError("model validation needs 24 complete hourly windows")
    rows = reference["phase43"]["snapshots"]
    if len(rows) != 24 or any(r["hour"] != i for i, r in enumerate(rows, 1)):
        raise ValueError("invalid Phase 4.3 reference")
    scores = {}
    for width in (24, 4, 1):
        error = 0
        u = m = 0
        for i in range(0, 24, width):
            end = rows[i + width - 1]
            completed = end["metadata_processed"] - m
            if completed <= 0:
                raise ValueError("empty calibration band")
            rate = (end["unique_torrents"] - u) / completed
            for window in windows[i:i+width]:
                c = window["counts"]
                error += abs(c["unique_torrents"] - rate * c["metadata_processed"])
            u, m = end["unique_torrents"], end["metadata_processed"]
        scores[f"{width}h"] = ratio(error, result["total"]["counts"]["unique_torrents"])
    return scores


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jsonl", type=Path)
    parser.add_argument("--interval-secs", type=int, default=3600)
    parser.add_argument("--reference", type=Path,
                        help="yield-24h.json for 24h conditional WAPE using Phase 4.3")
    args = parser.parse_args()
    try:
        with args.jsonl.open(encoding="utf-8") as lines:
            result = analyze(lines, args.interval_secs)
        if args.reference:
            with args.reference.open(encoding="utf-8") as ref:
                result["phase43_wape"] = validate_model(result, json.load(ref))
    except (OSError, KeyError, ValueError, TypeError) as error:
        parser.error(str(error))
    json.dump(result, sys.stdout, indent=2, allow_nan=False)
    print()


if __name__ == "__main__":
    main()
