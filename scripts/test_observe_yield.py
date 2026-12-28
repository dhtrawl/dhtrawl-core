"""Synthetic counter tests for the offline reader. Does not run a crawler."""
import json
import unittest

from pathlib import Path

from observe_yield import BASE, PROBE, analyze, validate_model


def record(t, u, final=False, **values):
    stats = dict.fromkeys(BASE, 0)
    stats.update({"recovery_" + k: values.get(k, 0) for k in PROBE})
    return dict(record_type="final" if final else "window", stop_reason="duration_elapsed",
                elapsed_s=t, unique_torrents=u, total_torrents=u, crawl_stats=stats)


def read(*rows):
    header = dict(record_type="header", config=dict(duration_secs=7200))
    return analyze(map(json.dumps, [header, *rows]))


class TestYield(unittest.TestCase):
    def test_follow_up_across_boundary(self):
        initial = dict(queries=10, queries_after_success=2, skips_untried=3,
                       untried_values=1, untried_announce=1, skips_success=2)
        a = record(3595, 5, **initial)
        b = record(3650, 6, **initial)
        c = record(7200, 9, True, **initial, untried_followed=1,
                   untried_followed_success=1)
        result = read(a, b, c)
        self.assertEqual(result["warnings"], [])
        self.assertEqual([w["end_s"] for w in result["windows"]], [3595, 7200])
        self.assertEqual(result["windows"][1]["counts"]["unique_torrents"], 4)
        self.assertEqual(result["windows"][1]["sampled"]["first_untried_hashes"], 0)
        sample = result["total"]["sampled"]
        self.assertEqual(sample["short_follow_up"], 1)
        self.assertEqual(sample["natural_success_share_30m"], 1)
        self.assertEqual(sample["skip_after_success_share"], 0.4)
        self.assertEqual(sample["query_after_success_share"], 0.2)

    def test_missing_and_zero_are_distinct(self):
        row = record(7200, 0, True)
        self.assertIsNone(read(row)["total"]["sampled"]["natural_success_share_30m"])
        row["crawl_stats"] = dict.fromkeys(BASE, 0)
        result = read(row)
        self.assertIsNone(result["total"]["sampled"])
        self.assertIn("detailed_probe_unavailable", result["warnings"])

    def test_flags_censoring_and_incomplete_run(self):
        result = read(record(200, 1, history_overflow=1, skips_truncated=2))
        self.assertCountEqual(result["warnings"], ["incomplete_run", "cohort_overflow",
                                                   "endpoint_history_truncated"])

    def test_archived_model_and_partial_run(self):
        path = Path(__file__).resolve().parents[1] / "docs/data/yield-24h.json"
        archive = json.loads(path.read_text())
        rows = archive["phase6"]["snapshots"]
        windows = []
        u = m = 0
        for r in rows:
            windows.append(dict(end_s=r["elapsed_s"], counts=dict(
                unique_torrents=r["unique_torrents"] - u,
                metadata_processed=r["metadata_processed"] - m)))
            u, m = r["unique_torrents"], r["metadata_processed"]
        result = dict(windows=windows, warnings=[], total=dict(counts=rows[-1]))
        actual = validate_model(result, archive)
        self.assertEqual([round(100 * actual[k], 3) for k in ("24h", "4h", "1h")],
                         [14.378, 3.482, 2.112])
        windows.pop()
        with self.assertRaises(ValueError):
            validate_model(result, archive)

    def test_rejects_resets_and_invalid_subsets(self):
        for rows in [(record(1, 2), record(2, 1)), (record(1, 1, queries_after_success=1),),
                     (record(1, 1, True), record(2, 2)), (record(1, 1, untried_followed=1),)]:
            with self.assertRaises(ValueError):
                read(*rows)


if __name__ == "__main__":
    unittest.main()
