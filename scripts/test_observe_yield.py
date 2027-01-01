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
    def test_trial_distinguishes_control_denials_and_incomplete_follow_up(self):
        header = dict(record_type="header", config=dict(duration_secs=7200, recovery_trial=True))
        r = record(7200, 10, True, untried_values=5, skips_untried=5,
                   untried_followed=4, untried_followed_success=1)
        a = dict(assigned=2, followed=2, successful=0)
        b = dict(assigned=3, followed=2, successful=1)
        fields = dict(control=2, control_followed=2, control_success=0,
                      treatment=3, treatment_followed=2, treatment_success=1,
                      budget_denied=2, stale=0, started=1, tcp_starts=1, verified=1,
                      strata=[dict(source="values", from_hour=8, control=a, treatment=b)])
        r["crawl_stats"].update({"recovery_trial_"+k: v for k,v in fields.items()})
        result = analyze(map(json.dumps,[header, r]))["total"]
        self.assertNotIn("natural_success_share_30m", result["sampled"])
        self.assertEqual(result["trial"]["treatment"]["pending"], 1)
        self.assertEqual(result["trial"]["stratified_difference"], 0.5)
        a["followed"] = 0
        r["crawl_stats"]["recovery_trial_control_followed"] = 0
        result = analyze(map(json.dumps,[header,r]))
        self.assertIsNone(result["total"]["trial"]["stratified_difference"])
        self.assertIn("trial_incomplete_strata", result["warnings"])
        r["crawl_stats"]["recovery_trial_verified"] = 2
        with self.assertRaises(ValueError):
            analyze(map(json.dumps,[header,r]))

    def test_early_lookup_funnel_keeps_empty_replies_in_denominator(self):
        header = dict(record_type="header", config=dict(
            duration_secs=7200, recovery_trial=True, early_recovery_trial=True))
        row = record(7200, 1, True)
        a = dict(assigned=4, followed=4, successful=0)
        b = dict(assigned=4, followed=4, successful=1)
        fields = dict(control=4, control_followed=4, control_success=0,
                      treatment=4, treatment_followed=4, treatment_success=1,
                      budget_denied=1, stale=0, started=1, tcp_starts=1, verified=1,
                      lookups=3, lookup_ok=2, lookup_values=1, lookup_untried=1,
                      strata=[dict(source="ignored_sample", from_hour=0, control=a, treatment=b)])
        row["crawl_stats"].update({"recovery_trial_" + k: v for k, v in fields.items()})
        trial = analyze(map(json.dumps, [header, row]))["total"]["trial"]
        self.assertEqual(trial["stratified_difference"], 0.25)
        self.assertEqual(trial["lookups"], 3)
        row["crawl_stats"]["recovery_trial_lookup_ok"] = 0
        with self.assertRaises(ValueError):
            analyze(map(json.dumps, [header, row]))

    def test_scheduled_trial_includes_reactive_control_and_no_signal_recoveries(self):
        header = dict(record_type="header", config=dict(
            duration_secs=7200, recovery_trial=True, scheduled_recovery_trial=True))
        row = record(7200, 2, True)
        a = dict(assigned=2, followed=2, successful=1)
        b = dict(assigned=2, followed=2, successful=2)
        base = dict(lookups=1, tcp_starts=1, verified=1, lookups_without_signal=0,
                    verified_without_signal=0)
        rounds = dict(control=base, reactive=base,
                      after_10m=dict(base, verified=0, lookups_without_signal=1),
                      after_20m=dict(base, lookups_without_signal=1, verified_without_signal=1))
        fields = dict(control=2, control_followed=2, control_success=1, treatment=2,
                      treatment_followed=2, treatment_success=2, budget_denied=1, stale=0,
                      started=4, tcp_starts=4, verified=3, lookups=4, lookup_ok=4,
                      lookup_values=4, lookup_untried=4, schedule=rounds,
                      strata=[dict(source="scheduled_failure", from_hour=0, control=a, treatment=b)])
        row["crawl_stats"].update({"recovery_trial_"+k: v for k,v in fields.items()})
        trial = analyze(map(json.dumps, [header, row]))["total"]["trial"]
        self.assertEqual(trial["stratified_difference"], 0.5)
        self.assertEqual(trial["schedule"]["after_20m"]["verified_without_signal"], 1)
        rounds["after_20m"]["tcp_starts"] = 0
        with self.assertRaises(ValueError):
            analyze(map(json.dumps, [header, row]))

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
