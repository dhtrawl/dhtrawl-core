"""Replay archived counts offline. No crawler, network or third-party packages."""
import json
from math import log, isclose
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "docs" / "data"
KEYS = ("elapsed_s", "get_peers_ok", "get_peers_with_values",
        "metadata_processed", "unique_torrents")


def intervals(rows, hours):
    previous = dict.fromkeys(KEYS, 0)
    for row in rows[hours - 1::hours]:
        yield tuple(row[k] - previous[k] for k in KEYS)
        previous = row


def factors(window):
    return [b / a for a, b in zip(window, window[1:])]


def check(name, rows):
    archived = json.loads((DATA / ("phase6.json" if name == "phase6"
                                   else "phase43-24h.json")).read_text())
    hourly = archived["runs"]["24h"]["hourly"] if name == "phase6" else archived["hourly"]
    assert len(rows) == len(hourly) == 24
    for h, (r, w) in enumerate(zip(rows, intervals(rows, 1)), 1):
        assert r["hour"] == h and abs(r["elapsed_s"] - 3600 * h) <= 32
        assert min(w) > 0 and w[2] <= w[1]
        assert abs(w[-1] / w[0] - hourly[h-1]["rate"]) < 0.006
    assert rows[-1]["unique_torrents"] == sum(v["uniq"] for v in hourly)
    if name == "phase6":
        stats = archived["runs"]["24h"]["crawl_stats"]
        for key in ("metadata_processed", "get_peers_ok", "sample_hashes_new"):
            assert rows[-1][key] == stats[key]
    duplicates = [row["metadata_duplicate_skipped"] for row in rows[3::4]]
    assert duplicates == sorted(duplicates)


def report(name, rows):
    check(name, rows)
    blocks = list(intervals(rows, 4))
    print(name, "end_hour unique unique/s queries/s values/query work/values unique/work skips")
    prev_skips = 0
    for h, w in enumerate(blocks, 1):
        skips = rows[4*h-1]["metadata_duplicate_skipped"]
        metrics = [w[-1]/w[0], *factors(w)]
        print(h * 4, w[-1], *(f"{v:.5f}" for v in metrics), skips - prev_skips)
        prev_skips = skips
    first, last = blocks[0], blocks[-1]
    decline = log((first[-1]/first[0]) / (last[-1]/last[0]))
    shares = [log(a/b)/decline for a, b in zip(factors(first), factors(last))]
    assert isclose(sum(shares), 1)
    print("Log decline shares (%):", *(round(x*100, 2) for x in shares))


def replay(train, test):
    # Compare a constant yield per completion with age-specific yields.
    target = list(intervals(test, 1))
    errors = []
    for hours in (24, 4, 1):
        rates = [w[-1] / w[-2] for w in intervals(train, hours)]
        error = sum(abs(w[-1] - rates[i//hours]*w[-2]) for i, w in enumerate(target))
        errors.append(round(100*error/test[-1]["unique_torrents"], 3))
    print("Hourly WAPE (%) by calibration width 24h/4h/1h:", *errors)


if __name__ == "__main__":
    runs = json.loads((DATA / "yield-24h.json").read_text())
    a, b = [runs[k]["snapshots"] for k in ("phase43", "phase6")]
    report("phase43", a)
    report("phase6", b)
    replay(a, b)
    replay(b, a)
