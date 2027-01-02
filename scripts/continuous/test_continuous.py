import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import runner
import collector


class ContinuousTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root=Path(self.tmp.name)
        self.plan=dict(version="v",profiles={"baseline":[],"experiment":[]},qualification=[120,120,660,1800],
                       durations=[18000,86400],floor=22.12)

    def test_qualify_then_counterbalance(self):
        records=[]
        for _ in range(16):
            profile,duration,phase=runner.select(self.plan,records)
            records.append(dict(profile=profile,duration=duration,phase=phase,status="complete",rate=30,plan="v"))
        self.assertEqual([r["duration"] for r in records[:8]],[120]*4+[660]*2+[1800]*2)
        self.assertEqual([r["profile"] for r in records[8:]],["baseline","experiment"]*2+["experiment","baseline"]*2)
        records[6]["rate"]=10
        with self.assertRaises(RuntimeError): runner.select(self.plan,records)

    def test_real_entry_with_offline_fixture(self):
        fake=self.root/"fixture"
        fake.write_text("""#!/usr/bin/env python3
import json
from pathlib import Path
rows=[dict(record_type="header",config=dict(scaling_factor=10,allow_ipv6=True,report_interval_secs=60)),
 dict(record_type="final",stop_reason="duration_elapsed",unique_torrents=9,elapsed_s=120,crawl_stats={})]
Path("windows.jsonl").write_text("".join(json.dumps(r)+"\\n" for r in rows))
print(json.dumps(dict(stop_reason="duration_elapsed",actual_duration_secs=120,duration_secs=120,unique_torrents=9,unique_torrents_per_sec=.075)))
""")
        fake.chmod(0o700)
        store=self.root/"runs"
        self.plan.update(store=str(store),binary=str(fake),sha256=runner.digest(fake),host=runner.socket.gethostname(),
                         commit="test",reserve_mib=0,bytes_per_second=0)
        config=self.root/"plan.json";runner.save(config,self.plan)
        with patch.object(runner,"occupied",return_value=False):
            runner.run(config)
        folder=next(store.iterdir())
        result=json.loads((folder/"result.json").read_text())
        self.assertEqual(result["status"],"complete")
        self.assertEqual(result["windows"][-1]["unique_torrents"],9)
        for name,checksum in json.loads((folder/"ready.json").read_text()).items():
            self.assertEqual(runner.digest(folder/name),checksum)
        (folder/"schedule.json").unlink()
        runner.recover(store)
        self.assertEqual(runner.history(store)[0]["status"],"complete")

    def test_partial_record_keeps_complete_window(self):
        (self.root/"windows.jsonl").write_text('{"record_type":"window","elapsed_s":60,"unique_torrents":4,"crawl_stats":{}}\n{"re')
        r=runner.read_measurement(self.root,{"duration":120},None)
        self.assertEqual(r["status"],"interrupted")
        self.assertEqual(len(r["windows"]),1)

    def test_history_idempotent(self):
        line="| [id](x) | baseline | 120 | complete | 1 | 2 | 3 |"
        once=collector.add_record("# Data","## History",line)
        self.assertEqual(collector.add_record(once,"## History",line),once)

    def test_hourly_uses_counter_differences(self):
        r={"duration":7200,"windows":[dict(elapsed_s=t,unique_torrents=u,sample_hashes_new=n,sample_hashes_ignored=i)
            for t,u,n,i in [(3599,7200,800,200),(7202,10800,1000,1000)]]}
        hours=collector.hourly(r)
        self.assertAlmostEqual(hours[1]["unique_per_s"],3600/3603)
        self.assertEqual(hours[1]["new_share"],.2)


if __name__=="__main__":
    unittest.main()
